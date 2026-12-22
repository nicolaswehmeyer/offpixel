<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/lockup-white.svg">
    <img src="brand/lockup.svg" alt="Offpixel" width="320">
  </picture>
</p>

<p align="center"><b>Unleash your LG OLED TV.</b><br>A beautiful, ad-free home screen, native in Rust.</p>

![The home screen: one row of apps on a dark background, clock and settings in the corner](docs/images/home.jpg)

**LG's home screen takes 124 MB of the TV's memory. Offpixel takes 12.**

Offpixel replaces the home screen of LG webOS TVs. Everything that runs on the TV is native Rust: no browser, no web view,
no framework in between. The interface is drawn straight on the GPU with OpenGL ES, and video goes to the TV's own 4K hardware
decoder. When nothing moves, nothing is drawn.

| On the same TV | LG's home screen | Offpixel |
|---|---|---|
| Memory | 124 MB | 12 MB |
| Processor, with a 4K video behind the apps | has no video background | 0.4 % of one core |
| Promotions and recommendations | on the first screen | none |
| Account, telemetry | LG account, usage data | none |

<sub>OLED C1, webOS 6.5.3, five minutes after a restart. [How this was measured](docs/lg-services.md#measuring).</sub>

![Settings, page Picture](docs/images/settings.jpg)

**What you get**

- Your installed apps in the order you like, five, six or seven in a row. Hold OK to move or remove one.
- Widgets above the apps, if you want them: date, weather, and a clock with a small sky that follows the weather.
- New apps come from LG's app store, which has a tile of its own. What you install there appears on the Home Screen, with a
  tile made from the app's own logo and colour.
- Inputs, brightness, night mode and screen off in one small menu next to the clock.
- Picture, sound, network and system settings in one place, including the ones LG hides several levels deep.
- A QR code on the TV lets guests join your Wi-Fi.
- AirPlay and Miracast can be turned on and off, and the TV renamed, without opening LG's settings.
- A night mode that dims and warms the picture at sunset or at fixed times.
- Six 4K wallpaper videos of the Earth, the Moon and the Sun, behind the apps and as screensaver. Your own videos and photos work too.
- Network cameras as tiles, if you have any.
- Switches for LG services you do not use. Everything stays on until you turn it off.

The interface is available in English, German, French and Spanish. It follows the TV, or you choose under Settings, General, Language.

## Will it work on my TV?

Offpixel needs root, which means full access to the TV. LG does not offer that, so the installer opens the TV through a
gap in LG's software. That gap is open on many TVs and closed on some.

| webOS | Marketing name | State |
|---|---|---|
| 6 | webOS 6.0 (2021) | Developed and tested on an OLED C1 with 6.5.3 |
| 5, 7, 8, 9 | 2020, webOS 22, 23, 24 | Should work, not confirmed yet |
| 10 and newer | webOS 25 and later | Closed by LG in updates since about 10 October 2026, may work on older firmware |
| 4 and older | up to 2019 | Not supported |

If you try it on a TV that is not confirmed yet, please [tell us how it went](../../issues/new/choose).

**So far one TV has been tested,** with every step from rooting to removal. Rooting itself is done by
[SlopBro](https://github.com/throwaway96/slopbro), whose author reports success on webOS 4 to 11.

## Install

You need a Mac with macOS 12 or newer, in the same network as the TV.

1. Download **Offpixel.dmg** from the [latest release](../../releases/latest) and drag the app to Applications.
2. Open it. macOS asks whether it may use the local network; it needs that to reach the TV.
3. Press **Patch**. Read what will be downloaded, and agree.
4. The TV asks twice: accept the connection, and later choose *Reboot now*.

A few minutes later the TV starts with Offpixel. There is also a [command line version](docs/building.md).

![The Mac app with the Patch button](docs/images/app.png)

## How it works

The app does nothing that you could not do by hand. These are the steps:

| Step | What happens | Who does it |
|---|---|---|
| Find | Looks for LG's control port in your network and asks for the webOS version | Offpixel |
| Download | Fetches SlopBro, and Python if your Mac has none, and compares checksums | Offpixel, after you agreed |
| Open | Gets root through a known gap and installs the Homebrew Channel, which keeps the TV open | SlopBro |
| Secure | Puts a key on the TV that only your Mac has, then closes the open telnet shell | Offpixel |
| Copy | Copies Offpixel, 1.3 MB, to two folders | Offpixel |
| Start | Restarts the TV | Offpixel |

A TV that is rooted already skips the first half.

**On the TV** Offpixel lives in `/media/developer/apps` and `/var/lib/webosbrew`, where homebrew belongs. LG's system
partition is not changed. A small program takes the place of LG's home screen each time the TV starts, by covering
one file in memory. [docs/home-screen.md](docs/home-screen.md) has the details, and what turned out not to work.

**On your network** the TV talks to nobody because of Offpixel, except to cameras and videos you add yourself, to
GitHub when you press **Check for Updates**, and to
[Open-Meteo](https://open-meteo.com) if you turn on the weather. Unless you choose a city, [GeoJS](https://www.geojs.io) is asked
which one your internet address belongs to. To tell you when the internet is gone, the TV asks your own router's DNS server once a
minute while the home screen is in front. There is no
telemetry. The Mac app asks GitHub for a newer version when it opens. The control service on the TV listens to the TV
itself only and refuses requests from web pages.

### Software by others

These packages are not part of this repository. The app shows them before it downloads anything, takes them from
their authors, and stops if a checksum does not match.

| Package | Purpose | Licence |
|---|---|---|
| [SlopBro](https://github.com/throwaway96/slopbro) 0.1.0 by throwaway96 | Opens the TV | AGPL-3.0 |
| [Homebrew Channel](https://github.com/webosbrew/webos-homebrew-channel) 0.7.3 by webosbrew | Keeps it open, starts Offpixel. Downloaded by the TV | MIT |
| [Earth, Moon and Sun](docs/personal.md#wallpapers), made from NASA footage | Video wallpapers, optional | Public domain |
| [Python](https://github.com/astral-sh/python-build-standalone) 3.13 | Runs SlopBro on Macs without Python | PSF-2.0 |

Offpixel stands on the work of these people. If it is useful to you, consider supporting them.

## Updates

When the app opens, it looks at two things: whether there is a newer release here, and which version is on your TV.

1. If there is a newer release, **Get version ...** appears at the top. One click downloads it, checks that it is signed by
   the same developer and notarized by Apple, and starts it.
2. If your TV has an older version than the app, the button says **Update**. That takes a few seconds and keeps your
   settings.

You can also update on the TV, without the Mac: Settings, System, **Software Update**. The TV downloads the new version from
the release page, checks its signature and restarts Offpixel. If the new version does not come up, the one before returns.

Nothing is installed without your click.

## Going back

Open the app and choose **Remove from TV**. The TV restarts with LG's software and starts
with live TV or the last input; the Home key opens LG's home screen again. The Homebrew Channel stays until you
remove it in its own settings. If the TV ever starts without a usable screen, see [docs/recovery.md](docs/recovery.md).

## Good to know

- **Do this with your own TV only.** Changing the software may cost you the warranty.
- **LG updates remove root.** The installer blocks them unless you uncheck that box. Without them you also miss LG's
  security fixes, so keep the TV in a network you trust.
- **Do not install LG's Developer Mode app** on a rooted TV. It can delete homebrew at the next start.
- **Rooting carries a risk.** Everything here avoids the system partition, and the test TV survived a lot, but nobody can
  promise that yours will.

## Make it yours

After the installation you have SSH access to your TV, with a key that only your Mac holds:

```sh
ssh -i ~/Library/Application\ Support/Offpixel/id_ed25519 root@<tv>
```

Change the code, by hand or with a coding agent, and put it on the TV in seconds:

```sh
tv/deploy.sh <tv> ~/Library/Application\ Support/Offpixel/id_ed25519
```

Tiles, videos, the startup logo and even the control service can be replaced without touching the code, see
[docs/personal.md](docs/personal.md). Be careful with commands you do not understand: root can break a TV, no matter who
typed them. [docs/recovery.md](docs/recovery.md) is worth reading first.

You may pass on your own version under the terms of the [licence](LICENSE). Please give it a name of its own, so that nobody
mistakes it for this one.

## Build it yourself

```sh
git clone https://github.com/nicolaswehmeyer/offpixel && cd offpixel
cargo test
build/package.sh      # what runs on the TV
build/app.sh          # the Mac app
```

[docs/building.md](docs/building.md) lists what you need, [CONTRIBUTING.md](CONTRIBUTING.md) how to help.

| Folder | Content |
|---|---|
| `crates/offpixel-ui` | The home screen: SDL2 and OpenGL ES, tiles, menu, settings, screensaver |
| `crates/offpixeld` | The daemon behind it: starts apps, plays video, handles the Home key |
| `crates/offpixel-control` | The control service behind the settings menu |
| `crates/offpixel-install`, `crates/offpixel-ssap` | Finding the TV and installing, LG's network protocol |
| `crates/offpixel-json` | A small JSON parser |
| `app` | The Mac app, a Tauri window around `offpixel-install` |
| `tv` | Boot hooks, installation and removal on the TV |
| `docs` | How things work, and what was learned the hard way |

## Legal

**Offpixel is a private hobby project. It is not commercial: nobody earns anything with it, and there is no support to rely on.
You use it at your own risk.** Please read the [disclaimer](DISCLAIMER.md) before you change your TV.

Offpixel is licensed under [Apache-2.0](LICENSE). Its interface font is Hanken Grotesk, under the SIL Open Font License.

This project is not affiliated with or endorsed by LG Electronics. LG, webOS and all app names and logos belong to
their owners; the logos in the pictures are drawn from the apps installed on the TV and are not part of this repository.
Offpixel contains no LG software and no firmware. It does not touch copy protection, and streaming apps run
unchanged. Whether you may root a device you own depends on where you live. Please check before you do.
