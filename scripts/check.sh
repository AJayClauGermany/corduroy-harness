#!/usr/bin/env bash
# Run every check CI runs, in the order that fails fastest.
# Usage: scripts/check.sh
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

step() { printf '\n==> %s\n' "$*"; }

# The add-ons are a separate workspace that targets WebAssembly.
add_ons=(--manifest-path add-ons/Cargo.toml)
wasm=(--target wasm32-unknown-unknown)

step "rustfmt"
cargo fmt --all -- --check
cargo fmt "${add_ons[@]}" --all -- --check

# The diagrams in docs/diagrams/ are generated from the code: fail if one is out of date.
step "diagrams"
python3 docs/diagrams/generate.py --check

# The code that enforces the rules whatever the plugins become is kept to a budget.
step "trusted base"
scripts/trusted-base.sh --budget

step "clippy (warnings are errors)"
cargo clippy --all-targets --all-features -- -D warnings
# The core, what is shared over it and the loop without the standard library, on a
# microcontroller, and the loop
# with the standard library but without tokio, WebAssembly, the shell or a log file.
cargo clippy -p corduroy-core --no-default-features --features critical-section \
  --target thumbv7em-none-eabihf -- -D warnings
cargo clippy -p corduroy-backends -p corduroy-add-on --no-default-features \
  --features corduroy-backends/critical-section,corduroy-add-on/critical-section \
  --target thumbv7em-none-eabihf -- -D warnings
cargo clippy -p corduroy-harness --no-default-features --features critical-section \
  --target thumbv7em-none-eabihf -- -D warnings
cargo clippy -p corduroy-harness --all-targets --no-default-features --features std -- -D warnings
# The core and the loop in a web page (a prototype: X40), as the browser runs them. The page
# itself is built and tested by scripts/web.sh and the Web workflow.
cargo clippy -p corduroy-web --target wasm32-unknown-unknown -- -D warnings
# The command on its own features: across the workspace, one member's features hide another's
# missing ones.
cargo check -p corduroy-cli
cargo clippy "${add_ons[@]}" "${wasm[@]}" -- -D warnings

# The tests of the root workspace load these, so they are built first.
step "add-ons (wasm32)"
cargo add-ons

# JavaScript and Python add-ons, if Node.js and Python are here; their tests skip otherwise.
if command -v node >/dev/null && command -v python3 >/dev/null; then
  step "guest-language add-ons"
  scripts/guests.sh
  export CORDUROY_REQUIRE_GUESTS=1
else
  step "guest-language add-ons: skipped (needs node and python3; their tests will skip)"
fi

# The extension written in C, if a C compiler is here; its tests are left out otherwise.
if command -v cc >/dev/null; then
  export CORDUROY_REQUIRE_C=1
fi

step "tests (nextest)"
cargo nextest run --all-features

step "add-on unit tests"
cargo test "${add_ons[@]}"

# nextest does not run doctests.
step "doctests"
cargo test --doc --all-features

step "docs (warnings are errors)"
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features

printf '\nAll checks passed.\n'
