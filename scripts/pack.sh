#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
(cd crates/worker && worker-build --release)
mkdir -p npm/build
sed -i.bak -E "s#/v[^/]+/kiskadee-.*\.tgz#/v$version/kiskadee-$version.tgz#" example/package.json
rm example/package.json.bak
cp crates/worker/build/index.js crates/worker/build/index_bg.wasm npm/build/
cp LICENSE README.md npm/
(cd npm && npm pkg set version="$version" && npm pack --silent --pack-destination ..)
