# Install a ready-made build

Every commit on `main` that passes CI is built for Linux (x86-64 and ARM), macOS (Apple
silicon) and Windows (x86-64) and published as a
[release](https://github.com/AJayClauGermany/corduroy-harness/releases) named after the
commit, `build-<short sha>`. The newest is marked latest, and the ten newest are kept.
Nothing needs Rust.

A build may lack macOS: GitHub sometimes has no macOS machine to make it on, and until 1.0
the other platforms do not wait for one. The release's notes say so. On a Mac, name an
earlier build as below, or [build from source](../tutorials/first-agent.md).

Until releases have version numbers, the commit is the version: `corduroy --version` prints
it.

## Linux or macOS

```bash
curl -fsSL https://raw.githubusercontent.com/AJayClauGermany/corduroy-harness/main/scripts/install.sh | sh
```

It downloads the latest build for your machine, checks it against the release's
`SHA256SUMS`, keeps it in `~/.local/share/corduroy` and links `~/.local/bin/corduroy` to it.
Run it again to update. To install one particular build, name its release:

```bash
curl -fsSL https://raw.githubusercontent.com/AJayClauGermany/corduroy-harness/main/scripts/install.sh | CORDUROY_BUILD=build-1a2b3c4 sh
```

`CORDUROY_HOME` and `CORDUROY_BIN` change where it is kept and linked.

## Windows, or by hand

Download `corduroy-<platform>.zip` (Windows) or `.tar.gz` from a release, unpack it anywhere
and run `corduroy` from the unpacked folder, or put that folder on your `PATH`. On macOS, a
file downloaded in a browser is quarantined; clear it with
`xattr -dr com.apple.quarantine <folder>` before the first run.

## Nix or NixOS

The repository is a flake. Nix builds the command and its add-ons from source, and you
don't need the install script or a release:

```bash
nix run github:AJayClauGermany/corduroy-harness -- --version
```

```bash
nix profile install github:AJayClauGermany/corduroy-harness
```

In a NixOS or home-manager configuration, add the flake as an input and put
`inputs.corduroy.packages.${pkgs.system}.default` in `environment.systemPackages` or
`home.packages`. The package is laid out like a build:
`libexec/corduroy/` holds the command and its `add-ons/`, and `bin/corduroy` is a link to
the command. `nix flake check` runs `init` and `check` on the built command, and
`nix develop` gives the toolchain [`scripts/check.sh`](develop-corduroy.md) needs.

## What is in a build

```text
corduroy-<platform>/
  corduroy            the command, with every extension compiled in
  add-ons/*.wasm      the add-ons it ships with (pi_tools.wasm, approval.wasm, ...)
  COMMIT              the commit it was built from
  LICENSE, README.md
```

The command looks for an add-on's `path` in `CORDUROY_ADD_ON_PATH`, then the `add-ons`
directory beside itself (a link to the command is followed first), then the agent file's
directory, so the default agent finds its add-ons wherever the folder is unpacked. Keep the
two together. Add-ons of your own go beside your agent file, under a file name no shipped
add-on has, or on `CORDUROY_ADD_ON_PATH`; see the
[add-on path](../reference/agent-file.md#add-ons).

## The add-ons alone

`corduroy-add-ons.tar.gz` in each release holds only `add-ons/*.wasm`. WebAssembly is the same
on every platform, so one archive serves a command you built from source or embedded in your
own program: unpack it and point `CORDUROY_ADD_ON_PATH` at its `add-ons` directory.

## Next

Choose a model and write an agent file: [Your first agent](../tutorials/first-agent.md) from
step 2.
