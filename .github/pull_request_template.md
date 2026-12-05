**What changed and why**

**How it was checked** — `make verify`, and anything run by hand.

- [ ] `docs/commands.md` regenerated if a command changed (`UPDATE_DOCS=1 cargo test -p koon-cli`)
- [ ] `spec/` updated first if the stored data or an interchange format changed
- [ ] `CHANGELOG.md` updated
- [ ] Holds to the six UX rules (`docs/ux-principles.md`)
