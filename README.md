# Connect 4

Connect 4 engine in Rust, on the way to an AlphaZero-style player that learns the game by playing against itself. So far it has the rules, players that search ahead and two simple ones, an exact solver with a player that never errs, a page to play on, and a referee that runs tournaments. It follows [British Squares](https://github.com/aconley/british-squares), and starts from parts of it.

## Play in the browser

With Rust and a current [Node.js](https://nodejs.org) (24 or later, with npm 11.10 or later) installed:

```sh
npm --prefix ui ci
npm --prefix ui run build
cargo run --release -p c4-server
```

Then open <http://localhost:8080> and click a column to drop a piece there. Either side can be you or an engine. To play against another program that speaks the engine protocol, offer it to the page with `cargo run --release -p c4-server -- --engine "NAME=cmd:<command line>"`; `--help` lists the other options.

Tick "Show what each move is worth" to see, in each column, how the game ends after that move if nobody then makes a mistake. After the first few moves this takes some seconds.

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

A player can also be another program: `--opponent "cmd:<command line>"` runs one that speaks the [engine protocol](crates/c4-protocol/src/lib.rs), as `c4-engine` does.

## Solving positions

`c4-solver` finds the exact result of a position, given as its moves, one column digit each:

```sh
cargo run --release -p c4-solver -- query 4453
```

It prints what each legal move is worth, best first.

The first moves of a game take the longest to solve, minutes for the empty board. So the results for all positions with up to 6 pieces are part of the programs, in `crates/c4-solver/openings.json`. This made them, and with more `--pieces` it extends them:

```sh
cargo run --release -p c4-solver -- openings crates/c4-solver/openings.json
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
