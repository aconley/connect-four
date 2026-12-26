# Connect 4

Connect 4 engine in Rust, on the way to an AlphaZero-style player that learns the game by playing against itself. So far it has the rules, two simple players, and a referee that runs tournaments. It follows [British Squares](https://github.com/aconley/british-squares), and starts from parts of it.

## Play in the terminal

With Rust installed:

```sh
cargo run --release -p c4-referee -- play --opponent greedy
```

Type the number of a column, 1 to 7, to drop a piece there; `help` lists the other commands. You are X and move first, unless you add `--side second`.

## Players

- `greedy` wins if it can. Otherwise it avoids the moves that let you win at once, and among the rest plays as near the center as it can.
- `random` plays any legal move.

A player can also be another program: `--opponent "cmd:<command line>"` runs one that speaks the [engine protocol](crates/c4-protocol/src/lib.rs), as `c4-engine` does.

## Comparing players

A tournament plays every player against every other and rates them:

```sh
cargo run --release -p c4-referee -- tournament random greedy
```

With 100 games between every two players, this prints:

```text
player     Elo  wins  draws  losses
greedy:1  +319    98      0       2
random:0  -319     2      0      98
```

The games come in pairs. Both games of a pair begin with the same few random moves, and the players swap sides, so that a lucky opening helps both equally. `--opening-moves` sets how many.

Elo depends on who else is playing, so compare ratings only within one table.
