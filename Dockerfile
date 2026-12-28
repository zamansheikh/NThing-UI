# Builds the Windows .exe on macOS or Linux; see build-exe.sh.
# The exact version matters: the same tools make exactly the same file.
FROM rust:1.100.1-trixie
RUN apt-get update \
    && apt-get install -y --no-install-recommends gcc-mingw-w64-x86-64 \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add x86_64-pc-windows-gnu \
    && rustup component add clippy
WORKDIR /src
