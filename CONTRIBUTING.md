# Contributing to koon

Thanks for helping. koon is small on purpose: every change should keep it fast, quiet
and honest about what it knows.

## Before you start

- Open an issue first for anything larger than a fix, so we agree on the approach.
- Bugs and ideas go to [GitHub Issues](https://github.com/getkoon/koon/issues), with the
  templates provided.

## Working on the code

```sh
make fast     # format, lint, tests: after each change
make verify   # the whole suite within its time budget: before a pull request
make bench    # the performance budgets (release build)
```

The code lives in a Cargo workspace: `crates/koon-engine` (the model of the work),
`crates/koon-adapters` (agents, trackers, GitHub), `crates/koon` (the SDK),
`crates/koon-cli` (the command) and `crates/koon-tui` (the interface, `koon ui`).
Dependencies only point down; `docs/architecture.md`
says what goes where.

- Rust 2024 edition, `cargo clippy --workspace -- -D warnings` clean, no `unwrap`,
  `expect`, `panic!` or `unsafe`.
- A change to a command updates `docs/commands.md`: `UPDATE_DOCS=1 cargo test -p koon-cli`.
- A change to the stored data or an interchange format updates `spec/` first.
- Every change is held to the six UX rules in `docs/ux-principles.md`.
- A bug fix starts with a test that reproduces it.
- Code, identifiers and comments in English; plain words over jargon.
- koon never estimates or invents: when a source does not say, koon says *unknown*.
- Nothing leaves the machine without the person asking.

## Pull requests

One topic per pull request, a conventional commit title (`feat:`, `fix:`, `docs:`…),
and a short description of what changed and how it was checked.

Larger changes to the Work Graph, the stored data, the public API or a UX rule start as
an RFC issue (see GOVERNANCE.md).

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in koon by you, as defined in the Apache-2.0 license, shall be dual licensed
under MIT or Apache-2.0, without any additional terms or conditions.
