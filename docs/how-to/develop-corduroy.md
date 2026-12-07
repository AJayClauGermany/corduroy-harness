# Develop corduroy

How to build, test and check a change to corduroy itself. The rules the code follows (lint
policy, architecture rules, style) are in [`CLAUDE.md`](../../CLAUDE.md); read it before a
larger change.

## Set up

You need [rustup](https://rustup.rs). The pinned toolchain, its components and targets
install themselves from `rust-toolchain.toml` on the first `cargo` command. Then:

```bash
cargo install cargo-nextest --locked
```

For the JavaScript and Python add-ons and their tests, Node.js 20+ and Python 3.11+.

## Build

| Command | Builds |
| --- | --- |
| `cargo add-ons` | the Rust add-ons in `add-ons/` to WebAssembly. **Run it after changing `add-ons/` or `wit/`**: the tests load the result |
| `scripts/guests.sh` | the JavaScript and Python add-ons. Run it after changing `sdk/`, `examples/` or `wit/` |
| `cargo build` | the root workspace, the `corduroy` command included |
| `cargo corduroy <args>` | build and run the command from this tree |
| `cargo demo` | a scripted agent through two add-ons, printing the event stream |

## Test

| Command | Runs |
| --- | --- |
| `cargo t` | every test of the root workspace (nextest). Fails with instructions if the add-ons are missing or stale |
| `cargo test --doc` | doctests, which nextest skips |
| `cargo test --manifest-path add-ons/Cargo.toml` | the add-ons' own logic, natively |
| `cargo eval` | the agent doing real small tasks against a local model (`scripts/local-model.sh start` first); minutes, not run in CI |

Tests never need a network or a model: they drive the loop with `ScriptedProvider`. A test
that does not end is killed after 15 seconds.

Nor do they touch your keyring. The command's tests run it in the test's own process with a
keyring in memory (`corduroy_std::keyring::Memory`, handed to `Standard::with_keyring`).
One test, in `corduroy-keyring`, uses the system's own, and only where
`CORDUROY_REQUIRE_KEYRING` is set, as it is in CI on Linux, macOS and Windows: it keeps a
throwaway item (`corduroy-test-<pid>`), reads it back and removes it, and fails if there is
no keyring. To run it against yours:

```bash
CORDUROY_REQUIRE_KEYRING=1 cargo nextest run -p corduroy-keyring
```

On Linux, CI has no desktop session, so it gives the test a D-Bus session and a keyring made
for it (`dbus-run-session`, `gnome-keyring-daemon --unlock`). That recipe is for a machine
nobody uses: on your own, the line above uses the keyring you are logged in to.

## Check

```bash
cargo fmt --all
```

```bash
cargo lint
```

```bash
scripts/check.sh
```

`cargo lint` is clippy with every warning an error, under a strict lint set. Fix what it
finds rather than silencing it. `scripts/check.sh` runs exactly what CI runs: formatting,
clippy (including the core and loop built for a microcontroller without `std`), the add-ons,
every test, doctests and the API docs. A change is done when it passes.

## Builds

Every commit on `main` that passes CI is built and published as a release named after it,
`build-<short sha>`, by [`release.yml`](../../.github/workflows/release.yml): the add-ons
once (WebAssembly is the same everywhere), the command on each platform, each packaged by
`scripts/package.sh` with the add-ons in `add-ons/` beside it, then unpacked away from the
checkout and tried with `corduroy init` and `corduroy check` before anything is published.
After publishing, it deletes all but the newest ten `build-*` releases (`KEEP` in the
workflow); other releases are never touched.
`CORDUROY_COMMIT`, set at build time, is what `corduroy --version` prints. A pull request that
changes the workflow, the scripts or the add-on path runs everything but the publishing.
[Install a ready-made build](install-a-build.md) is the side of the person who uses one.

To make the same archive locally:

```bash
cargo add-ons && cargo build --release -p corduroy-cli
```

```bash
scripts/package.sh target/release/corduroy add-ons/target/wasm32-unknown-unknown/release corduroy-local
```

## Where things go

- A new **tool, prompt, gate or reaction** is an add-on in `add-ons/` (or a guest-language
  example), never code in the core or the loop.
- A new **kind of ability** that needs native code is an extension, in its own crate or in
  `corduroy-std`.
- A new **capability** is a new interface in `wit/corduroy.wit`, an implementation in
  `crates/corduroy-wasm/src/add_on/host.rs` and an entry in `CAPABILITIES` (in
  `crates/corduroy-core/src/add_on.rs`); and an addition
  to [the capabilities reference](../reference/capabilities.md).
- The four stable contracts (the WIT world, the core's traits, the log, the agent file) change
  only by adding. See [What is stable](../design.md#what-is-stable).

## Documentation

These pages follow [Diátaxis](https://diataxis.fr). When you change behaviour, update the
page of the right kind: a key or a topic in **reference**, a recipe in **how-to**, the
reasoning in **explanation** (`docs/design.md` for design decisions). Keep the tutorials
working end to end; they are the first thing a new user runs.
