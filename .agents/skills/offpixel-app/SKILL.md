---
name: offpixel-app
description: Build an app of your own for a rooted LG TV (webOS) and start it from the Offpixel home screen. Use when somebody wants a dashboard, game, player, camera view, home automation or AI assistant on their LG TV, wants to install or update a webOS app over SSH, or asks for icon sizes, remote keys or screen size of an LG TV app.
license: Apache-2.0
compatibility: Needs Python 3.9 or newer, ssh, and an LG TV with webOS 5 or newer that runs Offpixel, in the same network.
---

# An app of your own on the TV

The result is an app with its own tile on Offpixel's home screen. It starts with OK on the remote or by saying its name.

`scripts/tv-app.py` does everything on the TV. Run it with `--help` once. It installs, starts, and takes a picture of the screen, so you
can see for yourself whether the app works. Do that instead of asking the user what they see.

## Before you begin

Find out, and ask only for what you cannot find:

1. **Address of the TV.** Offpixel shows it under Settings, Network. Set it as `OFFPIXEL_TV`.
2. **The key.** On the Mac that installed Offpixel, the script finds it by itself. Elsewhere set `OFFPIXEL_KEY`. Try `tv-app.py list`; if it
   answers, both are right.
3. **What the app is for**, and whether it needs something that must not be on the TV, such as an AI key. See "Secrets".

`new`, `check` and `pack` (the package alone) work without a TV, so you can begin while it is off.

The TV stands in a living room. Tell the user before the first start that something will appear on the screen.

## Choose the way

| The app | Way |
|---|---|
| Dashboard, controls, lists, chat, light games | **Web app.** HTML, CSS and JavaScript on the TV. Start here unless a row below fits |
| 3D graphics, heavy computing, something that exists as a desktop or web program already | **Remote Screen.** A computer draws and sends video, the TV shows it and passes the remote on. Nothing is installed on the TV. Protocol: `docs/remote-screen.md` in the Offpixel repository |
| A security camera or another RTSP stream | **No app.** Settings, Home Screen, Cameras, Add Camera |
| Answering sentences the TV does not understand | **Voice handler.** A program on the TV gets the text and returns the answer: `docs/voice.md`, "A program of your own" |
| 60 pictures a second with little memory, and you know Rust or C | **Native app** with SDL2 and OpenGL ES, 32 bit. Example: `crates/offpixel-ui`, build: `build/cross-gl.sh` |

## Web app, step by step

Keep the app in the user's own folder, not inside this skill. `tv-app.py` below stands for the full path of the script.

```sh
tv-app.py new my-app --id com.example.myapp --title "My App"   # a working app
# change it, then
tv-app.py check my-app                 # "wrong" has to go; decide about every "look at"
tv-app.py install my-app               # also updates: raise "version" first
tv-app.py shot tv.jpg                  # look at this picture
```

While the TV is off, a browser on the computer shows the layout, though not what the old engine makes of it:

```sh
chrome --headless=new --window-size=1920,1080 --force-device-scale-factor=1 --hide-scrollbars \
    --allow-file-access-from-files --screenshot=app.png file://$PWD/my-app/index.html
```

Repeat change, install, shot until the picture is right. Errors in JavaScript appear in red on the screen because the template puts them
there; keep that while you work.

Done means: `check` is clean, the picture shows the finished app, every function can be reached with arrows and OK alone, Back goes one
level up and leaves the app from its first screen, and the tile on the home screen looks right (`tv-app.py stop <id>`, then `shot`).

## Rules that are easy to get wrong

- **Old browser.** webOS 6 has Chromium 79, webOS 5 has 68. No `?.`, `??`, `replaceAll`, CSS `inset`, `aspect-ratio`, `gap` in flex boxes,
  `:has`. With a bundler set the target to `chrome79`. `check` warns about the common ones. All versions: `references/platform.md`.
- **Screen.** 1920 x 1080 CSS pixels, also on a 4K TV. Keep 80 px free at the sides and 60 px above and below. Text below 28 px cannot be read
  from a sofa.
- **Remote, not mouse.** Everything has a visible focus and works with the arrows (37 to 40), OK (13) and Back (461). Back only arrives with
  `"disableBackHistoryAPI": true`.
- **Files are local.** The app runs from `file://`. Paths are relative. A server in the home network has to allow it with
  `Access-Control-Allow-Origin: *`, and ES modules from local files may be refused: bundle into one classic script.
- **OLED.** Dark ground, nothing bright that stays in one place for hours. webOS has a screen saver of its own that comes over an app nobody
  touches, after 30 minutes according to LG.
- **Memory.** Around 700 to 1000 MB are free. Stop timers, sound and network when `document.hidden` is true.
- **Nothing happens in the background.** webOS suspends a hidden app. Remember when something is due (`localStorage`) and catch up when the app is
  visible again. Whatever has to alert while another app is in front belongs on a computer or in the home automation.

## Pictures

Sizes and what Offpixel makes of them are in `references/icons.md`. In short:

| File | Size | For |
|---|---|---|
| `icon` | 80 x 80 PNG | required by webOS |
| `largeIcon` | 130 x 130 PNG | LG's lists |
| `extraLargeIcon` | the logo alone on a transparent ground. The logo itself, without margin, 280 wide or 140 high | the tile on Offpixel's home screen |
| `iconColor` | `#rrggbb` | colour of the tile |

Only use pictures the user may use.

## Secrets

Whatever is in the app can be read by everybody who gets the files. Never put an API key or a password into it. For an AI service, run a small
server on a computer that is always on, keep the key there, and let the app ask that server. Give the server one narrow task, not a way to run
anything, and let it accept requests from the home network only.

## Voice

- "Open My App" works once Offpixel has read the list of apps again, after ten minutes at the latest.
- "Search for jazz in My App" works if `appinfo.json` has the line `inAppVoiceIntent` from the template. The app gets
  `{"intent": "SearchContent", "intentParam": "jazz", "languageCode": "en-US"}` with the events `webOSLaunch` and `webOSRelaunch`. Try it without
  speaking: `tv-app.py start <id> '{"intent":"SearchContent","intentParam":"jazz"}'`.

## Never

- Never write to the TV's system partitions, and never stop or replace a service of LG's for an app. Some look useless and carry the HDMI inputs.
- Never use `sed -i`, `>` or `mv` on anything in `/dev`. On this system `sed -i` on `/dev/null` replaces the device with a file, and then no app
  starts any more until the TV restarts.
- Never restart the TV or remove apps you did not install without asking.
- Never install LG's Developer Mode app on a rooted TV. It can delete root and everything that depends on it.
- Over SSH add `</dev/null` to every `luna-send`, or it prints nothing.
