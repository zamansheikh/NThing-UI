#!/bin/sh
# Builds dist/nthing-ui.exe on macOS or Linux. Needs only Docker.
set -eu
cd "$(dirname "$0")"
docker build -q -t nthing-build . >/dev/null
docker run --rm -v "$PWD":/src -v nthing-target:/target -v nthing-cargo:/usr/local/cargo/registry \
    -e CARGO_TARGET_DIR=/target nthing-build \
    cargo build --release --locked --target x86_64-pc-windows-gnu
mkdir -p dist
docker run --rm -v "$PWD/dist":/dist -v nthing-target:/target nthing-build \
    cp /target/x86_64-pc-windows-gnu/release/nthing-ui.exe /dist/
ls -l dist/nthing-ui.exe
