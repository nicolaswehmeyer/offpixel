# Remote screen

A tile that shows what another computer in the home network sends, and passes the remote control on. Meant for things a TV is too weak for:
the computer draws, the TV plays a video. Enter the address under Settings, Home Screen, **Remote Screen**.

The computer answers plain HTTP, always with JSON:

| Request | Answer |
|---|---|
| `GET /` | `{"name": "..."}`, the name on the tile |
| `GET /tile.png` `/logo.png` | optional: the picture of the tile, 25:14, and the logo alone on a transparent ground |
| `GET /open` | `{"stream": "http://....mp4"}`, H.264 and AAC in small fragments of an MP4 that never ends; with `"direct": true` if it can do what is described below |
| `GET /key?k=` `up` `down` `left` `right` `ok` `back` | `{"ok": true}`, or `{"closed": true}` when there is nothing left to go back to |
| `GET /close` | anything |

Home always closes it. The computer should stop by itself when nobody is connected to the stream any more.

## The direct way

The media player of webOS always stays most of a second behind (measured on an OLED C1: 0.7 to 1 s from a key to the changed picture). So on
webOS 5 and later `offpixel-decoder` takes the pictures from the network and hands each one to the hardware decoder at once. The TV asks
for the address of the stream with `Connection: Upgrade` and `Upgrade: offpixel-direct`. After `101 Switching Protocols` the computer sends
one packet after the other:

| Bytes | |
|---|---|
| 4 | length of the data, big endian |
| 1 | `1` one picture, H.264 Annex B, 1920x1080, whole pictures with SPS and PPS; `2` sound, S16LE, 48 kHz, stereo; `0` goodbye |
| 8 | time in microseconds, big endian, one clock for both |
| n | data |

It has to begin with a whole picture and to send sound without a break, even if it is silent. In the other direction come lines of text:
`key up`, and what the pointer of the Magic Remote does, `point 960 540` and `click 960 540`, on a screen of 1920x1080.

Measured the same way: the changed picture is there in under 0.2 s, and the decoder never holds more than two pictures. Without the direct
way the stream is played like [cameras](video-and-display.md#cameras), and only the keys are passed on.

The decoder needs a role on the system bus. The daemon writes it to `/var/luna-service2` the first time a screen is opened
(`crates/offpixeld/src/decoder.rs`); `uninstall.sh` removes it.
