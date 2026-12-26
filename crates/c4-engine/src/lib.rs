//! The engine side of the Connect 4 protocol: reads commands, wraps any
//! [`Player`], and writes replies. See the
//! [`c4_protocol`] crate documentation for the protocol itself.
//!
//! The loop is generic over its input and output so that it can be tested
//! without a process; the `c4-engine` binary connects it to stdin and stdout.

use std::io::{self, BufRead, Write};

use c4_core::{Move, Rules, Side, display_board};
use c4_players::{Game, Player, PlayerError, SearchLimits, SearchReport};
use c4_protocol::{ChooseLimits, Command, ErrorKind, Info, PROTOCOL_VERSION, Reply, Score};

/// Serves the protocol until `quit` or the end of `input`, answering on
/// `output`, which is flushed after every reply.
///
/// The game starts as Connect 4 (plane, komi 2). `player` is told about
/// each new game (`rules` or `newgame`), but about that first one only if `choose`
/// comes before any other, because getting ready for a game can be slow. `position`
/// is not a new game, so that a controller can send the moves so far before every
/// `choose` without making the player forget what it has found.
/// Blank lines are ignored without a reply, so a controller may use them as
/// separators.
///
/// `choose` does not play the move it chooses: the controller sends it back
/// as a `play` command, as in UCI. If the player searches, `info` lines before
/// the move say what it found. If the player resigns, `choose` answers
/// `resign`. If the player fails, or misbehaves by choosing an illegal move
/// or no move while the game goes on, `choose` answers `error failed` with
/// the reason. A failure when the player is told about a new game is deferred:
/// `rules` or `newgame` answers `ok` and the next `choose` reports it, unless a
/// later new game succeeds first.
/// Errors returned are I/O errors on `input` or `output`; protocol mistakes
/// by the controller get `error` replies instead.
pub fn run<P: Player + ?Sized>(
    player: &mut P,
    input: impl BufRead,
    output: impl Write,
) -> io::Result<()> {
    Engine::new(player).serve(input, output)
}

struct Engine<'a, P: Player + ?Sized> {
    player: &'a mut P,
    game: Game,
    /// What the player answered when told about the current game, or `None` if
    /// it has not been told yet. The next `choose` reports a failure here.
    setup: Option<Result<(), PlayerError>>,
}

impl<'a, P: Player + ?Sized> Engine<'a, P> {
    fn new(player: &'a mut P) -> Self {
        Self {
            player,
            game: Game::new(Rules::BRITISH_SQUARES),
            setup: None,
        }
    }

    fn serve(&mut self, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        // Read bytes, not `lines()`, so that invalid UTF-8 is a protocol error
        // to answer rather than an I/O error that ends the engine.
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            if input.read_until(b'\n', &mut buffer)? == 0 {
                break;
            }
            let reply = match std::str::from_utf8(&buffer) {
                Ok(line) if line.trim().is_empty() => continue,
                Ok(line) => match Command::parse(line.trim_end_matches(['\r', '\n'])) {
                    Ok(Command::Quit) => break,
                    Ok(command) => self.answer(command, &mut output)?,
                    Err(error) => error.to_reply(),
                },
                Err(_) => error(ErrorKind::Syntax, "not utf-8"),
            };
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
        output.flush()
    }

    /// Carries out one command and returns the reply that ends the answer. Writes the
    /// lines that come before it, if there are any, to `out`. A failing command leaves
    /// the game as it was.
    fn answer(&mut self, command: Command, out: &mut impl Write) -> io::Result<Reply> {
        Ok(match command {
            Command::Protocol { version } if version == PROTOCOL_VERSION => {
                Reply::Protocol { version }
            }
            Command::Protocol { version } => error(
                ErrorKind::Version,
                format!("unsupported version {version}; this engine speaks {PROTOCOL_VERSION}"),
            ),
            Command::Rules(rules) => self.start(rules),
            Command::NewGame => self.start(self.game.rules()),
            Command::Position { moves } => match Game::from_moves(self.game.rules(), moves) {
                Ok(game) => {
                    self.game = game;
                    Reply::Ok
                }
                Err(illegal) => error(ErrorKind::Illegal, illegal.0.to_string()),
            },
            Command::Play(_) | Command::Choose(_) if self.game.is_over() => {
                error(ErrorKind::GameOver, "the game is over")
            }
            Command::Play(mv) => match self.game.play(mv) {
                Ok(()) => Reply::Ok,
                Err(illegal) => error(ErrorKind::Illegal, illegal.0.to_string()),
            },
            Command::Choose(limits) => self.choose(limits, out)?,
            Command::Legal => Reply::Legal(self.legal_moves()),
            Command::Show => {
                self.write_board(out)?;
                Reply::Ok
            }
            Command::Quit => unreachable!("`serve` stops at `quit`"),
        })
    }

    /// Starts a new game and tells the player about it.
    fn start(&mut self, rules: Rules) -> Reply {
        self.setup = Some(self.player.new_game(rules));
        self.game = Game::new(rules);
        Reply::Ok
    }

    /// Lets the player choose a move in a game that is not over. Writes what its search
    /// found to `out`, if it says so.
    fn choose(&mut self, limits: ChooseLimits, out: &mut impl Write) -> io::Result<Reply> {
        let choice = self
            .setup
            .get_or_insert_with(|| self.player.new_game(self.game.rules()))
            .clone()
            .and_then(|()| self.player.choose_move(&self.game, &search_limits(limits)));
        Ok(match choice {
            Ok(Some(mv)) if self.game.position().is_legal(mv) => {
                if let Some(report) = self.player.last_search() {
                    write_search_info(out, &report)?;
                }
                Reply::BestMove(mv)
            }
            Err(PlayerError::Resigned) => Reply::Resign,
            // The rest are player bugs or breakdowns.
            Ok(Some(mv)) => error(ErrorKind::Failed, format!("chose illegal move {mv}")),
            Ok(None) => error(
                ErrorKind::Failed,
                "chose no move although the game is not over",
            ),
            Err(PlayerError::Failed(reason)) => {
                error(ErrorKind::Failed, reason.replace(['\r', '\n'], " "))
            }
        })
    }

    fn write_board(&self, out: &mut impl Write) -> io::Result<()> {
        let position = self.game.position();
        let board = display_board(position.pieces(Side::First), position.pieces(Side::Second));
        for row in board.to_string().lines() {
            writeln!(out, "{}", Reply::Board(row.to_owned()))?;
        }
        Ok(())
    }

    /// The legal placements, or a pass when there are none and the game goes
    /// on, or nothing when the game is over.
    fn legal_moves(&self) -> Vec<Move> {
        let position = self.game.position();
        let mut moves: Vec<Move> = position
            .legal_placements()
            .iter()
            .map(Move::Place)
            .collect();
        if moves.is_empty() && position.is_legal(Move::Pass) {
            moves.push(Move::Pass);
        }
        moves
    }
}

fn search_limits(limits: ChooseLimits) -> SearchLimits {
    SearchLimits {
        move_time: limits.move_time,
        depth: limits.depth,
    }
}

/// Tells the controller what a search found, in `info` lines such as these:
///
/// ```text
/// info depth 5
/// info nodes 684
/// info time 6
/// info score -1 est
/// ```
fn write_search_info(out: &mut impl Write, report: &SearchReport) -> io::Result<()> {
    let score = if report.score.exact {
        // Exact scores are whole numbers.
        Score::Exact(report.score.points as i16)
    } else {
        Score::Estimate(report.score.points)
    };
    let time = u64::try_from(report.time.as_millis()).unwrap_or(u64::MAX);
    for info in [
        Info::Depth(report.depth),
        Info::Nodes(report.nodes),
        Info::Time(time),
        Info::Score(score),
    ] {
        writeln!(out, "{}", Reply::Info(info))?;
    }
    Ok(())
}

fn error(kind: ErrorKind, detail: impl Into<String>) -> Reply {
    Reply::Error {
        kind,
        detail: Some(detail.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use c4_players::GreedyPlayer;

    use super::*;

    /// Runs `script` through an engine with a greedy player and returns its
    /// output lines.
    fn session(script: &str) -> Vec<String> {
        let mut output = Vec::new();
        run(&mut GreedyPlayer::new(0), script.as_bytes(), &mut output).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_scripted_session() {
        let replies = session(
            "protocol 1\n\
             rules topology=torus komi=2\n\
             position moves c2 b4\n\
             play d4\n\
             play d4\n\
             legal\n\
             show\n\
             choose movetime 10\n\
             quit\n\
             legal\n",
        );
        assert_eq!(replies[..4], ["protocol 1", "ok", "ok", "ok"]);
        assert!(replies[4].starts_with("error illegal"), "{}", replies[4]);
        assert!(replies[5].starts_with("legal "), "{}", replies[5]);
        assert_eq!(
            replies[6..13],
            [
                "board 5 . . . . .",
                "board 4 . O . X .",
                "board 3 . . . . .",
                "board 2 . . X . .",
                "board 1 . . . . .",
                "board   a b c d e",
                "ok",
            ]
        );
        assert!(replies[13].starts_with("bestmove "), "{}", replies[13]);
        // Nothing follows `quit`, not even a reply to it.
        assert_eq!(replies.len(), 14);
    }

    #[test]
    fn defaults_to_british_squares_and_rules_resets_the_game() {
        // The plane forbids the center as a first move; the torus does not.
        assert!(session("play c3\n")[0].starts_with("error illegal"));
        assert_eq!(
            session("rules topology=torus komi=2\nplay c3\n"),
            ["ok", "ok"]
        );
        // `rules` discards the position; `newgame` keeps the rules.
        assert_eq!(
            session("play a1\nrules topology=torus komi=2\nplay a1\n"),
            ["ok", "ok", "ok"]
        );
        assert_eq!(
            session("rules topology=torus komi=2\nplay a1\nnewgame\nplay c3\n"),
            ["ok", "ok", "ok", "ok"]
        );
    }

    #[test]
    fn a_bad_position_leaves_the_game_unchanged() {
        let replies = session("position moves a1 e5\nplay b1\nposition moves a1 a1\nplay e5\n");
        assert_eq!(replies[..2], ["ok", "ok"]);
        assert!(replies[2].starts_with("error illegal"));
        // The game is still a1 e5 b1, so e5 is taken.
        assert!(replies[3].starts_with("error illegal"));
    }

    #[test]
    fn choose_does_not_play_and_a_finished_game_reports_game_over() {
        let replies = session("choose\nlegal\nchoose\nlegal\n");
        assert!(replies[0].starts_with("bestmove "));
        // `choose` did not move: still 24 legal first moves (no center).
        assert_eq!(replies[1].split(' ').count(), 25);
        assert!(replies[2].starts_with("bestmove "));
        // Play a whole game, then check what a finished game answers.
        let mut script = String::new();
        let mut game = Game::new(Rules::BRITISH_SQUARES);
        let mut player = GreedyPlayer::new(1);
        while let Some(mv) = player.choose_move(&game, &SearchLimits::default()).unwrap() {
            script.push_str(&format!("play {mv}\n"));
            game.play(mv).unwrap();
        }
        script.push_str("choose\nplay a1\nlegal\n");
        let replies = session(&script);
        let tail = &replies[replies.len() - 3..];
        assert!(tail[0].starts_with("error game-over"), "{tail:?}");
        assert!(tail[1].starts_with("error game-over"), "{tail:?}");
        assert_eq!(tail[2], "legal");
    }

    /// A player that misbehaves in a chosen way: its first
    /// `new_game_failures` calls to `new_game` fail, and `choose_move`
    /// always returns `choice`.
    struct MisbehavingPlayer {
        new_game_failures: usize,
        choice: Result<Option<Move>, PlayerError>,
    }

    impl MisbehavingPlayer {
        fn choosing(choice: Result<Option<Move>, PlayerError>) -> Self {
            Self {
                new_game_failures: 0,
                choice,
            }
        }
    }

    impl Player for MisbehavingPlayer {
        fn name(&self) -> &str {
            "misbehaving"
        }

        fn new_game(&mut self, _rules: Rules) -> Result<(), PlayerError> {
            if self.new_game_failures == 0 {
                return Ok(());
            }
            self.new_game_failures -= 1;
            Err(PlayerError::Failed("no table".into()))
        }

        fn choose_move(
            &mut self,
            _game: &Game,
            _limits: &SearchLimits,
        ) -> Result<Option<Move>, PlayerError> {
            self.choice.clone()
        }
    }

    fn misbehaving_session(mut player: MisbehavingPlayer, script: &str) -> String {
        let mut output = Vec::new();
        run(&mut player, script.as_bytes(), &mut output).unwrap();
        String::from_utf8(output).unwrap()
    }

    #[test]
    fn choose_reports_what_a_searching_player_found_before_the_move() {
        for (score, line) in [(2.0, "info score +2 exact"), (-0.5, "info score -0.5 est")] {
            let mut player = SearchingPlayer(SearchReport {
                depth: 6,
                nodes: 1200,
                time: Duration::from_millis(35),
                score: c4_players::Score {
                    points: score,
                    exact: score == 2.0,
                },
            });
            let mut output = Vec::new();
            run(&mut player, &b"choose\n"[..], &mut output).unwrap();
            let output = String::from_utf8(output).unwrap();
            let expected = ["info depth 6", "info nodes 1200", "info time 35", line];
            let lines: Vec<&str> = output.lines().collect();
            assert_eq!(lines[..4], expected);
            assert_eq!(lines[4..], ["bestmove a1"]);
        }
    }

    /// Plays a1 and claims to have found the given report.
    struct SearchingPlayer(SearchReport);

    impl Player for SearchingPlayer {
        fn name(&self) -> &str {
            "searching"
        }

        fn choose_move(
            &mut self,
            _game: &Game,
            _limits: &SearchLimits,
        ) -> Result<Option<Move>, PlayerError> {
            Ok(Some(Move::Place("a1".parse().unwrap())))
        }

        fn last_search(&self) -> Option<SearchReport> {
            Some(self.0)
        }
    }

    #[test]
    fn a_resigning_player_answers_resign_and_the_session_goes_on() {
        let player = MisbehavingPlayer::choosing(Err(PlayerError::Resigned));
        assert_eq!(
            misbehaving_session(player, "choose\nplay a1\n"),
            "resign\nok\n"
        );
    }

    #[test]
    fn a_failing_player_gets_error_failed_on_one_line() {
        let player = MisbehavingPlayer::choosing(Err(PlayerError::Failed("out of\nmemory".into())));
        assert_eq!(
            misbehaving_session(player, "choose\n"),
            "error failed out of memory\n"
        );
    }

    #[test]
    fn an_illegal_choice_is_a_player_failure() {
        // The center is not a legal first move on the plane.
        let center: Move = "c3".parse().unwrap();
        let player = MisbehavingPlayer::choosing(Ok(Some(center)));
        assert_eq!(
            misbehaving_session(player, "choose\nlegal\n")
                .lines()
                .next(),
            Some("error failed chose illegal move c3")
        );
        // A pass while placements remain.
        let player = MisbehavingPlayer::choosing(Ok(Some(Move::Pass)));
        assert_eq!(
            misbehaving_session(player, "choose\n"),
            "error failed chose illegal move pass\n"
        );
    }

    #[test]
    fn no_choice_while_the_game_goes_on_is_a_player_failure() {
        let player = MisbehavingPlayer::choosing(Ok(None));
        assert_eq!(
            misbehaving_session(player, "choose\n"),
            "error failed chose no move although the game is not over\n"
        );
    }

    #[test]
    fn a_failed_new_game_is_reported_by_the_next_choose() {
        let player = MisbehavingPlayer {
            new_game_failures: 1,
            choice: Ok(Some(Move::Pass)),
        };
        // `rules` still answers ok, and the failure surfaces at `choose`.
        assert_eq!(
            misbehaving_session(player, "rules topology=torus komi=2\nchoose\n"),
            "ok\nerror failed no table\n"
        );
    }

    /// A player that records the rules of each new game and always resigns.
    struct RecordingPlayer(Vec<Rules>);

    impl Player for RecordingPlayer {
        fn name(&self) -> &str {
            "recording"
        }

        fn new_game(&mut self, rules: Rules) -> Result<(), PlayerError> {
            self.0.push(rules);
            Ok(())
        }

        fn choose_move(
            &mut self,
            _game: &Game,
            _limits: &SearchLimits,
        ) -> Result<Option<Move>, PlayerError> {
            Err(PlayerError::Resigned)
        }
    }

    /// The new games that a player is told about during `script`.
    fn new_games(script: &str) -> Vec<Rules> {
        let mut player = RecordingPlayer(Vec::new());
        run(&mut player, script.as_bytes(), Vec::new()).unwrap();
        player.0
    }

    #[test]
    fn the_player_is_not_told_about_a_first_game_that_rules_replaces() {
        assert_eq!(
            new_games("protocol 1\nrules topology=torus komi=2\nchoose\n"),
            [Rules::BRITISH_DONUTS]
        );
    }

    #[test]
    fn the_player_is_told_once_about_a_first_game_it_plays() {
        assert_eq!(new_games("choose\nchoose\n"), [Rules::BRITISH_SQUARES]);
    }

    #[test]
    fn the_player_is_not_told_about_a_position() {
        let script = "newgame\nposition moves a1\nchoose\nposition moves a1 c3\nchoose\n";
        assert_eq!(new_games(script), [Rules::BRITISH_SQUARES]);
        // Unless it has not heard about any game yet.
        let script = "position moves a1\nchoose\nposition moves a1 c3\nchoose\n";
        assert_eq!(new_games(script), [Rules::BRITISH_SQUARES]);
    }

    #[test]
    fn a_later_new_game_clears_a_deferred_failure() {
        let a1: Move = "a1".parse().unwrap();
        let player = MisbehavingPlayer {
            new_game_failures: 1,
            choice: Ok(Some(a1)),
        };
        assert_eq!(
            misbehaving_session(player, "choose\nnewgame\nchoose\n"),
            "error failed no table\nok\nbestmove a1\n"
        );
    }

    #[test]
    fn invalid_utf8_is_answered_and_the_session_goes_on() {
        let mut output = Vec::new();
        run(
            &mut GreedyPlayer::new(0),
            &b"\xff\xfe play a1\nnewgame\n"[..],
            &mut output,
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "error syntax not utf-8\nok\n"
        );
    }

    #[test]
    fn errors_blank_lines_crlf_and_eof() {
        let replies = session("\n   \nfrobnicate\r\nplay\r\nprotocol 2\r\nnewgame\r\n");
        assert!(replies[0].starts_with("error unknown-command"));
        assert!(replies[1].starts_with("error syntax"));
        assert_eq!(
            replies[2],
            "error version unsupported version 2; this engine speaks 1"
        );
        assert_eq!(replies[3], "ok");
        assert_eq!(replies.len(), 4);
    }
}
