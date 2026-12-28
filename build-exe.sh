#!/bin/sh
# Builds dist/nthing-ui.exe on macOS or Linux. Needs only Docker.
#
#   ./build-exe.sh                 fast, for this computer's type of processor
#   ./build-exe.sh linux/amd64     the same file that GitHub builds
#
# The same code always gives the same file on the same type of processor.
set -eu
cd "$(dirname "$0")"
platform=${1:-linux/$(docker version --format '{{.Server.Arch}}')}
name=nthing-build-$(basename "$platform")
docker build -q --platform "$platform" -t "$name" . >/dev/null
mkdir -p dist
docker run --rm --platform "$platform" -v "$PWD":/src -v "$name":/target \
    -v nthing-cargo:/usr/local/cargo/registry -e CARGO_TARGET_DIR=/target "$name" \
    sh -c 'cargo build --release --locked --target x86_64-pc-windows-gnu \
        && cp /target/x86_64-pc-windows-gnu/release/nthing-ui.exe dist/'
ls -l dist/nthing-ui.exe
