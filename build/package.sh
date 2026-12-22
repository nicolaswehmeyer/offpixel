#!/bin/sh
# Builds everything that runs on the TV into dist/oxolight-tv.tar.gz.
#
#   RELEASE_KEY  the project's minisign key; with it the package is signed for its version, and TVs accept it as an
#                update. Needs `cargo install rsign2 --version 0.6.4`.
#
# Needs Docker and a Rust toolchain from rustup with both musl targets (see docs/building.md).
set -e
cd "$(dirname "$0")/.."
tools/set-version.sh
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
[ -x "$CARGO" ] || CARGO=$(ls "$HOME"/.rustup/toolchains/stable-*/bin/cargo 2>/dev/null | head -1)
[ -x "$CARGO" ] || CARGO=cargo
PATH="$(dirname "$CARGO"):$PATH"

for target in aarch64-unknown-linux-musl armv7-unknown-linux-musleabi; do
    "$CARGO" build -q --release -p oxo-launchd --target $target
done
docker run --rm -v "$PWD":/work -w /work debian:buster-slim sh build/cross-gl.sh

stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
pkg="$stage/oxolight"
mkdir -p "$pkg/app/assets/fonts" "$pkg/bin" "$pkg/init.d" dist
cp target/armv7-unknown-linux-gnueabi/release/oxo-gl tv/app/appinfo.json tv/app/icon.png "$pkg/app/"
cp crates/oxo-gl/assets/logo.png "$pkg/app/assets/"
cp -R crates/oxo-gl/assets/fonts/icons.ttf crates/oxo-gl/assets/fonts/open "$pkg/app/assets/fonts/"
cp target/aarch64-unknown-linux-musl/release/oxo-launchd "$pkg/bin/oxo-launchd.aarch64"
cp target/armv7-unknown-linux-musleabi/release/oxo-launchd "$pkg/bin/oxo-launchd.armv7"
cp tv/init.d/oxolight tv/init.d/oxohome tv/init.d/lean "$pkg/init.d/"
cp tv/install.sh tv/uninstall.sh LICENSE "$pkg/"
chmod 755 "$pkg"/*.sh "$pkg"/init.d/* "$pkg"/bin/* "$pkg/app/oxo-gl"
# The two tars spell "belongs to root" differently.
case "$(tar --version)" in
    *GNU*) as_root="--owner=0 --group=0" ;;
    *) as_root="--no-xattrs --uid 0 --gid 0" ;;
esac
COPYFILE_DISABLE=1 tar -C "$stage" $as_root -czf dist/oxolight-tv.tar.gz oxolight
rm -f dist/oxolight-tv.tar.gz.minisig
if [ -n "$RELEASE_KEY" ]; then
    version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' tv/app/appinfo.json)
    PATH="$HOME/.cargo/bin:$PATH" rsign sign -W -s "$RELEASE_KEY" -x dist/oxolight-tv.tar.gz.minisig \
        -t "oxolight $version" dist/oxolight-tv.tar.gz
fi
ls -l dist/oxolight-tv.tar.gz*
