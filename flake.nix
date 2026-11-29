{
  # The `corduroy` command and the add-ons it ships with, built from this tree.
  #
  #   nix run github:AJayClauGermany/corduroy-harness -- --version
  #   nix profile install github:AJayClauGermany/corduroy-harness
  #   nix develop            # the toolchain `scripts/check.sh` needs
  #
  # The package is laid out the way a downloaded build is (scripts/package.sh): the command
  # in `libexec/corduroy/` with the add-ons in `plugins/` beside it, and `bin/corduroy` a
  # link to it. The command finds its add-ons beside the file the link points to.
  description = "corduroy: a plugin-first agent harness";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    # The toolchain `rust-toolchain.toml` names, with the WebAssembly target the add-ons
    # are built for; nixpkgs' own Rust builds for the host alone.
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
        "x86_64-darwin"
      ];
      forAll =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );
      # `corduroy --version` names the commit, as a release build does.
      commit = self.shortRev or self.dirtyShortRev or "unknown";
    in
    {
      packages = forAll (
        pkgs:
        let
          toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = toolchain;
            rustc = toolchain;
          };
          lib = pkgs.lib;
          version = (lib.importTOML ./Cargo.toml).workspace.package.version;
          # Only what the builds read, so a change to the docs rebuilds nothing.
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./.cargo
              ./src
              ./crates
              ./tests
              ./examples
              ./wit
              ./plugins
              ./README.md
              ./LICENSE
            ];
          };

          # The add-ons: WebAssembly, the same on every system. `testbed` is for the host's
          # tests only and is left out, as scripts/package.sh leaves it out.
          addons = rustPlatform.buildRustPackage {
            pname = "corduroy-addons";
            inherit version src;
            cargoRoot = "plugins";
            buildAndTestSubdir = "plugins";
            cargoLock.lockFile = ./plugins/Cargo.lock;
            dontCargoBuild = true;
            buildPhase = ''
              runHook preBuild
              cargo build --offline --locked --release \
                --manifest-path plugins/Cargo.toml --target wasm32-unknown-unknown
              runHook postBuild
            '';
            # The plugins' unit tests run natively in CI (`cargo test --manifest-path ...`).
            doCheck = false;
            installPhase = ''
              runHook preInstall
              mkdir -p $out
              for addon in plugins/target/wasm32-unknown-unknown/release/*.wasm; do
                [ "$(basename "$addon")" = testbed.wasm ] || cp "$addon" $out/
              done
              runHook postInstall
            '';
          };

          corduroy = rustPlatform.buildRustPackage {
            pname = "corduroy";
            inherit version src;
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [
              "-p"
              "corduroy-cli"
            ];
            # nixpkgs' Rust builds ask every `-sys` crate for the system's library
            # (`cargoUseSystemLibs`): AWS-LC beneath the TLS stack, zstd beneath wasmtime's
            # compiled-code cache.
            nativeBuildInputs = [ pkgs.pkg-config ];
            buildInputs = [
              pkgs.aws-lc
              pkgs.zstd
            ];
            env.CORDUROY_COMMIT = commit;
            # The host's tests need the add-ons built into the source tree, nextest and a
            # Python fixture server; `scripts/check.sh` runs them. `checks` below tries the
            # installed command instead.
            doCheck = false;
            postInstall = ''
              mkdir -p $out/libexec/corduroy
              mv $out/bin/corduroy $out/libexec/corduroy/corduroy
              ln -s ${addons} $out/libexec/corduroy/plugins
              ln -s ../libexec/corduroy/corduroy $out/bin/corduroy
            '';
            passthru = { inherit addons; };
            meta = {
              description = "A plugin-first agent harness: capability-gated WebAssembly plugins around a small core";
              homepage = "https://github.com/AJayClauGermany/corduroy-harness";
              license = lib.licenses.boost;
              mainProgram = "corduroy";
            };
          };
        in
        {
          inherit corduroy addons;
          default = corduroy;
        }
      );

      # What release.yml asks of a downloaded build: away from any checkout, the command
      # finds its add-ons and starts every one of them. `check` needs no model or key.
      checks = forAll (pkgs: {
        corduroy =
          pkgs.runCommand "corduroy-check"
            { nativeBuildInputs = [ self.packages.${pkgs.system}.corduroy ]; }
            ''
              export HOME=$TMPDIR/home
              mkdir -p $HOME work && cd work
              corduroy --version | grep -F "(${commit})"
              corduroy init
              corduroy check
              touch $out
            '';
      });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
            (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml)
            pkgs.cargo-nextest
            pkgs.cmake
            pkgs.clang
            pkgs.python3
            pkgs.nodejs_22
          ];
        };
      });
    };
}
