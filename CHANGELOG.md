# Changelog

All notable changes to koon are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/). Before 1.0, a minor version may break the
library API; the command line and the stored data are migrated, never broken silently.

## [Unreleased]

### Added
- One open-source koon: live agents (`koon agents`), token usage (`koon usage`),
  `koon replay`, Work Graph suggestions (`koon graph`), Context Passport
  (`koon passport`), `koon fork`, `koon cloud` and `koon stats` join the open crate.
- `koon tracker connect|disconnect|filter|sync|status`: Linear and Jira from the command
  line, read-only, token read hidden and kept in the keychain.
- `koon search`: every conversation and every decision, found by words.
- The Work Graph, Context Passport and agent events as an open specification (`spec/`),
  with a JSON Schema checked against the code.
- A generated command reference (`docs/commands.md`), checked by a test.
- Continuous integration on macOS and Linux, release binaries with checksums,
  performance budgets (`make bench`).

### Changed
- A Cargo workspace: `koon-engine`, `koon-adapters`, `koon` (SDK), `koon-cli` and
  `koon-tui`.
- Dual licensed under MIT or Apache-2.0.
- `koon` in a terminal opens the interface (`koon-tui`): Home, Inbox, Tasks, Agents,
  Memory, Activity and a command bar; `koon status` prints the same picture as text.
