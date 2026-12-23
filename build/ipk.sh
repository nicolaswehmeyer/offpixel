#!/bin/sh
# Packs dist/offpixel-tv.tar.gz as an IPK for the Homebrew Channel, with the manifest its store reads.
#
# Needs ares-package from https://github.com/webosbrew/ares-cli-rs, in the PATH or as $ARES_PACKAGE.
set -e
cd "$(dirname "$0")/.."
ARES="${ARES_PACKAGE:-ares-package}"
command -v "$ARES" >/dev/null || { echo "ares-package is missing, see docs/building.md" >&2; exit 1; }

stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
tar -C "$stage" -xzf dist/offpixel-tv.tar.gz
# The app lies open; what needs root goes to `system`, where the first start finds it (tv/install.sh --setup).
mv "$stage/offpixel/app" "$stage/app"
mv "$stage/offpixel" "$stage/app/system"
rm -f dist/*.ipk
"$ARES" -o dist "$stage/app"

field() { sed -n "s/^ *\"$1\": *\"\\([^\"]*\\)\".*/\\1/p" tv/app/appinfo.json; }
id=$(field id); version=$(field version)
ipk=$(basename dist/"$id"_"$version"_*.ipk)
release=https://github.com/nicolaswehmeyer/offpixel/releases/download/v$version
cp tv/app/icon.png dist/
cat > "dist/$id.manifest.json" <<EOF
{
  "id": "$id",
  "version": "$version",
  "type": "$(field type)",
  "title": "$(field title)",
  "appDescription": "$(field appDescription)",
  "iconUri": "$release/icon.png",
  "sourceUrl": "https://github.com/nicolaswehmeyer/offpixel",
  "rootRequired": true,
  "ipkUrl": "$release/$ipk",
  "ipkHash": { "sha256": "$(shasum -a 256 "dist/$ipk" | cut -d' ' -f1)" },
  "ipkSize": $(wc -c < "dist/$ipk" | tr -d ' ')
}
EOF
ls -l "dist/$ipk"
