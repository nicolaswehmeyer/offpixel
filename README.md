<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/lockup-white.svg">
    <img src="brand/lockup.svg" alt="Offpixel" width="320">
  </picture>
</p>

<p align="center"><b>Unleash your LG OLED TV.</b><br>A beautiful, ad-free home screen, native in Rust.</p>

<p align="center">
  <a href="../../releases/latest">Download for Mac</a> ·
  <a href="#will-it-work-on-my-tv">Supported TVs</a> ·
  <a href="docs/personal.md">Make it yours</a> ·
  <a href="docs/recovery.md">If something goes wrong</a>
</p>

![Clock, date and weather above a row of apps on clear glass, with the Golden Gate Bridge at sunset behind them](docs/images/home.jpg)

An LG OLED has a wonderful panel and a home screen full of promotions. Offpixel replaces that home screen. You turn the TV on
and see your apps.

Offpixel is a native program of about one megabyte. It draws with OpenGL ES, leaves video to the TV's own 4K decoder, and stops
drawing when nothing on the screen moves.

| On the same TV | LG's home screen | Offpixel |
|---|---|---|
| Memory | 124 MB | 12 MB |
| Promotions and recommendations | on the first screen | none |
| Account and usage data | asks you for both | none |

<sub>Memory on an OLED C1 with webOS 6.5.3, five minutes after a restart, Offpixel with a 4K video behind the apps.
[How this was measured](docs/lg-services.md#measuring).</sub>

## A look around

| | |
|---|---|
| ![The second row of apps, with the picture behind them blurred](docs/images/rows.jpg) | ![Five large tiles in a row, without widgets, above a snowy landscape](docs/images/large.jpg) |
| The first row stands on clear glass. Go further down and the picture steps back. | Switch clock and weather off, or make the apps larger. |
| ![The quick menu with inputs, brightness and night mode, above a canyon](docs/images/menu.jpg) | ![The screen saver, showing mountains](docs/images/screensaver.jpg) |
| Inputs, brightness and night mode are one press away. | The same videos are the screen saver. |

Offpixel comes with videos made from NASA footage, if you want them. Your own photos and videos work too, stored on the TV or streamed
[from a folder on your computer or NAS](docs/backgrounds.md), as in the pictures above.

## What it can do

**Home screen.** Put your apps in any order, five, six or seven in a row. Apps you install from LG's store show up by
themselves, on a tile made from their own logo and colour. A camera in your network can have a tile as well.

**Your own backgrounds.** Photos and videos from a folder in your network play behind the apps and as the screen saver. Type in the
address on the TV, and it finds what is there. [How to set it up](docs/backgrounds.md).

**Picture and sound.** Brightness, picture mode, contrast, sound output and most of what LG spreads over its menus. Night mode dims
and warms the picture at sunset, or at the times you set.

**Sharing.** Switch AirPlay and Miracast on or off and give the TV a name. Guests join your Wi-Fi by scanning a code on
the screen.

**Voice control that stays at home.** Hold the microphone button and say "play Stranger Things on Netflix" or "it's too loud". The speech
model runs on the TV itself, in English, German, French or Spanish, without LG, an account or a server. It needs a Magic Remote with a
microphone and takes about 80 MB of memory. It replaces LG's voice recognition; one switch brings that back. [How it works](docs/voice.md).

<p align="center"><img src="docs/images/voice.jpg" alt="A pill at the lower edge of the screen says: Searching YouTube for live jazz in Paris" width="720"></p>

**Your own apps.** Write one yourself, or let a coding agent do it: [a prompt to copy, a template and a script](docs/apps.md) bring it onto the TV, with a
tile of its own on the home screen.

**LG's services.** ThinQ, AI analysis, Alexa and a few others can be switched off if you do not use them. Until you do, they stay as they
are.

**Updates.** The TV can update itself from this page when you ask it to. If a new version does not start, the old one comes back.

The interface speaks English, German, French and Spanish.

## Will it work on my TV?

Offpixel needs full access to the TV, usually called root. LG does not offer that, so the installer uses a gap in LG's
software to get it. On many TVs that gap is still open, on some it has been closed.

| webOS | Can the TV be opened? | Offpixel on it |
|---|---|---|
| 6 | Yes | Developed and tested on an OLED C1 |
| 5, 7 up to 7.5, 8, 9, 10 up to 10.3.1, 11 up to 11.1 | Yes, others have done it | Should work, nobody has confirmed it yet |
| 7.6, 10.3.2, 11.2 and newer | Depends on the firmware. LG closed the gap in updates from autumn 2026 | Should work, nobody has confirmed it yet |
| 4 and older | | Not supported |

The number says little about the age of a TV: LG brings new versions to older models, so a C2 from 2022 can run webOS 11. The app
shows the version before it downloads or changes anything. It only turns away webOS 4 and older. In every other case you can try, and
if the TV refuses, nothing on it has changed.

**One TV has been tested so far,** from the first step to removing everything again. If you try another model, please
[write down how it went](../../issues/new/choose), also if it did not work. That helps more than anything else right now.

## Install

There are two ways. If your TV is not rooted yet, or you do not know, take the first.

### With a Mac

You need a Mac with macOS 12 or newer in the same network as the TV.

1. Download **Offpixel.dmg** from the [latest release](../../releases/latest) and drag the app to Applications.
2. Open it and let it use the local network when macOS asks. Otherwise it cannot find the TV.
3. Press **Patch** and read what it is going to download.
4. Watch the TV. It asks you twice, first to accept the connection and later to restart.

After a few minutes the TV starts with Offpixel. If you prefer a terminal, there is a [command line version](docs/building.md#without-the-mac-app).

<p align="center"><img src="docs/images/app.png" alt="The Mac app, ready to patch a TV" width="720"></p>

To go back, open the app and choose **Remove from TV**. The TV restarts with LG's home screen, as it was before.

### On a rooted TV, without a computer

Offpixel is also an app for the [Homebrew Channel](https://github.com/webosbrew/webos-homebrew-channel). It is not in its store yet. Until
then, install the `.ipk` from the [latest release](../../releases/latest) with
[webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop).

Open Offpixel on the TV and press **Set Up**. On webOS 6 to 9 the Home key then opens it. On other versions install
[Home Chooser](https://github.com/webosbrew/home-chooser) from the Homebrew Channel and choose Offpixel there. If you already use Home
Chooser, Offpixel leaves the Home key to it on every version.

Delete the app to go back. Within a minute the rest is gone too, and the Home key opens LG's home screen.

### Before you start

- Do this with your own TV only. It may cost you the warranty.
- LG's updates would remove Offpixel, so the Mac app blocks them unless you say otherwise. Without it, switch them off under Settings,
  Homebrew. You then miss LG's security fixes too.
  Keep the TV in a network you trust.
- Never install LG's Developer Mode app on a rooted TV. It can delete everything Offpixel needs at the next start.
- LG's system partition is never written to, and the test TV has survived a lot. Still, nobody can promise that yours will.

## How it works

| Step | What happens | Done by |
|---|---|---|
| Find | Looks for the TV in your network and asks for its webOS version | Offpixel |
| Download | Fetches the tools listed below and compares their checksums | Offpixel |
| Open | Gets root and installs the Homebrew Channel, which keeps it | SlopBro |
| Secure | Stores a key on the TV that only your Mac has, and closes the open telnet access | Offpixel |
| Copy | Copies Offpixel to the TV, about 4 MB | Offpixel |
| Start | Restarts the TV | Offpixel |

If your TV is rooted already, the first half is skipped.

On the TV, Offpixel lives where homebrew belongs, in `/media/developer/apps` and `/var/lib/webosbrew`. Each time the TV starts, it
covers LG's home program with its own, in memory only. Take the hook away and LG's home screen is back.
[docs/home-screen.md](docs/home-screen.md) has the details, including what did not work.

### What it downloads

None of this is part of the repository. The app shows you the list first, fetches everything from its authors, and stops if a checksum
is wrong.

| Package | What for | Licence |
|---|---|---|
| [SlopBro](https://github.com/throwaway96/slopbro) by throwaway96 | Opens the TV | AGPL-3.0 |
| [Homebrew Channel](https://github.com/webosbrew/webos-homebrew-channel) by webosbrew | Keeps it open and starts Offpixel | MIT |
| [Python](https://github.com/astral-sh/python-build-standalone) | Runs SlopBro, if your Mac has no Python | PSF-2.0 |
| [Earth, Moon and Sun](docs/backgrounds.md#the-nasa-videos) | The videos, optional | Public domain |

Without SlopBro and the Homebrew Channel there would be no Offpixel. If you like it, think of their authors first.

### What leaves your TV

There is no telemetry and no account. These are all the connections Offpixel makes:

- **GitHub**, when you press *Check for Updates* on the TV, and each time the Mac app opens.
- **[Open-Meteo](https://open-meteo.com)**, every half hour while the home screen is in front, if you turned on the weather.
- **[GeoJS](https://www.geojs.io)**, to find out which city you are in, if you turned on the weather and did not choose a place.
- **Your own router**, once a minute while the home screen is in front, to notice when the internet is gone.
- **Hugging Face**, to download the speech model, when voice control is switched on or its language changes. What you say never leaves the TV.
- **Your cameras, your server with photos and videos, and the computer whose screen you show**, if you entered any.

The service behind the settings menu can only be reached from the TV itself and turns web pages away.

## Make it yours

After the installation you can log in to your TV over SSH, with a key that only your Mac has:

```sh
ssh -i ~/Library/Application\ Support/Offpixel/id_ed25519 root@<tv>
```

You can change wallpapers, tiles, the startup logo and more without touching the code. [docs/personal.md](docs/personal.md) shows how.
[docs/apps.md](docs/apps.md) is about apps of your own.
If you do want to change the code, alone or with a coding agent, this builds it and puts it on the TV:

```sh
tv/deploy.sh <tv> ~/Library/Application\ Support/Offpixel/id_ed25519
```

Read [docs/recovery.md](docs/recovery.md) first and be careful with commands you do not understand. Root can break a TV.

## Build it

```sh
git clone https://github.com/nicolaswehmeyer/offpixel && cd offpixel
cargo test
build/package.sh      # what runs on the TV
build/app.sh          # the Mac app
```

[docs/building.md](docs/building.md) lists what you need and [CONTRIBUTING.md](CONTRIBUTING.md) what to keep in mind.

| Folder | What is in it |
|---|---|
| `crates/offpixel-ui` | The home screen |
| `crates/offpixeld` | The daemon that starts apps, plays video and answers the Home key |
| `crates/offpixel-voice` | Speech to text for voice control |
| `crates/offpixel-control` | The service behind the settings |
| `crates/offpixel-install` | Finding, opening and installing, also as a command line program |
| `crates/offpixel-ssap`, `crates/offpixel-json` | LG's network protocol and a small JSON parser |
| `app` | The Mac app, a [Tauri](https://tauri.app) window around `offpixel-install` |
| `tv` | What runs on the TV when it starts, when you install and when you remove |

## Other projects

Offpixel tries to stay small. If you miss something, one of these may suit you better:
[Luma](https://github.com/ecklf/lg-luma) has widgets you can write yourself and runs on many more models, and
[Glasshouse](https://github.com/rorygallagher2024/glasshouse) lets you control and inspect the whole TV from a browser.

## Legal

Offpixel is a private hobby project. Nobody earns money with it, there is no support to rely on, and you use it at your own risk.
Please read the [disclaimer](DISCLAIMER.md) before you change your TV. Whether you may root a device you own depends on where you live.

The code is under [Apache-2.0](LICENSE). You may pass on your own version, but please give it another name. The interface font is Hanken
Grotesk and the icons are Material Symbols by Google; both are free to use, see [docs/building.md](docs/building.md#fonts-and-icons).
Speech is recognised with TinyASR (Apache-2.0) and Silero VAD (MIT).
Weather data comes from Open-Meteo under CC BY 4.0. The early start follows an idea of Luma's, see [LICENSES](LICENSES/luma-MIT.txt).

LG Electronics has nothing to do with this project. LG, webOS and the names and logos of the apps belong to their owners. The logos in
the pictures come from the apps installed on the TV and are not part of this repository. Offpixel contains no LG software and does not
touch copy protection. Streaming apps run unchanged.
