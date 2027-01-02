# Offpixel for coding agents

Offpixel is a home screen for rooted LG TVs, written in Rust. Read this first, then only what your task needs.

## Which task is it?

- **"Put my own app on my TV"**, a dashboard, a game, an AI assistant: you do not need to change Offpixel. Follow
  [`.agents/skills/offpixel-app/SKILL.md`](.agents/skills/offpixel-app/SKILL.md).
- **"Show my computer's screen or a camera on the TV"**: [docs/remote-screen.md](docs/remote-screen.md), [docs/personal.md](docs/personal.md).
- **"Change Offpixel itself"**: the rest of this page.

If `private/NOTES.md` exists, read it: it belongs to the owner of this copy and never leaves the computer.

## The parts

| Folder | What is in it |
|---|---|
| `crates/offpixel-ui` | The home screen: SDL2 and OpenGL ES, 32 bit, without rights of its own |
| `crates/offpixeld` | The daemon, root: starts apps, plays video, answers the Home key, voice control |
| `crates/offpixel-voice` | Speech to text |
| `crates/offpixel-control` | The service behind the settings, HTTP on 127.0.0.1:9123 |
| `crates/offpixel-install`, `app` | The installer and the Mac app around it |
| `tv` | Scripts that run on the TV |

## Commands

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                 # needs no TV
python3 tools/test-tv-app.py           # the script of the skill
build/package.sh                       # everything for the TV, needs Docker
tv/deploy.sh <tv> [ssh-key]            # build, copy and swap a running installation
tools/check-privacy.sh                 # before every commit
```

Details: [docs/building.md](docs/building.md).

## Rules

- A TV is somebody's living room. Read [docs/home-screen.md](docs/home-screen.md) and [docs/recovery.md](docs/recovery.md) before you touch one. Look
  first, change one thing at a time, and keep the last state that worked.
- Never write to system partitions. Never stop `legacy-broadcast` or `utp`: the HDMI inputs stay black until the TV restarts.
- Do not switch off a service of LG's because one TV does not need it. Every switch says in plain words what stops working and can be undone. Voice
  control is the one exception that is on by itself.
- Services have to survive standby: file handles and everything remembered may be stale afterwards.
- No code from LG and no GPL code. See [CONTRIBUTING.md](CONTRIBUTING.md).
- Nothing in files, commits or binaries may point to one household: no addresses, network names, serial numbers, keys, home folders.
- Text on the TV is written in English in the code and translated in `crates/offpixel-ui/src/lang`. Tests tell what is missing.
- Say what you have tested on a TV and what you have not.
