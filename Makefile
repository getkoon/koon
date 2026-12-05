.PHONY: fast test verify bench run
# After every change: format, lint, unit tests.
fast:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace --lib --bins
# The whole suite must run in 60 s or less, always (compilation excluded).
test:
	./scripts/test-budget.sh
# Before calling a task done: format, lint, and the whole suite within its budget.
verify: fast test

# The performance budgets, on generated data (release build).
bench:
	cargo build --release -p koon-cli -p koon-benchmarks
	./target/release/koon-benchmarks

run:
	cargo run --quiet
