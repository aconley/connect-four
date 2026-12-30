# Connect 4: working conventions

Read [the plan](https://claude.ai/artifact/5uHnPW33tymoPo1Mb9pPWU) (a Claude Doc)
for scope. Each PR implements one numbered pull request from it. The project
follows `aconley/british-squares`, which is finished, and copies from its `main`.

## Workflow

- Version control is jj (colocated). Code copied from British Squares is a commit
  of its own, so that the new code can be read separately. Amend the commits of an
  open PR for review fixes.
- PRs that build on each other can be open together. The work stops for the
  maintainer's review where the plan says so.
- The maintainer merges; merge only when the maintainer asks. To land a whole
  stack, make it linear on `main`, point every PR at `main`, then fast-forward
  `main` to the top commit: GitHub marks each PR merged and no merge commits are
  created.
- Logical cohesion decides the size of a PR. Each ends with something to run or
  look at.
- Toolchain is pinned to stable via `rust-toolchain.toml`. CI runs fmt, clippy
  with `-D warnings`, tests, and `cargo doc --no-deps` with
  `RUSTDOCFLAGS="-D warnings"`. For `trainer/`, it runs ruff, mypy and pytest.
- `crates/c4-python` is the Rust code as the Python module `c4_rust`. `uv run` builds it
  again when the Rust code has changed. Change `c4_rust.pyi` together with it. Cargo
  commands with `--workspace` need a Python 3.9 or later on the path because of it.

## How each PR is made (mandatory)

1. Opus plans it: the types, the public API, the tests, and what to copy from
   British Squares.
2. A Sonnet subagent implements the plan. Opus implements the hard parts itself:
   the solver, the Gumbel search, the PyO3 module, the training losses, and
   anything else that seems particularly complex or hard to get right.
3. Opus rereads the whole diff, as someone new to the codebase, and runs the
   checks.
4. Before the PR is opened, a fresh-context Opus subagent reviews it with this
   checklist:
   - Public API: is every `pub` item needed now? Prefer private, `pub(crate)`,
     or `impl Trait` returns over exposing named helper types.
   - Naming: would a newcomer understand each name without context? Iterator
     types end in `Iter`.
   - Efficiency: no redundant passes or work in hot or near-hot code; core code
     is performance-sensitive.
   - Cleverness: prefer explicit constructors and methods over non-obvious trait
     impls (`from_moves`, not `FromIterator`).
   - Documentation: every `pub` item has a doc comment; conventions such as
     indexing are stated where they are defined.
   - Structure, duplication and reinvented wheels: no code that exists twice, and
     common, focused libraries instead of our own versions.
   - Tests: meaningful, cover edge cases, not just restating the
     implementation.
5. Fix what the review finds. The PR description lists: the public API added or
   changed, line counts (code vs tests), what the review caught and changed, and
   anything still uncertain.

Small changes after the maintainer's review need only a reread and the checks.

## Commit messages and PR descriptions

Write for someone reading the project history later, without the plan open.

1. First line (commit subject and PR title): what the change does, in plain
   words, plus anything unusual. Never "Commit N of the plan" or a stack
   position.
2. Then a brief, human-readable paragraph of 2-3 sentences: why we are doing
   it, what it enables, and the main design idea.
3. Only then the detail: public API, review notes, line counts, and plan or
   stack context (at the end, as a low-level detail).

## Privacy

Never put the maintainer's real name or personal email in files, commits or PR
text. Use the GitHub username `aconley` and the noreply address
`2012806+aconley@users.noreply.github.com`.

## Code conventions

- Commands in the documentation must also work in the fish shell: no
  `(cd x && ...)`.
- A move is a column, `1` to `7` from the left, in text and in JSON. In code,
  columns and rows count from zero, and row 0 is the bottom one.
- The bits of a `Bitboard` go up the columns: `bit = 7 * column + row`, with an
  empty bit above each column. Only `Bitboard` knows this layout.
- `unsafe` is forbidden, also in the PyO3 crate, whose generated code doesn't need an
  exception. Ask first, with a measured gain. `Cargo.lock` is committed.
- Libraries define their errors with `thiserror`. Programs use `anyhow`.
- Mark small, hot, non-generic methods in library crates `#[inline]`
  (cross-crate inlining). No `#[inline(always)]` without a benchmark.
- `Display` and `Debug` output writes straight to the `Formatter`, without
  building intermediate strings.

## Security

- `c4-server` is for local play only: it listens on the loopback address and has
  no option to change that.
- Text from the browser never becomes part of a command or markup, and becomes
  a file name only to find a static file inside the `--ui` directory. Parse
  messages into types that hold only valid values where possible, and look names
  up in a list. Only the command line can name a program to run.
- Dependencies are locked. New versions must be at least a week old when they
  are chosen (`.cargo/config.toml`, `ui/.npmrc` and `trainer/pyproject.toml`),
  and npm and Python packages may not run code when they are installed, except our
  own `c4-rust`, which has to be built. Packages still run code when we build or
  use them, so add only common ones with a clear purpose, and turn off features
  that we don't need. GitHub's Dependabot alerts,
  enabled in the repository settings, report known vulnerabilities on `main`.

## Learned from review

(Add a line here whenever the maintainer's review establishes a new convention. The
first ones come from British Squares.)

- Bit operators on `Bitboard` are fine (the type name says bits).
- Name types by what they are for, not by mechanism or by number.
- Avoid generic names for types and files: say what the thing is
  (`self_play_examples.py`, not `examples.py`).
- Python settings are pydantic models, read from files that name only what differs
  from the defaults.
- Return a struct with named fields rather than a pair.
- Where the meaning of `None` or of an empty list isn't obvious, use an enum with named
  variants, such as `Analysis::Off`, instead of an `Option`.
- Don't use a special number, such as minus infinity, for "none of them". Leave those out,
  and return an `Option`.
- The code explains itself without British Squares: no references to it in comments.
- Private functions have a doc comment too, unless the name says it all. It says what the
  function does, not that it "runs the command".
- Data that only programs read is stored in a compact format, not JSON, and the format is
  described where it is read.
- Say at the call what a bare number means, if the function's name doesn't:
  `GumbelRule::new(/*simulations=*/ 5)`.
- Instead of a function or a flag whose meaning isn't clear where it is passed, such as
  `|| false`, use a type with named values, such as `Deadline::Never`.
- A number of things is called `num_games`, not `games`.
- A function that does its work only under a condition says so in its name:
  `compile_if_cuda`, not `compile_net`.
- A place on the board is a `Column`, `Row` or `Cell`, also in tests, not a number or a
  pair of numbers.
- `while` loops in const contexts get a one-line comment that `for` is not
  allowed there.
- Prefer a property-test framework (`proptest`) over hand-rolled sample sets.
- Leave a PR alone while the maintainer is reviewing it: no replies and no
  pushes until they say the review is done. Then address every comment in one
  pass, and reply on each GitHub comment with what changed.
- GitHub comments are posted with the maintainer's token, so start each one
  with "🤖 **Claude:**" to show it is an agent's reply.
- Test names say what is tested (`greedy_blocks_a_win`),
  not `it_...`; split a test that checks several unrelated things.
- Fallible interfaces return errors rather than panicking (e.g. `Player`
  returns `Result<ChosenMove, PlayerError>`).
- A stacked PR merged into a base branch that was already merged lands on a
  dead branch, not `main`. Before the maintainer merges, check each PR's base
  is `main` or an open PR's branch.
- Command-line parsing uses `clap`'s derive API in every binary.
- A function's doc comment says what it does. How it does it, such as bit
  distances and masks, goes in comments inside the function.
- Prefer a common, focused library to our own version of what it does: `thiserror`
  for error types, `strum` for the names of enum variants, `serde` derives instead of
  matching strings. Keep our own only for a reason that is written next to it, such
  as a measured gain.
- There is no limit on the length of a function; many tiny ones can distract. Split one
  when the part can be reused, when it has a contract worth stating, or when a clear
  name makes the caller easier to read. If a part has no good, short, descriptive
  name, leave it where it is.
- Explain an algorithm that isn't obvious in its module documentation, with a
  small example, and say in the code what each step does and why it is right.
- Nothing in the program exists only for the tests, such as a field or an attribute.
  Test the parts through functions that the program needs too.
- Next to property tests, have worked examples that a reader can check by eye, such as
  drawings of the board.
- Test helpers that several modules of a crate share go in a `#[cfg(test)]` module named
  for what it holds. Those that several crates share go in a crate that is only a
  `dev-dependency`, such as `c4-test-positions`.
