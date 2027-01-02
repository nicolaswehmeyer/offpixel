# Contributing

The most useful thing right now is a report from a TV that is not in the table of the [README](README.md): model,
webOS version, and what happened. There is a form for it under Issues.

## Before you change something

- **Everything on until the user turns it off.** Do not disable an LG feature because you do not use it. Say in plain words
  what stops working, and make it possible to undo. The one exception is [voice control](docs/voice.md): two programs cannot answer the
  same key, so ours replaces LG's, and one switch brings LG's back.
- **No writes to system partitions.** Bind mounts, `/var/lib/webosbrew` and the app's own folder are enough.
- **No built-in household.** Addresses, names and accounts come from the TV or the user.
- **No code or files from LG**, and nothing under a licence that Apache-2.0 cannot take in. That includes GPL code from
  other webOS projects, however good it is.
- **The home screen runs all day on an OLED.** It draws only while something changes, and nothing bright stays in one place.

## Practical

- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test` have to pass.
- `git config core.hooksPath .githooks` runs a check for personal data before each commit.
- Text on the TV is written in English in the code. `crates/offpixel-ui/src/lang` has one file for each language, and a test
  tells you what is missing. French and Spanish could use the eye of a native speaker, and new languages are welcome.
- Try changes on a TV with `tv/deploy.sh`. If you cannot, say so in the pull request.
