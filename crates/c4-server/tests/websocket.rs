//! Plays games against the `c4-server` binary over a real WebSocket.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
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
        let mut process = Command::new(env!("CARGO_BIN_EXE_c4-server"))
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

    fn new_game(&mut self, topology: &str, first: Value, second: Value) -> Value {
        self.send(json!({
            "type": "new_game", "topology": topology, "komi": 2, "first": first, "second": second,
        }))
    }

    fn play(&mut self, square: &str) -> Value {
        self.send(json!({"type": "play", "square": square}))
    }

    fn analyze(&mut self, on: bool) -> Value {
        self.send(json!({"type": "analyze", "on": on}))
    }

    /// Receives states until the game is solved.
    fn wait_for_analysis(&mut self, mut state: Value) -> Value {
        while state["analysis"]["kind"] == "solving" {
            state = self.receive();
        }
        state
    }

    fn undo(&mut self) -> Value {
        self.send(json!({"type": "undo"}))
    }

    /// Receives states until no engine is thinking.
    fn wait_for_engines(&mut self, mut state: Value) -> Value {
        while state["status"]["kind"] == "engine_turn" {
            state = self.receive();
        }
        state
    }

    /// Plays the first legal square for every human turn until the game ends.
    fn play_to_the_end(&mut self, state: Value) -> Value {
        let mut state = self.wait_for_engines(state);
        while state["status"]["kind"] == "human_turn" {
            state = self.play(state["legal"][0].as_str().unwrap());
            state = self.wait_for_engines(state);
        }
        state
    }
}

fn human() -> Value {
    json!("human")
}

fn engine(name: &str) -> Value {
    json!({ "engine": name })
}

/// A directory holding a page, inside one that holds a file which must not be
/// served. Deleted on drop.
struct TestPage {
    parent: PathBuf,
}

impl TestPage {
    /// Writes the files; `test` keeps those of parallel tests apart.
    fn new(test: &str) -> Self {
        let name = format!("c4-server-page-{test}-{}", std::process::id());
        let parent = std::env::temp_dir().join(name);
        std::fs::create_dir_all(parent.join("ui")).unwrap();
        std::fs::write(parent.join("ui/index.html"), "<title>A page</title>").unwrap();
        std::fs::write(parent.join("secret.txt"), "secret").unwrap();
        Self { parent }
    }

    /// Starts a server for the page.
    fn serve(&self) -> Server {
        Server::start(&["--ui", self.parent.join("ui").to_str().unwrap()])
    }
}

impl Drop for TestPage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.parent);
    }
}

/// An engine written as a shell script: it answers `choose` by running
/// `on_choose`, which can read `$rules` and `$moves` (the arguments of those
/// commands), and any other command properly. The file is deleted on drop.
#[cfg(unix)]
struct ScriptedEngine {
    path: PathBuf,
}

#[cfg(unix)]
impl ScriptedEngine {
    /// Writes the script; `test` keeps the files of parallel tests apart.
    fn new(test: &str, on_choose: &str) -> Self {
        let name = format!("c4-server-{test}-{}.sh", std::process::id());
        let path = std::env::temp_dir().join(name);
        let script = format!(
            "while read command rest; do case $command in \
         protocol) echo 'protocol 1';; choose) {on_choose};; rules) rules=$rest; echo ok;; position) moves=$rest; echo ok;; \
         quit) exit;; *) echo ok;; \
         esac; done"
        );
        std::fs::write(&path, script).unwrap();
        Self { path }
    }

    /// Starts a server that offers this engine as `scripted`.
    fn serve(&self) -> Server {
        let option = format!("scripted=cmd:/bin/sh {}", self.path.display());
        Server::start(&["--engine", &option])
    }
}

#[cfg(unix)]
impl Drop for ScriptedEngine {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[test]
fn welcome_lists_the_engines_and_variants() {
    let server = Server::start(&["--engine", "fixed=greedy:7"]);
    let (_, welcome) = server.connect();
    assert_eq!(
        welcome,
        json!({
            "type": "welcome",
            "engines": ["easy", "medium", "hard", "greedy", "random", "perfect", "fixed"],
            "variants": [
                {"topology": "plane", "default_komi": 2},
                {"topology": "torus", "default_komi": 2},
            ],
        })
    );
}

#[test]
fn the_state_describes_the_game() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), human());
    browser.play("a1");
    let mut state = browser.play("c3");
    let legal = state["legal"].take();
    assert_eq!(
        state,
        json!({
            "type": "state",
            "topology": "plane",
            "komi": 2,
            "players": {"first": "human", "second": "human"},
            "moves": ["a1", "c3"],
            "pieces": {"first": ["a1"], "second": ["c3"]},
            "margin": -2,
            "to_move": "first",
            "legal": null,
            "control": {
                "first": ["b1", "a2"],
                "second": ["c2", "b3", "d3", "c4"],
            },
            "can_undo": true,
            "evaluation": null,
            "analysis": null,
            "status": {"kind": "human_turn"},
        })
    );
    // Every square but the two pieces and the neighbors of c3.
    assert_eq!(legal.as_array().unwrap().len(), 25 - 2 - 4);
    assert!(!legal.as_array().unwrap().contains(&json!("c2")));
}

#[test]
fn a_torus_game_allows_the_center_and_wraps_around() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game("torus", human(), human());
    assert_eq!(state["legal"].as_array().unwrap().len(), 25);
    let state = browser.play("a1");
    assert!(!state["legal"].as_array().unwrap().contains(&json!("e1")));
}

#[test]
fn a_human_can_finish_a_game_against_greedy_on_either_side() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    for (first, second) in [(human(), engine("greedy")), (engine("greedy"), human())] {
        let state = browser.new_game("plane", first, second);
        let state = browser.play_to_the_end(state);
        assert_eq!(state["status"]["kind"], "finished", "{state}");
        let winner = match state["margin"].as_i64().unwrap() {
            0 => Value::Null,
            margin if margin > 0 => json!("first"),
            _ => json!("second"),
        };
        assert_eq!(state["status"]["winner"], winner);
        assert_eq!(state["legal"], json!([]));
    }
}

#[test]
fn a_side_that_cannot_place_passes_automatically() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let start = browser.new_game("plane", human(), human());
    let end = browser.play_to_the_end(start);
    let moves = end["moves"].as_array().unwrap();
    let placed = moves.iter().filter(|mv| *mv != "pass").count();
    assert!(placed < moves.len(), "this game has no pass: {end}");
    // Undoing takes back one placement, along with any passes after it.
    for left in (0..placed).rev() {
        let state = browser.undo();
        let moves = state["moves"].as_array().unwrap();
        assert_eq!(moves.iter().filter(|mv| *mv != "pass").count(), left);
        assert_eq!(state["status"]["kind"], "human_turn");
        assert_eq!(state["can_undo"], left > 0);
    }
}

#[test]
fn undo_against_an_engine_goes_back_to_the_human() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game("plane", engine("greedy"), human());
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
    // Slow to answer 1. a1, and with a move that would be legal after 1. b1.
    let engine_script = ScriptedEngine::new(
        "undone",
        "case $moves in *a1) sleep 1; echo 'bestmove e5';; *) echo 'bestmove a5';; esac",
    );
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), engine("scripted"));
    assert_eq!(browser.play("a1")["status"]["kind"], "engine_turn");
    // Let the engine start thinking about the move before it is undone.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(browser.undo()["moves"], json!([]));
    let state = browser.play("b1");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["moves"], json!(["b1", "a5"]));
}

#[cfg(unix)]
#[test]
fn an_engine_gets_ready_while_the_human_thinks() {
    let ready = std::env::temp_dir().join(format!("c4-server-ready-{}", std::process::id()));
    let engine_script = ScriptedEngine::new("ready", "echo 'bestmove e5'");
    // Reports that `rules` has arrived by creating the file.
    let script = std::fs::read_to_string(&engine_script.path).unwrap();
    let reporting = script.replace(
        "rules=$rest;",
        &format!("rules=$rest; : > {};", ready.display()),
    );
    assert_ne!(script, reporting);
    std::fs::write(&engine_script.path, reporting).unwrap();
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), engine("scripted"));
    // The human never moves.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !ready.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the engine is not set up"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_file(ready).unwrap();
}

#[cfg(unix)]
#[test]
fn a_move_for_an_abandoned_game_is_ignored() {
    let engine_script = ScriptedEngine::new(
        "abandoned",
        "sleep 1; case $rules in *plane*) echo 'bestmove a1';; *) echo 'bestmove e5';; esac",
    );
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game("plane", engine("scripted"), human());
    // Also waiting for its first move, like the abandoned game.
    let state = browser.new_game("torus", engine("scripted"), engine("scripted"));
    assert_eq!(state["status"]["kind"], "engine_turn");
    let state = browser.receive();
    assert_eq!(state["topology"], "torus");
    assert_eq!(state["moves"], json!(["e5"]));
}

#[cfg(unix)]
#[test]
fn an_engine_that_resigns_ends_the_game_until_undone() {
    let engine_script = ScriptedEngine::new("resigns", "echo resign");
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), engine("scripted"));
    let state = browser.play("a1");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"], json!({"kind": "engine_resigned"}));
    assert_eq!(state["to_move"], "second");
    assert_eq!(browser.play("c1")["type"], "error");
    assert_eq!(browser.undo()["status"]["kind"], "human_turn");
}

#[cfg(unix)]
#[test]
fn an_illegal_engine_move_is_an_engine_failure() {
    let engine_script = ScriptedEngine::new("illegal", "echo 'bestmove a2'");
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), engine("scripted"));
    let state = browser.play("a1");
    let state = browser.wait_for_engines(state);
    assert_eq!(
        state["status"],
        json!({"kind": "engine_failed", "reason": "illegal move: a2"})
    );
    assert_eq!(state["moves"], json!(["a1"]));
}

#[cfg(unix)]
#[test]
fn an_engine_that_dies_is_restarted_after_an_undo() {
    // Dies when asked to reply to a1.
    let engine_script = ScriptedEngine::new(
        "dies",
        "case $moves in *a1) exit;; *) echo 'bestmove a5';; esac",
    );
    let server = engine_script.serve();
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), engine("scripted"));
    let state = browser.play("a1");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"]["kind"], "engine_failed");
    browser.undo();
    let state = browser.play("b1");
    let state = browser.wait_for_engines(state);
    assert_eq!(state["moves"], json!(["b1", "a5"]));
}

#[test]
fn two_engines_play_a_game_by_themselves() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game("torus", engine("greedy"), engine("random"));
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"]["kind"], "finished");
    assert_eq!(state["can_undo"], false);
}

#[test]
fn the_perfect_engine_plays_a_whole_game() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game("torus", engine("greedy"), engine("perfect"));
    let state = browser.wait_for_engines(state);
    assert_eq!(state["status"]["kind"], "finished");
    assert_ne!(state["status"]["winner"], "first", "perfect lost");
}

#[test]
fn the_state_has_the_evaluation_of_an_engine_that_searches() {
    let server = Server::start(&["--pace", "0", "--movetime", "60000"]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game("torus", engine("hard"), human());
    assert_eq!(state["evaluation"], Value::Null);
    let state = browser.wait_for_engines(state);
    assert_eq!(state["evaluation"], json!({"points": 0.0, "exact": true}));
    // The evaluation belongs to the engine's move, so it goes away after another.
    let state = browser.play(state["legal"][0].as_str().unwrap());
    assert_eq!(state["evaluation"], Value::Null);
}

#[test]
fn an_undo_drops_the_evaluation() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    browser.new_game("torus", human(), engine("easy"));
    let state = browser.play("a1");
    let state = browser.wait_for_engines(state);
    assert_ne!(state["evaluation"], Value::Null);
    assert_eq!(browser.undo()["evaluation"], Value::Null);
}

#[cfg(unix)]
#[test]
fn an_external_engine_can_give_an_evaluation() {
    let script = ScriptedEngine::new(
        "evaluation",
        "echo info depth 3; echo info nodes 10; echo info time 1; \
         echo info score -0.5 est; echo bestmove a1",
    );
    let server = script.serve();
    let (mut browser, _) = server.connect();
    let state = browser.new_game("plane", engine("scripted"), human());
    let state = browser.wait_for_engines(state);
    assert_eq!(state["evaluation"], json!({"points": -0.5, "exact": false}));
}

#[test]
fn an_engine_that_does_not_search_has_no_evaluation() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    let state = browser.new_game("torus", engine("greedy"), human());
    let state = browser.wait_for_engines(state);
    assert_eq!(state["moves"].as_array().unwrap().len(), 1);
    assert_eq!(state["evaluation"], Value::Null);
}

#[test]
fn the_analysis_says_what_every_move_is_worth() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game("torus", human(), human());
    let state = browser.analyze(true);
    // At the usual komi the game is a draw, and on the torus every first move is the
    // same.
    let analysis = &browser.wait_for_analysis(state)["analysis"];
    assert_eq!(analysis["kind"], "solved");
    assert_eq!(analysis["margin"], 0);
    let moves = analysis["moves"].as_array().unwrap();
    assert_eq!(moves.len(), 25);
    assert_eq!(moves[0], json!({"square": "a1", "margin": 0}));
    assert!(moves.iter().all(|mv| mv["margin"] == 0));
}

#[test]
fn a_move_leads_to_the_margin_that_the_analysis_gave() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game("torus", human(), human());
    let state = browser.analyze(true);
    let mut state = browser.wait_for_analysis(state);
    while state["status"]["kind"] == "human_turn" {
        // The last move is often a bad one, so that the margin changes.
        let mv = state["analysis"]["moves"].as_array().unwrap().last();
        let mv = mv.unwrap().clone();
        state = browser.play(mv["square"].as_str().unwrap());
        assert_eq!(state["analysis"]["margin"], mv["margin"]);
    }
    assert_eq!(state["analysis"]["margin"], state["margin"]);
    assert_eq!(state["analysis"]["moves"], json!([]));
}

#[test]
fn the_analysis_stays_on_in_the_next_game_until_it_is_turned_off() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game("torus", human(), human());
    let state = browser.analyze(true);
    browser.wait_for_analysis(state);
    let state = browser.new_game("torus", human(), human());
    assert_eq!(state["analysis"]["kind"], "solved");
    assert!(browser.analyze(false)["analysis"].is_null());
}

#[test]
fn another_variant_can_be_analyzed_while_the_first_is_being_solved() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), human());
    assert_eq!(browser.analyze(true)["analysis"]["kind"], "solving");
    let state = browser.new_game("torus", human(), human());
    let state = browser.wait_for_analysis(state);
    assert_eq!(state["topology"], "torus");
    assert_eq!(state["analysis"]["moves"].as_array().unwrap().len(), 25);
}

#[test]
fn an_analysis_that_was_turned_off_early_can_be_turned_on_again() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game("torus", human(), human());
    browser.analyze(true);
    browser.analyze(false);
    let state = browser.analyze(true);
    let mut state = browser.wait_for_analysis(state);
    while state["analysis"].is_null() {
        // The answer to turning it off may come after the solution.
        state = browser.receive();
    }
    assert_eq!(state["analysis"]["kind"], "solved");
}

#[test]
fn the_moves_of_an_engine_are_analyzed_too() {
    let server = Server::start(&["--pace", "0"]);
    let (mut browser, _) = server.connect();
    browser.new_game("torus", human(), engine("perfect"));
    let state = browser.analyze(true);
    browser.wait_for_analysis(state);
    let state = browser.play("a1");
    assert_eq!(state["status"]["kind"], "engine_turn");
    assert_eq!(state["legal"], json!([]));
    assert_eq!(state["analysis"]["moves"].as_array().unwrap().len(), 20);
    // A perfect move changes nothing.
    let margin = state["analysis"]["margin"].clone();
    assert_eq!(browser.receive()["analysis"]["margin"], margin);
}

#[test]
fn a_game_goes_on_while_it_is_being_solved() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    browser.new_game("plane", human(), human());
    assert_eq!(
        browser.analyze(true)["analysis"],
        json!({"kind": "solving"})
    );
    let state = browser.play("a1");
    assert_eq!(state["moves"], json!(["a1"]));
    assert_eq!(state["analysis"], json!({"kind": "solving"}));
}

#[test]
fn a_game_between_engines_is_slowed_to_the_pace() {
    let server = Server::start(&["--pace", "200"]);
    let (mut browser, _) = server.connect();
    let start = Instant::now();
    browser.new_game("plane", engine("greedy"), engine("random"));
    for moves in 1..=4 {
        assert_eq!(browser.receive()["moves"].as_array().unwrap().len(), moves);
    }
    assert!(start.elapsed() >= Duration::from_millis(600));
}

#[test]
fn an_engine_is_paced_only_when_it_does_not_follow_a_human() {
    let server = Server::start(&["--pace", "300", "--engine", "fixed=greedy:0"]);
    let (mut browser, _) = server.connect();
    let mut state = browser.new_game("plane", human(), engine("fixed"));
    let mut paced_moves = 0;
    while state["status"]["kind"] != "finished" {
        let follows_human = state["status"]["kind"] == "human_turn";
        let start = Instant::now();
        if follows_human {
            state = browser.play(state["legal"][0].as_str().unwrap());
        }
        if state["status"]["kind"] == "engine_turn" {
            state = browser.receive();
        }
        if follows_human {
            assert!(start.elapsed() < Duration::from_millis(300), "{state}");
        } else {
            // A little less, because the wait began before `start`.
            assert!(start.elapsed() > Duration::from_millis(200), "{state}");
            paced_moves += 1;
        }
    }
    assert!(paced_moves > 0, "the human never had to pass: {state}");
}

#[test]
fn bad_messages_get_an_error_and_change_nothing() {
    let server = Server::start(&[]);
    let (mut browser, _) = server.connect();
    assert_eq!(browser.play("a1")["message"], "no game has been started");
    let error = browser.analyze(true);
    assert_eq!(error["message"], "no game has been started");
    let before = browser.new_game("plane", human(), human());
    for (message, mentioned) in [
        (json!({"type": "play", "square": "c3"}), "illegal move: c3"),
        (json!({"type": "play", "square": "f1"}), "f1"),
        (json!({"type": "castle"}), "castle"),
        (json!({"type": "undo", "steps": 3}), "steps"),
        (
            json!({"type": "new_game", "topology": "plane", "komi": 2,
                "first": "human", "second": {"engine": "stockfish"}}),
            "stockfish",
        ),
    ] {
        let error = browser.send(message);
        assert_eq!(error["type"], "error");
        let text = error["message"].as_str().unwrap();
        assert!(text.contains(mentioned), "{text}");
    }
    let mut after = browser.play("a1");
    assert_eq!(after["moves"], json!(["a1"]));
    after = browser.undo();
    assert_eq!(after, before);
}

#[test]
fn each_connection_has_its_own_game() {
    let server = Server::start(&[]);
    let (mut one, _) = server.connect();
    let (mut two, _) = server.connect();
    one.new_game("plane", human(), human());
    two.new_game("plane", human(), human());
    one.play("a1");
    assert_eq!(two.play("e5")["moves"], json!(["e5"]));
}

#[test]
fn the_page_is_served_from_the_ui_directory() {
    let page = TestPage::new("served");
    let response = page.serve().get("/");
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("content-type: text/html"), "{response}");
    assert!(response.ends_with("<title>A page</title>"), "{response}");
}

#[test]
fn the_page_may_not_load_anything_from_elsewhere() {
    let page = TestPage::new("policy");
    let response = page.serve().get("/");
    assert!(
        response.contains("content-security-policy: default-src 'none'; script-src 'self';"),
        "{response}"
    );
    assert!(response.contains("x-content-type-options: nosniff"));
}

#[test]
fn files_outside_the_ui_directory_are_not_served() {
    let page = TestPage::new("outside");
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
    let trace = std::env::temp_dir().join(format!("c4-server-trace-{}", std::process::id()));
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
        let reply = browser.new_game("plane", engine(&name), engine(&name));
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
    let state = browser.new_game("plane", human(), human());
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
    assert_eq!(other.new_game("plane", human(), human())["type"], "state");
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
