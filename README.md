# Connect 4

Connect 4 engine in Rust, on the way to an AlphaZero-style player that learns the game by playing against itself. So far it has the rules, players that search ahead and two simple ones, an exact solver with a player that never errs, a page to play on, a referee that runs tournaments, and a neural net that learns the game, with a player that searches with it. It follows [British Squares](https://github.com/aconley/british-squares), and starts from parts of it.

## Play in the browser

With Rust and a current [Node.js](https://nodejs.org) (24 or later, with npm 11.10 or later) installed:

```sh
npm --prefix ui ci
npm --prefix ui run build
cargo run --release -p c4-server
```

Then open <http://localhost:8080> and click a column to drop a piece there. Either side can be you or an engine, and the page says what the chosen engine does.

The trained neural net is among them if the Python packages of `trainer/` are installed, because one of them has the library that runs it. With [uv](https://docs.astral.sh/uv/), this installs them, several GB in all:

```sh
uv sync --directory trainer
```

`pure-net` plays the move that the net likes best, without any search. `net-100` and `net-800` look at that many more positions first, on top of what they still know from their last move, and with `net-custom` you choose the number of playouts, which is the same thing. The net has no time limit.

To play against another program that speaks the engine protocol, offer it to the page with `cargo run --release -p c4-server -- --engine "NAME=cmd:<command line>"`; `--help` lists the other options.

Tick "Show what each move is worth" to see, in each column, how the game ends after that move if nobody then makes a mistake: `W4` is a win with the 4th piece from now, `L7` a loss to the opponent's 7th, and `D` a draw. The best moves have a ring. After the first few moves this takes some seconds. In a game with an engine, tick "Show what the engines think" to see next to each of its moves how it judged the position: `W4`, `L7` or `D` if it was certain, and otherwise its estimate, such as `+35/14`, where higher is better for the engine, which looked 14 moves ahead. A neural net gives the score that it expects, such as `72%`, where a win counts 100%, a draw 50% and a loss nothing, until its search has seen for certain how the game ends. The random and greedy engines do not say.

While working on the page, leave the server running and use `npm run dev` in `ui/`, which reloads as you edit.

## Play in the terminal

This needs only Rust:

```sh
cargo run --release -p c4-referee -- play --opponent medium
```

Type the number of a column, 1 to 7, to drop a piece there; `help` lists the other commands. You are X and move first, unless you add `--side second`.

## Players

- `easy`, `medium` and `hard` look ahead with alpha-beta search, and judge the positions where they stop mainly by the empty cells that would complete four in a line. `easy` looks only at its own next move, though it sees whether that lets you win at once, or gives it two ways to win. `medium` looks five plies (one side's turn each) ahead. `hard` looks as far as its time allows, which late in a game is to the end.
- `perfect` never gives anything away: it wins as soon as it can, and otherwise holds out as long as it can. It solves the position to the end of the game. The first 6 pieces are worked out in advance; after them, a move usually takes a second or two, and rarely more than 10, until about 12 pieces are on the board.
- `greedy` wins if it can. Otherwise it avoids the moves that let you win at once, and among the rest plays as near the center as it can.
- `random` plays any legal move.
- `pure-net`, `net-100` and `net-800` are the trained neural net, without a search and with one of 100 or 800 positions. Only the page offers them.

A player can also be another program: `--opponent "cmd:<command line>"` runs one that speaks the [engine protocol](crates/c4-protocol/src/lib.rs), as `c4-engine` does. That is also how the net plays [in a tournament](#playing-against-a-trained-net).

## Solving positions

`c4-solver` finds the exact result of a position, given as its moves, one column digit each:

```sh
cargo run --release -p c4-solver -- query 4453
```

It prints what each legal move is worth, best first.

The first moves of a game take the longest to solve, minutes for the empty board. So the results for all positions with up to 6 pieces are part of the programs, in `crates/c4-solver/openings.bin`. This made them, and with more `--pieces` it extends them:

```sh
cargo run --release -p c4-solver -- openings crates/c4-solver/openings.bin
```

It takes over an hour, but it can be stopped and run again, and goes on where it was.

## Comparing players

A tournament plays every player against every other and rates them:

```sh
cargo run --release -p c4-referee -- tournament random greedy easy medium hard
```

With 100 games between every two players, this prints something like the following, in under a minute:

```text
player     Elo  wins  draws  losses
hard:4    +450   361     13      26
medium:3  +232   280     13     107
easy:2     -10   166     28     206
greedy:1   -57   146     28     226
random:0  -613     6      0     394
```

The games come in pairs. Both games of a pair begin with the same few random moves, and the players swap sides, so that a lucky opening helps both equally. `--opening-moves` sets how many. Each move gets 20 ms, unless you set `--movetime` (in milliseconds) or `--depth`.

Elo depends on who else is playing, so compare ratings only within one table.

To see how often players give away a win or a draw, `grade` asks each for its move in positions whose every move has been solved:

```sh
cargo run --release -p c4-referee -- grade random greedy easy medium hard
```

This prints, for each player, the share of moves without such a mistake, over all positions and by the number of pieces on the board, and the share of moves that no other move beats:

```text
player    no mistake  4 to 15  16 to 27  28 to 39  exact
hard:4         98.1%    94.4%     99.8%    100.0%  95.8%
medium:3       96.4%    89.8%     99.3%    100.0%  91.9%
easy:2         94.8%    88.2%     97.2%     99.1%  89.4%
greedy:1       92.7%    84.3%     95.6%     98.4%  85.0%
random:0       61.7%    58.3%     61.6%     65.3%  34.2%
```

The 1,296 positions come from random games, so in many of them the best move is easy to find, and the early ones tell the players apart best. They are in `crates/c4-solver/graded_positions.jsonl`, and `cargo run --release -p c4-solver -- graded-positions <file>` makes new ones.

## The neural net

`trainer/` has the neural net, in Python with PyTorch. This grades a net with random weights on the same positions as above, by the move it likes best in each. It needs Rust and [uv](https://docs.astral.sh/uv/) 0.11 or later, which installs PyTorch and the other packages the first time (several GB on Linux, where they include GPU support), and builds our Rust code as a Python module:

```sh
uv run --directory trainer python -m c4_trainer.grade
```

It prints a table like this one, about as good as `random`:

```text
           no mistake  4 to 15  16 to 27  28 to 39  exact
net alone       61.6%    60.2%     62.7%     61.8%  34.7%
```

A tree search finds better moves than the net alone, by looking at the positions that can follow, one at a time, where the net and the results so far say that it is worthwhile. There are two kinds: `puct`, the search of AlphaZero, and `gumbel`, a newer one that is made to learn from few positions. `--simulations` says how many positions they may look at for each move, and adds a row for each:

```sh
uv run --directory trainer python -m c4_trainer.grade --simulations 100
```

```text
           no mistake  4 to 15  16 to 27  28 to 39  exact
net alone       61.6%    60.2%     62.7%     61.8%  34.7%
puct            90.3%    75.7%     96.1%     99.1%  80.2%
gumbel          85.7%    69.2%     91.4%     96.5%  70.8%
```

With a net that knows nothing, the searches find only what follows from the ends of games that they reach, so they do best late in the game.

The settings are in `trainer/c4_trainer/config.py`. For another net, write a file that names only what differs, like `trainer/configs/small.toml`, and add it to a command, here with `--config configs/small.toml`: paths start from `trainer/`.

This writes a net to `trainer/net.onnx`, a file that programs without Python can run:

```sh
uv run --directory trainer python -m c4_trainer.export net.onnx
```

### Training

A net learns by playing against itself. In each round it plays 1,000 games, guided by a tree search and starting with a few random moves, and then learns to suggest the moves that the search found, and to expect the results that the games had. This trains a net in the folder `trainer/runs/first`:

```sh
uv run --directory trainer python -m c4_trainer.learn runs/first --rounds 100
```

After each round it prints how the net does on the graded positions. It can be stopped at any time, and the same command goes on after the last finished round. `--rounds` counts all rounds since the start, so a higher number continues a finished run.

The net after each round is saved in `runs/first/nets/`. `--net` instead of `--config` makes the commands above use a saved net:

```sh
uv run --directory trainer python -m c4_trainer.grade --net runs/first/nets/0100.pt --simulations 800
```

### On a graphics card

With the default settings, training needs a graphics card. Add `--device cuda` on a computer with an NVIDIA card and Linux, or `--device mps` on a Mac. [Modal](https://modal.com) rents cards by the second. Create an account there, and connect this computer to it once:

```sh
uv run --directory trainer --group modal modal setup
```

Then this grades an untrained net there, to see that everything works. The first time, Modal takes several minutes to install everything:

```sh
uv run --directory trainer --group modal modal run modal_app.py::grade_untrained
```

And this trains one. With `--detach` it goes on when this computer is switched off. It stops after 6 hours at the latest, and the same command goes on with it:

```sh
uv run --directory trainer --group modal modal run --detach modal_app.py::train --name first --rounds 200
```

That took 20 minutes there, and made a net that gives nothing away in 95.8% of the graded positions by itself, and in 98.8% with 100 simulations. It hardly got better after round 100. The files in `trainer/configs/` have other settings to compare with, such as `--name lower-rate --config configs/lower-rate.toml`. Runs with different names can go on at the same time.

Such runs compared how much search self-play needs. The table shows how often the nets give nothing away, on average over rounds 141 to 200:

| Settings | Search in self-play | Games per round | Net alone | With 100 simulations | Minutes |
| --- | --- | --- | --- | --- | --- |
| the defaults | PUCT, 100 simulations | 1,000 | 95.4% | 98.7% | 20, on a faster card |
| `lower-rate` | PUCT, 100 | 1,000 | 95.5% | 98.6% | 45 |
| `more-search` | PUCT, 400 | 1,000 | 95.7% | 99.1% | 154 |
| `gumbel` | Gumbel, 100 | 1,000 | 96.1% | 98.9% | 63 |
| `little-search-puct` | PUCT, 16 | 1,000 | 93.2% | 97.8% | 14 |
| `little-search-gumbel` | Gumbel, 16 | 1,000 | 96.0% | 98.6% | 22 |
| `more-games` | Gumbel, 16 | 4,000 | 97.4% | 99.3% | 70 |

In `lower-rate` and `more-search`, the learning rate also falls after round 100. With Gumbel search, 16 simulations teach a net about as much as 100. Four times as many games, which also means four times as much training in each round, then helped more than four times as much search. Each of these is a single run, so small differences may be chance.

The net can also have another design. `transformer` is like `more-games`, but its net is a transformer, in which every cell can look at the whole board at once. `larger-net` has an ordinary net that is slower than that transformer, for comparison. Averages over rounds 71 to 100, where all three played the same number of games:

| Settings | Net alone | With 100 simulations | Best possible move, net alone | Minutes for 100 rounds |
| --- | --- | --- | --- | --- |
| `more-games` | 97.3% | 99.2% | 88.8% | 37 |
| `larger-net` | 97.8% | 99.2% | 89.3% | 86 |
| `transformer` | 97.6% | 99.0% | 91.6% | 97 |

A tournament between the last nets of four runs, with 20 and 100 ms per move, chose the one to keep. The scores count a draw as half a win:

| Net | Against the other nets | Against `hard` |
| --- | --- | --- |
| `more-games` | 54% | 72% |
| `larger-net` | 53% | 71% |
| `transformer` | 47% | 71% |
| `more-search` | 46% | 73% |

`more-games` and `larger-net` are equally strong as far as 480 games each against the other nets can show, and `more-games` is the smaller and faster one. Its net after 200 rounds is in the repository, in `nets/more-games.onnx`.

This copies the run to `trainer/runs/first`, also while it is still going:

```sh
mkdir -p trainer/runs
uv run --directory trainer --group modal modal volume get --force c4-runs first runs
```

### Playing against a trained net

`c4-engine` can search with a trained net, in the style of AlphaZero. It runs the net without Python, with Microsoft's ONNX Runtime, whose library comes with the Python packages. First turn a net from a training run into a file that it can read:

```sh
uv run --directory trainer python -m c4_trainer.export --net runs/first/nets/0200.pt net.onnx
```

The page then plays with this net instead of the one in the repository:

```sh
cargo run --release -p c4-server -- --net trainer/net.onnx
```

In a tournament, the players get the same time for each move. A high number of simulations lets the net use all of it. Don't set only `--depth` then, because the net ignores it:

```sh
cargo build --release -p c4-engine
cargo run --release -p c4-referee -- tournament hard "alphazero=cmd:target/release/c4-engine --simulations 1000000 --net trainer/net.onnx --onnx-runtime '$(uv run --directory trainer python -m c4_trainer.onnx_runtime)'"
```

The net that 200 rounds of training made, as described above, is stronger than `hard`. With 20 ms per move it won 120 of 180 games, drew 13 and lost 47, with 100 ms it won 41 of 72, drew 10 and lost 21, and with a second it won 24 of 48, drew 11 and lost 13.
