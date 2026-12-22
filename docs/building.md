# Building

## What you need

- Rust from [rustup](https://rustup.rs), with the targets for the TV and, for the app, for both kinds of Mac:

  ```sh
  rustup target add aarch64-unknown-linux-musl armv7-unknown-linux-musleabi
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  ```

- Docker, for the home screen. It needs an old C library that matches the TV's.
- `cargo install tauri-cli`, for the Mac app.

Nothing has to be copied from a TV. The home screen uses the SDL2 that is part of webOS; for linking, `build/cross-gl.sh`
makes empty libraries with the same names.

## The parts

```sh
cargo test                  # runs on the computer, needs no TV
build/package.sh            # dist/oxolight-tv.tar.gz, everything for the TV
build/app.sh                # dist/Oxolight.dmg, contains the package above
```

`build/app.sh` signs for this computer only. To pass the app on, set `SIGN_AS` and `NOTARY_PROFILE`; the script explains them.

## Working on a TV that is rooted already

```sh
tv/deploy.sh <tv> [ssh-key]
```

This builds, copies and swaps the running installation in a few seconds.

## Without the Mac app

```sh
cargo run --release -p oxo-install -- find
cargo run --release -p oxo-install -- status <ip>
cargo run --release -p oxo-install -- install <ip> dist/oxolight-tv.tar.gz
cargo run --release -p oxo-install -- uninstall <ip>
```

It does the same as the app and asks before it downloads anything. So far it runs on macOS only.

## Fonts and icons

`build/fonts/build.py` makes one small font per text style, because the TV's text library cannot use variable fonts, and
turns the icon paths in `icons.json` into another. It needs `fonttools` and `uharfbuzz`.

```sh
python3 build/fonts/build.py build/fonts/hanken-grotesk.ttf crates/oxo-gl/assets/fonts/open
python3 build/fonts/build.py build/fonts/icons.json crates/oxo-gl/assets/fonts
```

The icons are [Material Icons](https://github.com/google/material-design-icons) by Google, Apache-2.0.
