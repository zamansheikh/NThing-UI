# Builds the Windows .exe on macOS or Linux; see build-exe.sh.
FROM rust:1-trixie
RUN apt-get update \
    && apt-get install -y --no-install-recommends gcc-mingw-w64-x86-64 \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add x86_64-pc-windows-gnu \
    && rustup component add clippy
WORKDIR /src
