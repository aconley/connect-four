use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command as Process, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use c4_players::{ChosenMove, Game, Player, PlayerError, SearchLimits};
use c4_protocol::{Command, PROTOCOL_VERSION, Reply};
use serde::Serialize;
use wait_timeout::ChildExt;

/// How long an engine gets to end by itself after its input closes.
const QUIT_TIMEOUT: Duration = Duration::from_millis(500);

/// An engine running as a child process, driven over its stdin and stdout
/// with the [protocol](c4_protocol).
///
/// A subprocess can die, send nonsense or stop answering; each of these is
/// a [`PlayerError::Failed`] with the reason. After the first failure the
/// child is killed and every later call fails with the same error. An
/// engine that answers `choose` with `resign` has resigned: that is
/// [`PlayerError::Resigned`], and the engine stays usable.
///
/// Replies are read on a helper thread and waited for with a timeout, so a
/// stuck engine cannot hang the referee. On drop the engine's input is closed
/// and the process is reaped.
///
/// `reply_timeout` bounds `hello` and `new-game`; `choose` is
/// allowed the move time plus `reply_timeout`, or unlimited time if the limits
/// give no move time.
#[derive(Debug)]
pub(crate) struct SubprocessPlayer {
    name: String,
    child: Child,
    stdin: Option<ChildStdin>,
    replies: Receiver<Result<Reply, String>>,
    failure: Option<String>,
    reply_timeout: Duration,
}

impl SubprocessPlayer {
    /// Starts `program` with `args` and performs the `hello` handshake.
    /// The player is called `name` in logs.
    pub(crate) fn spawn(
        name: String,
        program: &str,
        args: &[String],
        reply_timeout: Duration,
    ) -> Result<Self, String> {
        let mut child = Process::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("cannot start {program:?}: {e}"))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, replies) = mpsc::channel();
        thread::spawn(move || read_replies(stdout, &sender));
        let mut player = Self {
            name,
            child,
            stdin,
            replies,
            failure: None,
            reply_timeout,
        };
        match player.shake_hands() {
            Ok(()) => Ok(player),
            Err(PlayerError::Failed(reason)) => Err(reason),
            Err(PlayerError::Resigned | PlayerError::GameOver) => {
                unreachable!("only `choose` can end so")
            }
        }
    }

    /// Checks that the engine speaks our version of the protocol.
    fn shake_hands(&mut self) -> Result<(), PlayerError> {
        let hello = Command::Hello {
            version: PROTOCOL_VERSION,
        };
        match self.exchange(&hello, Some(self.reply_timeout))? {
            Reply::Hello { version } if version == PROTOCOL_VERSION => Ok(()),
            other => Err(self.fail(format!("handshake failed: engine replied {}", json(&other)))),
        }
    }

    /// Sends `command` and returns the reply. Without a `timeout` it waits as
    /// long as the engine lives.
    fn exchange(
        &mut self,
        command: &Command,
        timeout: Option<Duration>,
    ) -> Result<Reply, PlayerError> {
        if let Some(failure) = &self.failure {
            return Err(PlayerError::Failed(failure.clone()));
        }
        // Every command gets one line. Without this check, an extra line would be
        // taken as the reply to this command.
        match self.replies.try_recv() {
            Ok(Ok(extra)) => {
                return Err(self.fail(format!("the engine sent an extra line: {}", json(&extra))));
            }
            Ok(Err(message)) => return Err(self.fail(message)),
            Err(_) => {}
        }
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(self.fail("engine input is closed".to_owned()));
        };
        let line = json(command);
        if let Err(e) = writeln!(stdin, "{line}").and_then(|()| stdin.flush()) {
            return Err(self.fail(format!("cannot write to engine: {e}")));
        }
        let reply = match timeout {
            Some(timeout) => self.replies.recv_timeout(timeout),
            None => self.replies.recv().map_err(RecvTimeoutError::from),
        };
        match reply {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(message)) => Err(self.fail(message)),
            Err(RecvTimeoutError::Timeout) => {
                let limit = timeout.unwrap_or_default();
                Err(self.fail(format!("no reply to {line} within {limit:?}")))
            }
            Err(RecvTimeoutError::Disconnected) => {
                Err(self.fail("engine closed its output".to_owned()))
            }
        }
    }

    /// Records the first failure, kills the child, and returns the error
    /// that every later call will return too.
    fn fail(&mut self, message: String) -> PlayerError {
        let message = self.failure.get_or_insert(message).clone();
        let _ = self.child.kill();
        PlayerError::Failed(message)
    }
}

/// A message of the protocol as its line.
fn json(message: &impl Serialize) -> String {
    serde_json::to_string(message).expect("a message always serializes")
}

/// Sends each line of an engine's output to `sender`, as a reply or as what is wrong with
/// it, until the output ends or nobody listens.
fn read_replies(stdout: ChildStdout, sender: &Sender<Result<Reply, String>>) {
    for line in BufReader::new(stdout).lines() {
        let reply = match line {
            Ok(line) if line.trim().is_empty() => continue,
            Ok(line) => serde_json::from_str(&line).map_err(|e| format!("bad reply {line:?}: {e}")),
            Err(e) => Err(format!("cannot read engine output: {e}")),
        };
        if sender.send(reply).is_err() {
            return;
        }
    }
    let _ = sender.send(Err("engine closed its output".to_owned()));
}

impl Player for SubprocessPlayer {
    fn name(&self) -> &str {
        &self.name
    }

    fn new_game(&mut self) -> Result<(), PlayerError> {
        match self.exchange(&Command::NewGame {}, Some(self.reply_timeout))? {
            Reply::Ready {} => Ok(()),
            other => Err(self.fail(format!("`new-game` was answered with {}", json(&other)))),
        }
    }

    /// Asks the engine for a move in `game`: sends `choose` with the whole move
    /// list and `limits`, and waits for the move. The move is not checked for
    /// legality. In a finished game the engine is not asked.
    fn choose_move(
        &mut self,
        game: &Game,
        limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError> {
        if game.is_over() {
            return Err(PlayerError::GameOver);
        }
        let choose = Command::Choose {
            moves: game.moves().to_vec(),
            limits: *limits,
        };
        let timeout = limits
            .move_time
            .map(|t| t.saturating_add(self.reply_timeout));
        match self.exchange(&choose, timeout)? {
            Reply::Move(chosen) => Ok(chosen),
            Reply::Resign {} => Err(PlayerError::Resigned),
            other => Err(self.fail(format!("`choose` was answered with {}", json(&other)))),
        }
    }
}

impl Drop for SubprocessPlayer {
    fn drop(&mut self) {
        // The end of its input tells the engine to end.
        self.stdin = None;
        if !matches!(self.child.wait_timeout(QUIT_TIMEOUT), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
