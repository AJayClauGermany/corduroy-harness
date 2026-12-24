{
  # The `corduroy` command and the add-ons it ships with, built from this tree.
  #
  #   nix run github:AJayClauGermany/corduroy-harness -- --version
  #   nix profile install github:AJayClauGermany/corduroy-harness
  #   nix develop            # the toolchain `scripts/check.sh` needs
  #
  # The package is laid out the way a downloaded build is (scripts/package.sh): the command
  # in `libexec/corduroy/` with the add-ons in `add-ons/` beside it, and `bin/corduroy` a
  # link to it. The command finds its add-ons beside the file the link points to.
  description = "corduroy: a plugin-first agent harness";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    # The toolchain `rust-toolchain.toml` names, with the WebAssembly target the add-ons
    # are built for; nixpkgs' own Rust builds for this platform alone.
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
              ./add-ons
              ./README.md
              ./LICENSE
            ];
          };

          # The add-ons: WebAssembly, the same on every system. `testbed`, `probe` and `pair` are for
          # the tests only and are left out, as scripts/package.sh leaves them out.
          add-ons = rustPlatform.buildRustPackage {
            pname = "corduroy-add-ons";
            inherit version src;
            cargoRoot = "add-ons";
            buildAndTestSubdir = "add-ons";
            cargoLock.lockFile = ./add-ons/Cargo.lock;
            dontCargoBuild = true;
            buildPhase = ''
              runHook preBuild
              cargo build --offline --locked --release \
                --manifest-path add-ons/Cargo.toml --target wasm32-unknown-unknown
              runHook postBuild
            '';
            # The add-ons' unit tests run natively in CI (`cargo test --manifest-path ...`).
            doCheck = false;
            installPhase = ''
              runHook preInstall
              mkdir -p $out
              for add_on in add-ons/target/wasm32-unknown-unknown/release/*.wasm; do
                case "$(basename "$add_on")" in
                  testbed.wasm | probe.wasm | pair.wasm) ;;
                  *) cp "$add_on" $out/ ;;
                esac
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
            # The root workspace's tests need the add-ons built into the source tree, nextest and a
            # Python fixture server; `scripts/check.sh` runs them. `checks` below tries the
            # installed command instead.
            doCheck = false;
            postInstall = ''
              mkdir -p $out/libexec/corduroy
              mv $out/bin/corduroy $out/libexec/corduroy/corduroy
              ln -s ${add-ons} $out/libexec/corduroy/add-ons
              ln -s ../libexec/corduroy/corduroy $out/bin/corduroy
            '';
            passthru = { inherit add-ons; };
            meta = {
              description = "A plugin-first agent harness: capability-gated add-ons around a small core";
              homepage = "https://github.com/AJayClauGermany/corduroy-harness";
              license = lib.licenses.boost;
              mainProgram = "corduroy";
            };
          };
        in
        {
          inherit corduroy add-ons;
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
