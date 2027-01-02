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
- AirPlay, Miracast and Apple Home have their switches under Settings, General, Sharing, next to the name of the TV.
  AirPlay keeps a hidden web page of about 33 MB while it is on.
- LG's AirPlay service keeps a hidden page open, `airplay` in the list of running apps. When the web runtime (`webapp-mgr`)
  restarts, as webOS does itself while it starts, the page is gone and the service does not notice: connections from an
  iPhone time out until the next standby. `offpixeld` looks after every power-on and every restart of the runtime, and restarts the
  service if the page is missing for 15 s.
- Never offered: USB playback and app updates.
- **LG Voice** covers `voiceconductor`, `voiceinput`, `nlpmanager` and `com.webos.service.microphone`, together about 20 MB. Offpixel's own
  [voice control](voice.md) needs it off and switches it by itself.
- The YouTube app on a phone finds the TV through DIAL: a search by multicast (SSDP), answered by `upnpd`, then HTTP on port
  36866. None of the switches here touches it. If the TV answers a search sent from itself but not one from another
  device, the network drops the multicast, for example through IGMP snooping between access points.
- Google Cast cannot be added. Phones and Chrome only connect to receivers with a certificate signed by Google, which LG
  ships from the 2022 models on.

## Measuring

All numbers are from one TV, an OLED C1 with webOS 6.5.3 and 2.6 GB of memory, five minutes after a restart.

Memory is the proportional set size (PSS) of a process plus what it has in swap, read from `/proc/<pid>/smaps`. Shared pages are
divided among the processes that use them, so the numbers can be added up.

| Process | Memory |
|---|---|
| LG's home screen, `com.webos.app.home` | 123.8 MB |
| Offpixel's home screen, `offpixel-ui`, with video background | 11.9 MB |
| Offpixel's daemon and control service together | 0.7 MB |

LG's home screen stays in memory while other apps run, and so does Offpixel. Processor time is the average over 30 seconds from
`/proc/<pid>/stat`. LG's home screen needs next to none either when nobody touches it.
