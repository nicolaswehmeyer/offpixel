# LG's services

What can be switched off under Settings, Homebrew, and what it brings. Measured on an OLED C1 with webOS 6.5.3, 270 s after
a restart, home screen with video:

| | everything on | cloud, AI, sharing and camera off |
|---|---|---|
| memory of all processes (PSS) | 632 MB | 511 MB |
| MemAvailable | 908 MB | 1026 MB |

Everything is on until the user switches it off. `tv/init.d/lean` explains the groups. It starts 25 s after the home screen, writes
nothing to the system partition, and is undone by a reboot without the hook.

Findings worth keeping:
- **Never stop `legacy-broadcast` or `utp`**, even without a single TV channel: the HDMI inputs run through them
  and stay black. Starting them again does not help; only a reboot does.
- `systemctl unmask --runtime` does not exist on this systemd. Remove the link in `/run/systemd/system`.
- Units in `/etc/systemd/system` outrank a runtime mask, and the service hub starts binaries on demand. For
  those the file itself is covered with a bind mount.
- `nn-proxy` keeps about 5 % of a core busy even with every AI option off.
- `iconnectivity` crashes in its own clean-up when asked to end, and files a report. It is killed outright.
- Never offered: AirPlay (its hidden web page holds about 33 MB), voice, USB playback and app updates.
