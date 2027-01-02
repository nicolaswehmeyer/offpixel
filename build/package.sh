#!/bin/sh
# Builds everything that runs on the TV into dist/offpixel-tv.tar.gz.
#
#   RELEASE_KEY  the project's minisign key; with it the package is signed for its version, and TVs accept it as an
#                update. Needs `cargo install rsign2 --version 0.6.4`.
#
# Needs Docker and a Rust toolchain from rustup with the three musl targets (see docs/building.md).
set -e
cd "$(dirname "$0")/.."
tools/set-version.sh
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
[ -x "$CARGO" ] || CARGO=$(ls "$HOME"/.rustup/toolchains/stable-*/bin/cargo 2>/dev/null | head -1)
[ -x "$CARGO" ] || CARGO=cargo
PATH="$(dirname "$CARGO"):$PATH"

for target in aarch64-unknown-linux-musl armv7-unknown-linux-musleabi; do
    "$CARGO" build -q --release -p offpixeld --target $target
done
# Speech: NEON for 32 bits, and for 64 bits one build for any processor and one for those with dot products. The last in a
# folder of its own, because those instructions must not get into anything else.
"$CARGO" build -q --release -p offpixel-voice --target aarch64-unknown-linux-musl
"$CARGO" build -q --release -p offpixel-voice --target armv7-unknown-linux-musleabihf
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C target-feature=+crt-static,+dotprod" \
    "$CARGO" build -q --release -p offpixel-voice --target aarch64-unknown-linux-musl --target-dir target/dotprod
docker run --rm -v "$PWD":/work -w /work debian:buster-slim sh build/cross-gl.sh

stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
pkg="$stage/offpixel"
mkdir -p "$pkg/app/assets/fonts" "$pkg/bin" "$pkg/init.d" dist
cp target/armv7-unknown-linux-gnueabi/release/offpixel-ui tv/app/appinfo.json tv/app/icon.png "$pkg/app/"
cp crates/offpixel-ui/assets/logo.png "$pkg/app/assets/"
cp -R crates/offpixel-ui/assets/fonts/icons.ttf crates/offpixel-ui/assets/fonts/open "$pkg/app/assets/fonts/"
cp target/armv7-unknown-linux-gnueabi/release/offpixel-decoder "$pkg/bin/"
cp target/aarch64-unknown-linux-musl/release/offpixeld "$pkg/bin/offpixeld.aarch64"
cp target/armv7-unknown-linux-musleabi/release/offpixeld "$pkg/bin/offpixeld.armv7"
cp target/aarch64-unknown-linux-musl/release/offpixel-voice "$pkg/bin/offpixel-voice.aarch64"
cp target/dotprod/aarch64-unknown-linux-musl/release/offpixel-voice "$pkg/bin/offpixel-voice-fast.aarch64"
cp target/armv7-unknown-linux-musleabihf/release/offpixel-voice "$pkg/bin/offpixel-voice.armv7"
mkdir "$pkg/voice"; cp tv/voice/appinfo.json "$pkg/voice/"
cp tv/init.d/offpixel tv/init.d/offpixel-home tv/init.d/lean "$pkg/init.d/"
cp tv/install.sh tv/uninstall.sh LICENSE "$pkg/"
chmod 755 "$pkg"/*.sh "$pkg"/init.d/* "$pkg"/bin/* "$pkg/app/offpixel-ui"
# The two tars spell "belongs to root" differently.
case "$(tar --version)" in
    *GNU*) as_root="--owner=0 --group=0" ;;
    *) as_root="--no-xattrs --uid 0 --gid 0" ;;
esac
COPYFILE_DISABLE=1 tar -C "$stage" $as_root -czf dist/offpixel-tv.tar.gz offpixel
rm -f dist/offpixel-tv.tar.gz.minisig
if [ -n "$RELEASE_KEY" ]; then
    version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' tv/app/appinfo.json)
    PATH="$HOME/.cargo/bin:$PATH" rsign sign -W -s "$RELEASE_KEY" -x dist/offpixel-tv.tar.gz.minisig \
        -t "offpixel $version" dist/offpixel-tv.tar.gz
fi
ls -l dist/offpixel-tv.tar.gz*
