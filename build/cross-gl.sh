#!/bin/sh
# Builds offpixel-ui for the TV's app ABI: 32-bit ARM, soft float, glibc 2.28. Runs inside debian:buster-slim,
# whose glibc matches; build/package.sh calls it.
#
# The app links against the SDL2 libraries that are part of webOS. They are LG's build and not ours to pass
# on, and linking needs no more than their names, so empty stand-ins with the same symbols are made here.
set -e
export CARGO_HOME=/work/build/cargo-home RUSTUP_HOME=/work/build/rustup-home
TARGET=armv7-unknown-linux-gnueabi
if ! command -v arm-linux-gnueabi-gcc >/dev/null 2>&1; then
    sed -i 's|http://deb.debian.org|http://archive.debian.org|g; s|http://security.debian.org|http://archive.debian.org|g; /buster-updates/d' /etc/apt/sources.list
    apt-get -o Acquire::Check-Valid-Until=false -qq update
    DEBIAN_FRONTEND=noninteractive apt-get install -qq -y --no-install-recommends \
        gcc-arm-linux-gnueabi libc6-dev-armel-cross gcc libc6-dev curl ca-certificates >/dev/null 2>&1
fi
if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
fi
. "$CARGO_HOME/env"
rustup -q target add $TARGET >/dev/null 2>&1
cd /work

stubs=target/stubs; mkdir -p $stubs
stub() { # library, symbol prefix
    sed -n "s/^ *pub fn \($2_[A-Za-z0-9_]*\)(.*/void \1(void) {}/p" crates/offpixel-ui/src/sdl.rs > $stubs/$1.c
    arm-linux-gnueabi-gcc -shared -fPIC -nostdlib -Wl,-soname,lib$1-2.0.so.0 -o $stubs/lib$1.so $stubs/$1.c
}
stub SDL2 SDL; stub SDL2_image IMG; stub SDL2_ttf TTF
cargo build -q --release -p offpixel-ui --target $TARGET
