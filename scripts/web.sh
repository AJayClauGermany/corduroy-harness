#!/usr/bin/env bash
# Build corduroy for a web page, into web/dist/: a prototype, promised to nobody (X40 in
# docs/prototypes.md).
#
#   web/dist/pkg/              the core and the loop (crates/corduroy-web), as WebAssembly and
#                              the JavaScript wasm-bindgen writes for it (`--target web`)
#   web/dist/vendor/           what a web page imports beside it: just-bash's browser bundle, and
#                              WebLLM (fetched only by a web page that runs a model on WebGPU)
#   web/dist/add-ons/<name>/   each add-on in add-ons/, the same .wasm the command loads,
#                              wrapped in a component and transpiled by jco to run on the
#                              page's own WebAssembly engine, with `add-on.json` saying what
#                              it imports
#
# web/src/ is the rest of the package (`@corduroy/web`): a web page imports web/src/index.js, and
# web/demo/ is a web page that does. Everything is fetched from the web page's own origin, so once
# it is loaded (and a model is in the browser's cache) the web page works offline.
#
# Needs: the wasm32-unknown-unknown target, `wasm-bindgen` of the version Cargo.lock holds
# (`cargo install wasm-bindgen-cli --version <it> --locked`), Node.js 22+. `wasm-opt`
# (binaryen) shrinks the harness if it is there.
#
# Usage: scripts/web.sh [--debug] [--pack <dir>]
#   --debug        the harness unoptimised, with its debug information
#   --pack <dir>   also write <dir>/corduroy-web.tar.gz: the package as a web page embeds it
#                  (`corduroy-web/` with package.json, src/, dist/ and demo/)
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

profile=release
cargo_profile=(--release)
pack=
while [[ $# -gt 0 ]]; do
  case "$1" in
    --debug) profile=debug; cargo_profile=(); shift ;;
    --pack) pack="${2:?--pack needs a directory}"; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

step() { printf '\n==> %s\n' "$*"; }

out=web/dist
target="${CARGO_TARGET_DIR:-target}"

# The wasm-bindgen command must be the version of the crate, or the JavaScript it writes
# does not fit the module.
wanted=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/"/, "", $3); print $3; exit }' Cargo.lock)
have=$(wasm-bindgen --version 2>/dev/null | awk '{ print $2 }' || true)
if [[ "$have" != "$wanted" ]]; then
  echo "wasm-bindgen $wanted is needed (found: ${have:-none}):" >&2
  echo "  cargo install wasm-bindgen-cli --version $wanted --locked" >&2
  exit 1
fi

rm -rf "$out"
mkdir -p "$out/pkg" "$out/add-ons"

step "the core and the loop (wasm32, $profile)"
cargo build -p corduroy-web --target wasm32-unknown-unknown "${cargo_profile[@]}" --locked
wasm-bindgen --target web --out-dir "$out/pkg" \
  "$target/wasm32-unknown-unknown/$profile/corduroy_web.wasm"
if command -v wasm-opt >/dev/null; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int \
    -o "$out/pkg/corduroy_web_bg.wasm" "$out/pkg/corduroy_web_bg.wasm"
fi

step "the add-ons (wasm32), as they ship"
cargo add-ons --locked

step "the add-ons, transpiled for the web page's WebAssembly engine"
(cd web && npm ci --no-audit --no-fund)
jco=web/node_modules/.bin/jco
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for wasm in add-ons/target/wasm32-unknown-unknown/release/*.wasm; do
  name=$(basename "$wasm" .wasm)
  # The test-only add-on reaches every capability; it is not one a web page would load.
  [[ "$name" == testbed ]] && continue
  "$jco" new "$wasm" -o "$work/$name.wasm" >/dev/null
  "$jco" transpile "$work/$name.wasm" --instantiation async --name "$name" \
    -o "$out/add-ons/$name" --quiet
  requires=$("$jco" wit "$work/$name.wasm" |
    sed -n 's/^ *import corduroy:add-on\/\([a-z-]*\)@.*/\1/p' | { grep -v '^types$' || true; } |
    sort -u | awk 'BEGIN { ORS = "" } { printf "%s\"%s\"", (NR > 1 ? ", " : ""), $0 }')
  sha=$(sha256sum "$wasm" | awk '{ print $1 }')
  printf '{ "name": "%s", "requires": [%s], "sha256": "%s" }\n' \
    "$name" "$requires" "$sha" >"$out/add-ons/$name/add-on.json"
  printf '  %-16s %s\n' "$name" "[$requires]"
done

step "what a web page imports beside it"
mkdir -p "$out/vendor/just-bash" "$out/vendor/web-llm"
# just-bash's browser build still imports a few packages by name: bundled into one module,
# with `node:zlib` (gzip) standing in as missing.
web/node_modules/.bin/esbuild web/node_modules/just-bash/dist/bundle/browser.js --bundle \
  --format=esm --platform=browser --minify --log-level=warning \
  --alias:node:zlib=./web/build/zlib.js --outfile="$out/vendor/just-bash/browser.js"
cp web/node_modules/just-bash/LICENSE "$out/vendor/just-bash/"
cp web/node_modules/@mlc-ai/web-llm/lib/index.js "$out/vendor/web-llm/"
cp web/node_modules/@mlc-ai/web-llm/LICENSE "$out/vendor/web-llm/"

printf '\nBuilt %s.\n' "$out"

if [[ -n "$pack" ]]; then
  step "the package, as a web page embeds it"
  mkdir -p "$pack" "$work/corduroy-web"
  cp -R web/package.json web/README.md web/src web/dist web/demo "$work/corduroy-web/"
  tar -czf "$pack/corduroy-web.tar.gz" -C "$work" corduroy-web
  ls -l "$pack/corduroy-web.tar.gz"
fi
