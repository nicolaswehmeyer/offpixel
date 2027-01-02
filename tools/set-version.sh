#!/bin/sh
# One version for everything: the app, the package for the TV, and what both say about themselves.
#
# usage: tools/set-version.sh 0.3.0      set it
#        tools/set-version.sh            check that all places agree
set -e
cd "$(dirname "$0")/.."
places() {
    sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1 Cargo.toml/p' Cargo.toml
    sed -n '1,/^\[workspace\]/s/^version = "\(.*\)"/\1 app\/src-tauri\/Cargo.toml/p' app/src-tauri/Cargo.toml
    for f in app/src-tauri/tauri.conf.json tv/app/appinfo.json tv/voice/appinfo.json; do
        sed -n "s|^ *\"version\": \"\\(.*\\)\",|\\1 $f|p" "$f"
    done
}
if [ -n "$1" ]; then
    echo "$1" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "not a version: $1" >&2; exit 1; }
    old=$(places | head -1 | cut -d' ' -f1)
    places | cut -d' ' -f2 | while read -r f; do
        sed "s/^\( *\"*version\"*[ :=]*\"\)$old\"/\1$1\"/" "$f" > "$f.new" && mv "$f.new" "$f"
    done
fi
places
[ "$(places | wc -l)" -eq 5 ] && [ "$(places | cut -d' ' -f1 | sort -u | wc -l)" -eq 1 ] || { echo "versions differ" >&2; exit 1; }
