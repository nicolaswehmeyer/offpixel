#!/bin/sh
# Builds the Mac app for Apple silicon and Intel, signs it, has Apple notarize it and packs dist/Oxolight.dmg.
#
#   SIGN_AS         name of a Developer ID Application certificate in the keychain; without it, ad hoc
#   NOTARY_PROFILE  keychain profile made with `xcrun notarytool store-credentials`; without it, not notarized
#
# Needs rustup and `cargo install tauri-cli`. Run build/package.sh first, or let this do it.
set -e
cd "$(dirname "$0")/.."
root=$PWD
PATH="$HOME/.cargo/bin:$(dirname "$(ls "$HOME"/.rustup/toolchains/stable-*/bin/cargo | head -1)"):$PATH"
[ -f dist/oxolight-tv.tar.gz ] || build/package.sh

# No paths of this computer in the program.
export RUSTFLAGS="--remap-path-prefix=$root=/oxolight --remap-path-prefix=$HOME=/home"
app="$root/app/src-tauri/target/universal-apple-darwin/release/bundle/macos/Oxolight.app"
(cd app/src-tauri && cargo tauri build --target universal-apple-darwin --bundles app --no-sign)
strip -S -x "$app/Contents/MacOS/Oxolight"

if [ -n "$SIGN_AS" ]; then
    codesign --force --options runtime --timestamp --sign "$SIGN_AS" "$app"
else
    codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"

stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"; ln -s /Applications "$stage/Applications"
rm -f dist/Oxolight.dmg
hdiutil create -quiet -volname Oxolight -srcfolder "$stage" -format ULFO dist/Oxolight.dmg
if [ -n "$SIGN_AS" ]; then codesign --timestamp --sign "$SIGN_AS" dist/Oxolight.dmg; fi
if [ -n "$NOTARY_PROFILE" ]; then
    xcrun notarytool submit dist/Oxolight.dmg --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple dist/Oxolight.dmg
fi
ls -l dist/Oxolight.dmg
