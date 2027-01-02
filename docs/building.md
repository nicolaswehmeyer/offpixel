# Building

## What you need

- Rust from [rustup](https://rustup.rs), with the targets for the TV and, for the app, for both kinds of Mac:

  ```sh
  rustup target add aarch64-unknown-linux-musl armv7-unknown-linux-musleabi armv7-unknown-linux-musleabihf
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  ```

- Docker, for the home screen. It needs an old C library that matches the TV's.
- `cargo install tauri-cli`, for the Mac app.
- `ares-package` from [ares-cli-rs](https://github.com/webosbrew/ares-cli-rs), for the IPK.

Nothing has to be copied from a TV. The home screen uses the SDL2 that is part of webOS; for linking, `build/cross-gl.sh`
makes empty libraries with the same names.

## The parts

```sh
cargo test                  # runs on the computer, needs no TV
build/package.sh            # dist/offpixel-tv.tar.gz, everything for the TV
build/app.sh                # dist/Offpixel.dmg, contains the package above
build/ipk.sh                # the package above as an IPK for the Homebrew Channel, and its manifest
```

`build/app.sh` signs for this computer only. To pass the app on, set `SIGN_AS` and `NOTARY_PROFILE`; the script explains them.

## Releasing

```sh
tools/set-version.sh 0.3.0
RELEASE_KEY=... build/package.sh
SIGN_AS="Developer ID Application: ..." NOTARY_PROFILE=... build/app.sh
build/ipk.sh
gh release create v0.3.0 dist/Offpixel.dmg dist/offpixel-tv.tar.gz dist/offpixel-tv.tar.gz.minisig \
    dist/*.ipk dist/*.manifest.json dist/icon.png
```

The store of the Homebrew Channel reads the manifest from the latest release, so it needs all three of the last ones every time.
`webosbrew-ipk-verify` from [dev-toolbox-cli](https://github.com/webosbrew/dev-toolbox-cli) runs the store's own check.

A TV fetches `offpixel-tv.tar.gz` and its `.minisig` when somebody presses **Check for Updates**. It accepts them only if
they were signed with the key whose public half is in `crates/offpixeld/src/update.rs`, for exactly the version of the
release. Without that key you can still build and install everything; to let your own TVs update from your own releases,
make a pair with `rsign generate` and change the key and the address there.

Installed apps look for `Offpixel.dmg` in the latest release, so the name has to stay. They accept only an app with the same
identifier and developer team, see `app/src-tauri/src/update.rs`. To try an update before publishing it, build the older
app with `OFFPIXEL_RELEASES=http://127.0.0.1:8000`, and serve `/latest` as a redirect to `/tag/v0.3.0`, and
`/download/v0.3.0/Offpixel.dmg`. The same variable works for `build/package.sh` and the update on the TV.

The video wallpapers are a release of their own, `wallpapers-1`, because they rarely change. It must never be the latest
release (`gh release create --latest=false`), or nobody finds updates any more. `build/wallpapers.py` makes them; the
checksum is in `crates/offpixel-install/src/packages.rs`.

## Working on a TV that is rooted already

```sh
tv/deploy.sh <tv> [ssh-key]
```

This builds, copies and swaps the running installation in a few seconds.

## Without the Mac app

```sh
cargo run --release -p offpixel-install -- find
cargo run --release -p offpixel-install -- status <ip>
cargo run --release -p offpixel-install -- install <ip> dist/offpixel-tv.tar.gz
cargo run --release -p offpixel-install -- uninstall <ip>
```

It does the same as the app and asks before it downloads anything. So far it runs on macOS only.

## Fonts and icons

`build/fonts/build.py` makes one small font per text style, because the TV's text library cannot use variable fonts, and
turns the icon paths in `icons.json` into another. It needs `fonttools` and `uharfbuzz`.

```sh
python3 build/fonts/build.py build/fonts/hanken-grotesk.ttf crates/offpixel-ui/assets/fonts/open
python3 build/fonts/build.py build/fonts/icons.json crates/offpixel-ui/assets/fonts
```

The icons are [Material Symbols](https://github.com/google/material-design-icons) by Google, rounded and filled, Apache-2.0. The arrow
at the end of a row is our own.

`TILE_SHEET=<dir> cargo test -p offpixel-ui tile_sheet -- --ignored` draws tiles from raw icons, as raw RGBA. That is quicker than
looking at a TV.
