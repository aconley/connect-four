# Connect 4: working conventions

Read [docs/plan.md](docs/plan.md) for scope. Each PR implements one numbered
commit from its Commit plan.

## Workflow

- Version control is jj (colocated). One PR per planned commit; amend that
  commit for review fixes. The maintainer merges; merge only when the
  maintainer asks. To land a whole stack, make it linear on `main`, point every
  PR at `main`, then fast-forward `main` to the top commit: GitHub marks each PR
  merged and no merge commits are created.
- Implementation defaults to Sonnet, with Opus for complex commits.
- Target 200-400 lines of non-test code per commit, but logical cohesion beats
  hitting the range.
- Toolchain is pinned to stable via `rust-toolchain.toml`. CI runs fmt, clippy
  with `-D warnings`, tests, and `cargo doc --no-deps` with
  `RUSTDOCFLAGS="-D warnings"`.

## Before opening or updating a PR (mandatory)

1. Reread the whole diff as someone new to the codebase.
2. Run a fresh-context review, always on Opus (a subagent with model `opus`,
   or `/code-review` on Opus), whichever model wrote the commit, with this
   checklist:
   - Public API: is every `pub` item needed now? Prefer private, `pub(crate)`,
     or `impl Trait` returns over exposing named helper types.
   - Naming: would a newcomer understand each name without context? Iterator
     types end in `Iter`.
   - Efficiency: no redundant passes or work in hot or near-hot code; core code
     is performance-sensitive.
   - Cleverness: prefer explicit constructors and methods over non-obvious trait
     impls (e.g. `Bitboard::from_squares`, not `FromIterator`).
   - Documentation: every `pub` item has a doc comment; conventions such as
     indexing are stated where they are defined.
   - Tests: meaningful, cover edge cases, not just restating the
     implementation.
3. Fix what the review finds.
4. The PR description lists: the public API added or changed, line counts (code
   vs tests), what the review caught and changed, and anything still uncertain.

Small follow-up changes requested in the maintainer's review need only a reread
plus CI; the full Opus review is for each PR's first version and any substantive
rework.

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

- Squares are row-major: `index = 5 * row + col`, so a1 = 0, e1 = 4, a2 = 5,
  e5 = 24. Rows 1-5, columns a-e; parsing is lowercase.
- `unsafe` is forbidden. `Cargo.lock` is committed.
- Mark small, hot, non-generic methods in library crates `#[inline]`
  (cross-crate inlining). No `#[inline(always)]` without a benchmark.
- `Display` and `Debug` output writes straight to the `Formatter`, without
  building intermediate strings.
- Keep topology-specific logic (plane vs torus) behind the rules/topology types,
  not scattered.

## Security

- `c4-server` is for local play only: it listens on the loopback address and
  has no option to change that.
- Text from the browser never becomes part of a command or markup, and becomes
  a file name only to find a static file inside the `--ui` directory. Parse
  messages into types that hold only valid values where possible, and look names
  up in a list. Only the command line can name a program to run.
- Dependencies are locked. New versions must be at least a week old when they
  are chosen (`.cargo/config.toml`, `ui/.npmrc` and `trainer/pyproject.toml`),
  and npm and Python packages may not run code when they are installed. Packages
  still run code when we build or use them, so add only common ones with a clear
  purpose, and turn off features that we don't need. GitHub's Dependabot alerts,
  enabled in the repository settings, report known vulnerabilities on `main`.

## Learned from review

(Add a line here whenever the maintainer's review establishes a new convention.)

- Bit operators on `Bitboard` are fine (the type name says bits).
- Board layout (`index = 5 * row + col`) lives only in `Square`; other code goes
  through it.
- Name types by what they are for (`PlaneSymmetry`, `TorusSymmetry`), not by
  mechanism or by number.
- Avoid generic names for types and files: say what the thing is (`RulesPreset`,
  not `Variant`; `self_play_examples.py`, not `examples.py`).
- Python settings are pydantic models, read from files that name only what differs
  from the defaults.
- Return a struct with named fields rather than a pair.
- `while` loops in const contexts get a one-line comment that `for` is not
  allowed there.
- Prefer a property-test framework (`proptest`) over hand-rolled sample sets.
- Leave a PR alone while the maintainer is reviewing it: no replies and no
  pushes until they say the review is done. Then address every comment in one
  pass, and reply on each GitHub comment with what changed.
- GitHub comments are posted with the maintainer's token, so start each one
  with "🤖 **Claude:**" to show it is an agent's reply.
- Test names say what is tested (`greedy_passes_when_no_placement_is_legal`),
  not `it_...`; split a test that checks several unrelated things.
- Fallible interfaces return errors rather than panicking (e.g. `Player`
  returns `Result<Option<Move>, PlayerError>`).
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
