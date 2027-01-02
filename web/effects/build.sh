#!/bin/sh
set -e
cd "$(dirname "$0")"
PATH="$(dirname "$(rustup which --toolchain stable rustc)"):$PATH" CARGO_TARGET_DIR=/tmp/vouy-effects cargo build --release --target wasm32-unknown-unknown
mkdir -p dist
cp /tmp/vouy-effects/wasm32-unknown-unknown/release/vouy_effects.wasm dist/effects.wasm
ls -l dist/effects.wasm
