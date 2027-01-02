//! Plays games against the `c4-server` binary over a real WebSocket.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
#[cfg(unix)]
use tempfile::NamedTempFile;
use tempfile::TempDir;
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// A running server, killed on drop.
struct Server {
    process: Child,
    /// The host and port it listens on.
    address: String,
}

impl Server {
    fn start(args: &[&str]) -> Self {
        // In this folder there are no Python packages, so these servers have no neural net.
        Self::start_in(Path::new(env!("CARGO_MANIFEST_DIR")), args)
    }

    fn start_in(folder: &Path, args: &[&str]) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_c4-server"))
            .current_dir(folder)
            .args(["--port", "0"])
            .args(args)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address = line.trim().strip_prefix("Listening on http://").unwrap();
        Self {
            address: address.to_owned(),
            process,
        }
    }

    /// Requests `path` over HTTP, exactly as written, and returns the whole
    /// response.
    fn get(&self, path: &str) -> String {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        let host = &self.address;
        let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    /// Connects and returns the browser's end and the `welcome` message.
    fn connect(&self) -> (Browser, Value) {
        let (socket, _) = tungstenite::connect(format!("ws://{}/ws", self.address)).unwrap();
        let MaybeTlsStream::Plain(stream) = socket.get_ref() else {
            panic!("the connection is not encrypted");
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let mut browser = Browser { socket };
        let welcome = browser.receive();
        (browser, welcome)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct Browser {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
}

impl Browser {
    fn receive(&mut self) -> Value {
        let message = self.socket.read().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    fn send(&mut self, message: Value) -> Value {
        self.socket
            .send(Message::text(message.to_string()))
            .unwrap();
        self.receive()
    }

    fn new_game(&mut self, first: Value, second: Value) -> Value {
        self.send(json!({"type": "new_game", "first": first, "second": second}))
    }

    fn play(&mut self, column: &str) -> Value {
        self.send(json!({"type": "play", "column": column}))
    }

    fn undo(&mut self) -> Value {
        self.send(json!({"type": "undo"}))
    }

    fn analyze(&mut self, on: bool) -> Value {
        self.send(json!({"type": "analyze", "on": on}))
    }

    /// Receives states until the analysis has a value for every move.
    fn wait_for_analysis(&mut self, mut state: Value) -> Value {
        while state["analysis"]["values"].as_array().unwrap().len()
            < state["legal"].as_array().unwrap().len()
        {
            state = self.receive();
        }
        state
    }

    /// Receives states until no engine is thinking.
    fn wait_for_engines(&mut self, mut state: Value) -> Value {
        while state["status"]["kind"] == "engine_turn" {
            state = self.receive();
        }
        state
    }

    /// Plays the first legal column for every human turn until the game ends.
    fn play_to_the_end(&mut self, state: Value) -> Value {
        let mut state = self.wait_for_engines(state);
        while state["status"]["kind"] == "human_turn" {
            state = self.play(state["legal"][0].as_str().unwrap());
            state = self.wait_for_engines(state);
        }
        state
    }
}

/// The `moves` of a state in which no move has an evaluation.
fn moves(columns: &[&str]) -> Value {
    columns
        .iter()
        .map(|column| json!({ "column": column }))
        .collect()
}

fn human() -> Value {
    json!("human")
}

fn engine(name: &str) -> Value {
    json!({ "engine": name })
}

fn net(playouts: u32) -> Value {
    json!({ "net": { "playouts": playouts } })
}

/// The names of the engines in `welcome`.
fn engine_names(welcome: &Value) -> Vec<&str> {
    let engines = welcome["engines"].as_array().unwrap();
    engines
        .iter()
        .map(|engine| engine["name"].as_str().unwrap())
        .collect()
}

/// A directory holding a page, inside one that holds a file which must not be
/// served. They are deleted on drop.
struct TestPage {
    parent: TempDir,
}

impl TestPage {
    /// Writes the files.
    fn new() -> Self {
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path();
        std::fs::create_dir(path.join("ui")).unwrap();
        std::fs::write(path.join("ui/index.html"), "<title>A page</title>").unwrap();
        std::fs::write(path.join("secret.txt"), "secret").unwrap();
        Self { parent }
    }

    /// Starts a server for the page.
    fn serve(&self) -> Server {
        Server::start(&["--ui", self.parent.path().join("ui").to_str().unwrap()])
    }
}

/// An engine written as a shell script: it answers `choose` by running
/// `on_choose`, which can read the command in `$line`, and any other command
/// properly. The file is deleted on drop.
#[cfg(unix)]
struct ScriptedEngine {
    script: NamedTempFile,
}

#[cfg(unix)]
impl ScriptedEngine {
    /// Writes the script.
    fn new(on_choose: &str) -> Self {
        let text = format!(
            r#"while read -r line; do case "$line" in
*hello*) echo '{{"reply":"hello","version":1}}';;
*new-game*) echo '{{"reply":"ready"}}';;
*choose*) {on_choose};;
esac; done"#
        );
        let script = NamedTempFile::new().unwrap();
        std::fs::write(&script, text).unwrap();
        Self { script }
    }

    /// Starts a server that offers this engine as `scripted`.
    fn serve(&self) -> Server {
        let option = format!("scripted=cmd:/bin/sh {}", self.script.path().display());
        Server::start(&["--engine", &option])
    }
}

/// The shell command that answers `choose` with `column`.
#[cfg(unix)]
fn reply_move(column: &str) -> String {
    format!(r#"echo '{{"reply":"move","column":"{column}"}}'"#)
}

#[test]
fn welcome_lists_the_engines() {
    let server = Server::start(&["--engine", "fixed=greedy:7"]);
    let (_, welcome) = server.connect();
    let names = [
        "easy", "medium", "hard", "perfect", "greedy", "random", "fixed",
    ];
    assert_eq!(engine_names(&welcome), names);
    assert_eq!(
        welcome["engines"][5],
        json!({"name": "random", "description": "Plays any legal move at random."})
    );
    assert_eq!(welcome["net"], Value::Null);
}

#[test]
fn a_net_that_the_server_does_not_have_is_an_error() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let reply = browser.new_game(human(), net(5));
    assert_eq!(
        reply,
        json!({"type": "error", "message": "there is no neural net"})
    );
}

#[test]
#[ignore = "needs the Python packages of trainer/"]
fn the_net_in_the_repository_plays_with_any_number_of_playouts() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let server = Server::start_in(&repository, &["--pace", "0"]);
    let (mut browser, welcome) = server.connect();
    assert_eq!(
        engine_names(&welcome)[6..],
        ["pure-net", "net-100", "net-800"]
    );
    assert_eq!(welcome["net"]["max_playouts"], 10_000);

    let state = browser.new_game(engine("pure-net"), net(20));
    assert_eq!(
        state["players"],
        json!({"first": {"engine": "pure-net"}, "second": {"net": {"playouts": 20}}})
    );
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"]["kind"], "finished");
    assert_eq!(
        state["moves"][0]["evaluation"]["kind"], "expected_score",
        "{state}"
    );

    // An undo ends a search that would take seconds or more.
    browser.new_game(human(), net(10_000));
    let start = Instant::now();
    for _ in 0..20 {
        browser.play("4");
        browser.undo();
    }
    let state = browser.new_game(net(1), human());
    browser.wait_for_engines(state);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_state_describes_the_game() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game(human(), human());
    browser.play("4");
    let state = browser.play("4");
    assert_eq!(
        state,
        json!({
            "type": "state",
            "players": {"first": "human", "second": "human"},
            "moves": [{"column": "4"}, {"column": "4"}],
            "board": [[], [], [], ["first", "second"], [], [], []],
            "winning_cells": [],
            "to_move": "first",
            "legal": ["1", "2", "3", "4", "5", "6", "7"],
            "can_undo": true,
            "status": {"kind": "human_turn"},
            "analysis": {"kind": "off"},
        })
    );
}

/// The moves to a position late enough that it is solved quickly. X wins at once in
/// column 1, and unless it plays there or in column 2, O wins with the next move.
const LATE_GAME: &str = "6477353636445377121212";

#[test]
fn the_analysis_says_what_each_move_is_worth_until_it_is_turned_off() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game(human(), human());
    for column in LATE_GAME.chars() {
        browser.play(&column.to_string());
    }
    let state = browser.analyze(true);
    let state = browser.wait_for_analysis(state);
    let values = state["analysis"]["values"].as_array().unwrap();
    assert_eq!(values.len(), 7);
    assert_eq!(
        values[0],
        json!({"column": "1", "result": "win", "moves": 1})
    );
    assert_eq!(
        values[2],
        json!({"column": "3", "result": "loss", "moves": 1})
    );

    // Another position is analyzed anew.
    let state = browser.play("2");
    let state = browser.wait_for_analysis(state);
    assert_eq!(
        state["moves"].as_array().unwrap().len(),
        LATE_GAME.len() + 1
    );

    assert_eq!(browser.analyze(false)["analysis"], json!({"kind": "off"}));
}

#[test]
fn a_finished_game_has_an_empty_analysis_and_a_new_game_keeps_it_on() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game(human(), human());
    for column in ["1", "2", "1", "2", "1", "2", "1"] {
        browser.play(column);
    }
    assert_eq!(
        browser.analyze(true)["analysis"],
        json!({"kind": "on", "values": []})
    );
    // The first moves are known in advance.
    let state = browser.new_game(human(), human());
    let state = browser.wait_for_analysis(state);
    assert_eq!(
        state["analysis"]["values"][3],
        json!({"column": "4", "result": "win", "moves": 21})
    );
    assert_eq!(browser.analyze(false)["analysis"], json!({"kind": "off"}));
}

#[test]
fn a_full_column_is_not_legal() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let mut state = browser.new_game(human(), human());
    for _ in 0..6 {
        state = browser.play("1");
    }
    assert_eq!(state["legal"], json!(["2", "3", "4", "5", "6", "7"]));
    assert_eq!(browser.play("1")["message"], "illegal move: 1");
}

#[test]
fn the_winner_and_the_winning_cells_arrive_in_the_last_state() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let mut state = browser.new_game(human(), human());
    for column in ["1", "2", "1", "2", "1", "2", "1"] {
        assert_eq!(state["winning_cells"], json!([]));
        state = browser.play(column);
    }
    assert_eq!(
        state["status"],
        json!({"kind": "finished", "winner": "first"})
    );
    let cells: Vec<Value> = (0..4)
        .map(|row| json!({"column": "1", "row": row}))
        .collect();
    assert_eq!(state["winning_cells"], json!(cells));
    assert_eq!(state["legal"], json!([]));
    assert_eq!(state["can_undo"], true);
    assert_eq!(browser.undo()["winning_cells"], json!([]));
}

#[test]
fn a_full_board_without_a_line_is_a_draw() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let mut state = browser.new_game(human(), human());
    for column in "547125662261271266215743771576315353334444".chars() {
        state = browser.play(&column.to_string());
    }
    assert_eq!(state["status"], json!({"kind": "finished", "winner": null}));
    assert_eq!(state["winning_cells"], json!([]));
}

#[test]
fn turning_the_analysis_on_twice_keeps_its_values() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game(human(), human());
    for column in LATE_GAME.chars() {
        browser.play(&column.to_string());
    }
    let state = browser.analyze(true);
    let values = browser.wait_for_analysis(state)["analysis"].clone();
    assert_eq!(browser.analyze(true)["analysis"], values);
}

#[test]
fn a_human_can_finish_a_game_against_greedy_on_either_side() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    for (first, second) in [(human(), engine("greedy")), (engine("greedy"), human())] {
        let state = browser.new_game(first, second);
        let state = browser.play_to_the_end(state);
        assert_eq!(state["status"]["kind"], "finished", "{state}");
        let drawn = state["status"]["winner"].is_null();
        let winning_cells = state["winning_cells"].as_array().unwrap();
        assert_eq!(winning_cells.is_empty(), drawn, "{state}");
        assert_eq!(state["legal"], json!([]));
    }
}

#[test]
fn a_human_can_finish_a_game_against_hard() {
    // Little time per move, or the game would take long.
    let server = Server::start(&["--pace", "0", "--movetime", "20"]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game(human(), engine("hard"));
    let state = browser.play_to_the_end(state);
    assert_eq!(state["status"]["kind"], "finished", "{state}");
}

#[test]
fn every_move_of_two_humans_can_be_undone() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let start = browser.new_game(human(), human());
    let end = browser.play_to_the_end(start.clone());
    let played = end["moves"].as_array().unwrap().len();
    let mut state = end;
    for left in (0..played).rev() {
        state = browser.undo();
        assert_eq!(state["moves"].as_array().unwrap().len(), left);
        assert_eq!(state["status"]["kind"], "human_turn");
        assert_eq!(state["can_undo"], left > 0);
    }
    assert_eq!(state, start);
}

#[test]
fn undo_against_an_engine_goes_back_to_the_human() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game(engine("greedy"), human());
    let before = browser.wait_for_engines(state);
    // Only the engine has moved, so there is no choice to take back.
    assert_eq!(before["can_undo"], false);
    assert_eq!(browser.undo()["message"], "nothing to undo");

    let state = browser.play(before["legal"][0].as_str().unwrap());
    let after = browser.wait_for_engines(state);
    assert_eq!(after["moves"].as_array().unwrap().len(), 3);
    assert_eq!(browser.undo(), before);
}

#[cfg(unix)]
#[test]
fn a_move_for_an_undone_position_is_ignored() {
    // Slow to answer a game that starts in column 1, with a move that would
    // also be legal in one that starts in column 2.
    let on_choose = format!(
        r#"case "$line" in *'"moves":["1"]'*) sleep 1; {};; *) {};; esac"#,
        reply_move("7"),
        reply_move("6")
    );
    let engine_script = ScriptedEngine::new(&on_choose);
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game(human(), engine("scripted"));
    assert_eq!(browser.play("1")["status"]["kind"], "engine_turn");
    // Let the engine start thinking about the move before it is undone.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(browser.undo()["moves"], json!([]));
    let state = browser.play("2");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["moves"], moves(&["2", "6"]));
}

#[cfg(unix)]
#[test]
fn evaluations_stay_with_their_moves_and_go_with_them_on_undo() {
    let reply = concat!(
        r#"echo '{"reply":"move","column":"5","#,
        r#""evaluation":{"kind":"estimate","score":-3,"depth":8}}'"#,
    );
    let engine_script = ScriptedEngine::new(reply);
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game(human(), engine("scripted"));
    let human_move = json!({"column": "1"});
    let engine_move = json!({
        "column": "5",
        "evaluation": {"kind": "estimate", "score": -3, "depth": 8},
    });
    let state = browser.play("1");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["moves"], json!([human_move, engine_move]));
    let state = browser.play("1");
    let state = browser.wait_for_engines(state);
    assert_eq!(
        state["moves"],
        json!([human_move, engine_move, human_move, engine_move])
    );
    assert_eq!(browser.undo()["moves"], json!([human_move, engine_move]));
    assert_eq!(browser.undo()["moves"], json!([]));
    // Nothing is left over for the next move.
    assert_eq!(browser.play("2")["moves"], moves(&["2"]));
}

/// Waits until `path` exists.
#[cfg(unix)]
fn wait_for_file(path: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !path.exists() {
        assert!(Instant::now() < deadline, "no {}", path.display());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn an_engine_gets_ready_while_the_human_thinks() {
    let folder = tempfile::tempdir().unwrap();
    let ready = folder.path().join("ready");
    let engine_script = ScriptedEngine::new(&reply_move("1"));
    // Reports that `new-game` has arrived by creating the file.
    let script = std::fs::read_to_string(&engine_script.script).unwrap();
    let reporting = script.replace(
        "*new-game*) ",
        &format!("*new-game*) : > {}; ", ready.display()),
    );
    assert_ne!(script, reporting);
    std::fs::write(&engine_script.script, reporting).unwrap();
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game(human(), engine("scripted"));
    // The human never moves.
    wait_for_file(&ready);
}

#[cfg(unix)]
#[test]
fn a_move_for_an_abandoned_game_is_ignored() {
    // The first engine to be asked answers 1, and every later one 7.
    let folder = tempfile::tempdir().unwrap();
    let first = folder.path().join("first");
    let on_choose = format!(
        "if mkdir {} 2>/dev/null; then sleep 1; {}; else sleep 1; {}; fi",
        first.display(),
        reply_move("1"),
        reply_move("7")
    );
    let engine_script = ScriptedEngine::new(&on_choose);
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game(engine("scripted"), human());
    wait_for_file(&first);
    // Also waiting for its first move, like the abandoned game.
    let state = browser.new_game(engine("scripted"), human());
    assert_eq!(state["status"]["kind"], "engine_turn");
    let state = browser.receive();
    assert_eq!(state["moves"], moves(&["7"]));
}

#[cfg(unix)]
#[test]
fn an_engine_that_resigns_ends_the_game_until_undone() {
    let engine_script = ScriptedEngine::new(r#"echo '{"reply":"resign"}'"#);
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game(human(), engine("scripted"));
    let state = browser.play("1");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"], json!({"kind": "engine_resigned"}));
    assert_eq!(state["to_move"], "second");
    assert_eq!(browser.play("3")["type"], "error");
    assert_eq!(browser.undo()["status"]["kind"], "human_turn");
}

#[cfg(unix)]
#[test]
fn an_illegal_engine_move_is_an_engine_failure() {
    // Always plays column 1, which is full after six moves.
    let engine_script = ScriptedEngine::new(&reply_move("1"));
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    let mut state = browser.new_game(human(), engine("scripted"));
    for column in ["1", "1", "1", "2"] {
        assert_eq!(state["status"]["kind"], "human_turn", "{state}");
        state = browser.play(column);
        state = browser.wait_for_engines(state);
    }
    assert_eq!(
        state["status"],
        json!({"kind": "engine_failed", "reason": "illegal move: 1"})
    );
    assert_eq!(state["moves"].as_array().unwrap().len(), 7);
}

#[cfg(unix)]
#[test]
fn an_engine_that_dies_is_restarted_after_an_undo() {
    // Dies when asked to reply to column 1.
    let on_choose = format!(
        r#"case "$line" in *'"moves":["1"]'*) exit;; *) {};; esac"#,
        reply_move("5")
    );
    let engine_script = ScriptedEngine::new(&on_choose);
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game(human(), engine("scripted"));
    let state = browser.play("1");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"]["kind"], "engine_failed");
    browser.undo();
    let state = browser.play("2");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["moves"], moves(&["2", "5"]));
}

#[test]
fn two_engines_play_a_game_by_themselves() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game(engine("greedy"), engine("random"));
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"]["kind"], "finished");
    assert_eq!(state["can_undo"], false);
}

#[test]
fn a_game_between_engines_is_slowed_to_the_pace() {
    let server = Server::start(&["--pace", "200"]);
    let (mut browser, _) = server.connect();
    let start = Instant::now();
    browser.new_game(engine("greedy"), engine("random"));
    for moves in 1..=4 {
        assert_eq!(browser.receive()["moves"].as_array().unwrap().len(), moves);
    }
    assert!(start.elapsed() >= Duration::from_millis(600));
}

#[test]
fn an_engine_that_follows_a_human_is_not_paced() {
    let server = Server::start(&["--pace", "10000"]);
    let (mut browser, _) = server.connect();
    browser.new_game(human(), engine("greedy"));
    for column in ["1", "2", "3"] {
        let start = Instant::now();
        let state = browser.play(column);
        browser.wait_for_engines(state);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

#[test]
fn bad_messages_get_an_error_and_change_nothing() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    assert_eq!(browser.play("1")["message"], "no game has been started");
    assert_eq!(browser.undo()["message"], "no game has been started");
    assert_eq!(browser.analyze(true)["message"], "no game has been started");
    let before = browser.new_game(human(), human());
    for (message, mentioned) in [
        (json!({"type": "play", "column": "8"}), "invalid column"),
        (json!({"type": "play", "column": 4}), "bad message"),
        (json!({"type": "castle"}), "castle"),
        (json!({"type": "undo", "steps": 3}), "steps"),
        (
            json!({"type": "new_game", "rows": 8, "first": "human", "second": "human"}),
            "rows",
        ),
        (
            json!({"type": "new_game", "first": "human", "second": {"engine": "stockfish"}}),
            "stockfish",
        ),
    ] {
        let error = browser.send(message);
        assert_eq!(error["type"], "error");
        let text = error["message"].as_str().unwrap();
        assert!(text.contains(mentioned), "{text}");
    }
    let mut after = browser.play("1");
    assert_eq!(after["moves"], moves(&["1"]));
    after = browser.undo();
    assert_eq!(after, before);
}

#[test]
fn each_connection_has_its_own_game() {
    let server = Server::start(&[]);
    let (mut one, _) = server.connect();
    let (mut two, _) = server.connect();
    one.new_game(human(), human());
    two.new_game(human(), human());
    one.play("1");
    assert_eq!(two.play("7")["moves"], moves(&["7"]));
}

#[test]
fn the_page_is_served_from_the_ui_directory() {
    let page = TestPage::new();
    let response = page.serve().get("/");
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("content-type: text/html"), "{response}");
    assert!(response.ends_with("<title>A page</title>"), "{response}");
}

#[test]
fn the_page_may_not_load_anything_from_elsewhere() {
    let page = TestPage::new();
    let response = page.serve().get("/");
    assert!(
        response.contains("content-security-policy: default-src 'none'; script-src 'self';"),
        "{response}"
    );
    assert!(response.contains("x-content-type-options: nosniff"));
}

#[test]
fn files_outside_the_ui_directory_are_not_served() {
    let page = TestPage::new();
    let server = page.serve();
    for path in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/..%2fsecret.txt",
        "/..%5csecret.txt",
        "/x/../../secret.txt",
        "//etc/passwd",
        "/%2fetc%2fpasswd",
    ] {
        let response = server.get(path);
        assert!(response.starts_with("HTTP/1.1 404"), "{path}: {response}");
    }
}

#[test]
fn the_browser_cannot_choose_a_program_to_run() {
    let folder = tempfile::tempdir().unwrap();
    let trace = folder.path().join("trace");
    let touch = format!("touch {}", trace.display());
    let server = Server::start(&["--engine", "fixed=greedy:0"]);
    let (mut browser, _) = server.connect();
    for name in [
        // How an engine is given on the command line, but not by its name.
        format!("cmd:{touch}"),
        format!("fixed=cmd:{touch}"),
        "greedy:0".to_owned(),
        // Attempts to have a shell run something.
        format!("greedy; {touch}"),
        format!("$({touch})"),
        format!("`{touch}`"),
        format!("greedy\n{touch}"),
        String::new(),
    ] {
        let reply = browser.new_game(engine(&name), engine(&name));
        assert_eq!(reply["type"], "error", "{name:?}: {reply}");
    }
    assert!(!trace.exists());
}

#[test]
fn garbage_is_answered_with_an_error() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let nested = "[".repeat(4000);
    for text in ["", "null", "[]", "{", "\u{0}", "quit", &nested] {
        browser.socket.send(Message::text(text)).unwrap();
        assert_eq!(browser.receive()["type"], "error", "{text:?}");
    }
    let state = browser.new_game(human(), human());
    assert_eq!(state["type"], "state");
}

#[test]
fn an_oversized_message_closes_only_its_own_connection() {
    let server = Server::start(&[]);
    let (mut attacker, _) = server.connect();
    let (mut other, _) = server.connect();
    attacker
        .socket
        .send(Message::text("x".repeat(4097)))
        .unwrap();
    while let Ok(message) = attacker.socket.read() {
        assert!(message.is_close(), "{message}");
    }
    assert_eq!(other.new_game(human(), human())["type"], "state");
}

#[test]
fn another_websites_page_cannot_connect() {
    let server = Server::start(&[]);
    let url = format!("ws://{}/ws", server.address);
    let mut request = url.into_client_request().unwrap();
    let origin = "https://example.com".parse().unwrap();
    request.headers_mut().insert("Origin", origin);
    let Err(tungstenite::Error::Http(response)) = tungstenite::connect(request) else {
        panic!("the server accepted the connection");
    };
    assert_eq!(response.status(), 403);
}

#[test]
fn bad_engine_options_stop_the_server_at_startup() {
    for (option, mentioned) in [
        ("greedy", "NAME=SPEC"),
        ("greedy=random", "two engines"),
        ("mine=chess", "unknown player"),
        ("mine=cmd:/no/such/program", "cannot start"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_c4-server"))
            .args(["--port", "0", "--engine", option])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(mentioned), "{option}: {stderr}");
    }
}
