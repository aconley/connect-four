# Connect 4

Connect 4 engine in Rust: rules core, live alpha-beta search, and AlphaZero-style self-play. Includes the torus variant British Donuts.

## Play in the browser

With Rust and a current [Node.js](https://nodejs.org) (24 or later, with npm 11.10 or later) installed:

```sh
npm --prefix ui ci
npm --prefix ui run build
cargo run --release -p c4-server
```

Then open <http://localhost:8080>. To play against another program that speaks the engine protocol, offer it to the page with `cargo run --release -p c4-server -- --engine "NAME=cmd:<command line>"`; `--help` lists the other options.

While working on the page, leave the server running and use `npm run dev` in `ui/`, which reloads as you edit.

## Engines

`easy`, `medium` and `hard` search for their moves while you play, looking one move ahead, five moves (counting both sides'), and as far as the time allows. `hard` usually sees to the end of the game, so it plays perfectly. The page can show how the engine expects the game to end: open "Engine's evaluation" below the board.

Tick "Show who controls each square" below the board to color the empty squares where only one side can still place: blue for X, and red for O.

Tick "Show what each move is worth" to see how far ahead the side to move ends up after each move, if both sides then play perfectly. The best moves are green. The numbers come from the exact solution of the game, not from the engine you play against. The first time takes about ten seconds for Connect 4.

`greedy` leaves you as few legal squares as it can, `random` plays anything, and `perfect` looks its moves up in the solved game. Every engine can also be played in the terminal, for example with `cargo run --release -p c4-referee -- play --opponent medium`.

## Comparing engines

`c4-referee tournament` plays every engine against every other, rates them, and grades their moves against perfect play:

```sh
cargo run --release -p c4-referee -- tournament random greedy easy medium hard perfect
```

On Connect 4, with 100 games between every two engines, this takes about half a minute and prints:

```text
player      Elo  wins  draws  losses  mistakes  points lost/move
perfect:5  +315   304    196       0      0.0%             0.000
hard:4     +267   250    250       0      0.0%             0.000
medium:3   +173   218    201      81      6.4%             0.098
easy:2      +26   147    164     189     10.8%             0.160
greedy:1    -78   130     85     285     18.2%             0.253
random:0   -703     1      4     495     52.0%             0.881
```

A mistake is a move that gives points away compared with perfect play. Elo depends on who else is playing, so compare ratings only within one table. Two engines that never make a mistake can still differ in Elo: `perfect` prefers moves that are hard to answer correctly, so it beats the weaker engines more often than `hard` does.

## Perfect play

`c4-oracle` solves either variant completely. The first player wins both by 2, which is why the second player gets a komi of 2.

```sh
cargo run --release -p c4-oracle -- solve --rules donuts --out target/donuts.table
cargo run --release -p c4-oracle -- query --table target/donuts.table a1 b2
```

`query` shows the position after the given moves, its result under perfect play, and the result of each move from there.

The `perfect` engine plays from the same solution and never gives a point away. Choose it in the browser, or as an opponent in the terminal with `cargo run --release -p c4-referee -- play --opponent perfect`. It solves the game itself when the first game starts, which takes about ten seconds for Connect 4.

## Training a neural net

`trainer/` teaches a neural net to play by letting it play against itself, in the style of AlphaZero. It starts knowing only the rules. This needs Rust and [uv](https://docs.astral.sh/uv/) 0.11 or later, which installs PyTorch and the other packages the first time (over 5 GB on Linux, where they include GPU support):

```sh
uv run --directory trainer python -m c4_trainer.learn runs/donuts --config configs/donuts.toml --rounds 20
```

After each round of games, it prints how often the net gives away a win or a draw in positions from random games, compared with the exact solution. The net gets no help from the solution. Everything is kept in `trainer/runs/donuts`. To go on after stopping, run the same command again. For more rounds, also raise `--rounds`. To try other settings, write another file like `trainer/configs/donuts.toml`; `trainer/c4_trainer/config.py` explains what can go in it.

To compare, `configs/squares-perfect-play.toml` lets a net learn from the exact solution instead of from its own games. The positions that it is graded on are left out of what it learns from, apart from the first two moves of a game.

### On a rented graphics card

On a computer with an NVIDIA graphics card and Linux, add `--device cuda`. Without one, [Modal](https://modal.com) rents them by the second. Create an account there, and connect this computer to it once:

```sh
uv run --directory trainer --group modal modal setup
```

Then start a run. The first time, Modal takes several minutes to install everything:

```sh
uv run --directory trainer --group modal modal run --detach modal_app.py --name squares-large --config configs/squares-large.toml --rounds 30
```

This costs between $1 and $2.50 an hour (December 2026), depending on which kind of card is free. The run goes on in the cloud even after Ctrl-C or when this computer is off, and stops after its last round, or after about six hours. The page that Modal links to when it starts shows what it prints, and can stop it. Once it has stopped, the same command goes on where it was, up to the number of `--rounds`. Don't start it again before that: both would write to the same folder.

To copy the results to `trainer/runs/squares-large`, during the run or after it (this replaces a folder of that name):

```sh
mkdir -p trainer/runs
uv run --directory trainer --group modal modal volume get --force c4-runs squares-large runs
```

## Playing against a trained net

The engine `alphazero` searches with a trained net. [`nets/`](nets/README.md) has one for each variant, so there is no need to train one first. This needs the page from [Play in the browser](#play-in-the-browser), and [uv](https://docs.astral.sh/uv/), which installs the same packages as for training the first time (over 5 GB on Linux). To offer both nets in the browser:

```sh
cargo build --release -p c4-engine
runtime=$(uv run --directory trainer python -m c4_trainer.onnx_runtime)
alphazero="cmd:target/release/c4-engine --player alphazero --onnx-runtime $runtime"
cargo run --release -p c4-server -- --engine "alphazero-squares=$alphazero --net nets/squares.onnx" --engine "alphazero-donuts=$alphazero --net nets/donuts.onnx"
```

In the fish shell, write `set runtime (uv ...)` and `set alphazero "cmd:..."` for the second and third lines.

Each net knows one variant only, and the engine refuses to play the other. It looks at 800 positions for each move, which `--simulations` changes. That takes a fraction of a second without a graphics card. It does not say how it expects the game to end.

To play against a net of your own, give `--net` its file, such as `trainer/runs/squares-large/nets/0030.onnx` for round 30 of the run above.

The text in quotes from `cmd:` on, still in quotes, is also a player for `c4-referee`. A path with spaces in it needs its own quotes. The engine always answers the same position with the same move, so two nets that play each other repeat the same two games. To compare nets, let each play against `easy` and `medium` in a tournament.
