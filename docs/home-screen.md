# The home screen

How Offpixel takes the place of LG's home screen, and what did not work.

## In LG's place

LG's home, `com.webos.app.home`, is a **native program**: `"type": "native"`, main
`/usr/bin/com.webos.app.home`. The hook `tv/init.d/offpixel-home` covers that file with our daemon's binary
(`offpixeld`) by a bind mount. Nothing on the system partition changes; without the hook the next boot
has LG's home back.

webOS uses this program as its home on versions 6 to 9, so the hook does nothing on others. There, and for everybody who prefers it,
[Home Chooser](https://github.com/webosbrew/home-chooser) gives us the key: `appinfo.json` declares the category `home`, and the user
picks Offpixel. If Home Chooser is installed, the hook stays out of its way and the daemon reads the choice from
`/var/lib/webosbrew/homechooser/home`. When the choice is LG's home, Offpixel no longer comes up by itself. One thing works less
well this way: Home does not close our settings, because webOS does not start the home app again when it is in front already.

## Installed as an app

The IPK holds the app and, in `system/`, everything that needs root. On its first start the app finds no daemon and offers to set
itself up. It then asks the Homebrew Channel to run `system/install.sh --setup` as root.

An update from the Homebrew Channel only replaces the app. The daemon names its version first when the home screen connects; if it
differs, the home screen runs the setup again.

When the app is deleted, nobody tells us. The daemon looks for `appinfo.json` once a second, and after a minute without it runs
`uninstall.sh --now`. If the TV was off meanwhile, the boot hook does the same.

## Who does what

- **Power-on.** webOS starts what it always starts, LG's home included. In a logged cold start on webOS 6.5.3 it was on
  the screen about 16 s after the kernel started and could be used. The hooks ran at about 40 s, ended it and started the
  daemon, which launches Offpixel if nothing else is in front. An app opened from LG's home in between stays in front.
  Waking from standby does not go through this.
- **Restarts in standby.** With Quick Start on, webOS sometimes restarts itself after it was switched off and only then goes to
  sleep. The log then says `PowerOnReason: quickStart`; an ordinary restart says `micomPower`. Seen on webOS 6.5.3 about six
  minutes after switching off. Whoever switches the TV on during that restart gets LG's home first, as after a cold start.
- **Home key.** webOS runs "its" home, which is now our binary. Called under that name it sends one datagram
  to `/tmp/offpixel-home.sock` and exits. The daemon tells the UI, the UI raises its own window. If the UI is
  gone, or not in front within 1.2 s, the daemon launches it. Inside Offpixel the key closes whatever is open.
- **Cameras from outside.** Root programs on the TV can send `camera <id>` to the same socket to show a camera in full,
  and `camera` to close it. If another app is in front, Offpixel comes forward first.
- **Preloading.** webOS also starts its home in the background every few seconds, to have it ready. Those calls carry
  `"reason": "preload"` and are ignored; the hook also takes the home app off LG's preload list. Otherwise Offpixel would
  come forward over the app somebody is using.
- **Safety net.** Screen empty or on the stock home for 6 s while the TV is on: launch Offpixel.
- **Standby.** webOS closes the UI itself when it suspends; the daemon launches it again on wake-up.

Measured on an OLED C1 with webOS 6.5.3: 46 s from power to the home screen after a cold start, about 2 s after
waking from standby, 0.6 to 0.7 s from Netflix, YouTube and HDMI 1 back to the home screen, same process.

## What cannot go, and why

| Part | Why it stays |
|---|---|
| kernel, drivers, `surface-manager` | the only way to the panel; it owns the video planes |
| `sam` | starts apps in their jails; Netflix and the others do not run without it |
| `umediaserver`, `pqcontroller`, `audiod` | hardware video, picture and sound (ARC) |
| `legacy-broadcast`, `utp` | HDMI inputs run through them and stay black without |
| `WebAppMgr` | web apps, among them the page behind AirPlay |
| `tvpowerd`, `eim`, input services | power, inputs, remote |

About 38 s of the cold start are this base; the boot hooks cannot run earlier. LG's own quick start skips it by
suspending instead.

## Early start

Off until switched on under Settings, Home Screen, **Start Early**. Offered on webOS 6 without Home Chooser. It replaces LG's
home before the boot hooks run. The way in was found by [Luma](https://github.com/ecklf/lg-luma):

1. LG's window manager loads the files in the setting `com.webos.surfacemanager.keyFilters` within seconds. We add
   `tv/early/filter.js` at the end. It lets every key pass and calls `com.webos.service.offpixelearly` while the TV starts.
2. The service hub reads `/var/luna-service2` at about 18 s. Our service there is a shell script, `tv/early/start.sh`. It
   puts the bind mount in place, which ends LG's home, and starts the daemon.
3. The daemon waits for `minimal-boot-done` before it launches Offpixel. Asked earlier, the app manager would refuse it until
   the next restart. Luma does not have to wait, because it runs as LG's home itself and not as an app.

Measured on an OLED C1 with webOS 6.5.3 in three restarts: LG's home does not show at all, and Offpixel is there 35 to 37 s after
the kernel has started, instead of 48 to 51 s. No app is in front until then.

What keeps it from doing harm:

- The hooks stay. If anything here fails, they do the same work later.
- The script never removes anything: this early, a missing app may only mean that its partition is not mounted yet.
- It stays out when the Homebrew Channel is in failsafe mode. Two starts in a row that break off switch it off.
- The filter list is LG's and survives restarts. We never write it without having read it, look whether webOS has
  taken it, and take our entry out when the switch goes off or Offpixel is removed. If that fails, a filter that does nothing stays
  behind.

## Dead ends

- **Offpixel as the last input** (`/var/lib/eim/lastinput`), so that `bootd` starts it: `bootd` does so at
  13 s, before sideloaded apps can run. SAM then believes it is running and refuses every later launch; the
  screen stays black until `systemctl restart sam`. The entry has to stay `com.webos.app.home`.
- **A web page as the home app.** Works, but costs a browser process and a restart of the app manager at boot.
- **A setting for the home app.** There is none.
- **Drawing without the GPU.** Windows with plain shared memory (`wl_shm`) are accepted and composited, but never reach the
  panel. Only surfaces drawn with OpenGL ES do. SDL2, which is part of webOS, takes care of the rest of what LG's
  window manager expects of an app.

## Recovery

See [recovery.md](recovery.md).
