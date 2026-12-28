# Remote screen

A tile that shows what another computer in the home network sends, and passes the remote control on. Meant for things a TV is too weak for:
the computer draws, the TV plays a video. Enter the address under Settings, Home Screen, **Remote Screen**.

The computer answers plain HTTP, always with JSON:

| Request | Answer |
|---|---|
| `GET /` | `{"name": "..."}`, the name on the tile |
| `GET /open` | `{"stream": "http://....mp4"}`, H.264 and AAC in small fragments of an MP4 that never ends |
| `GET /key?k=` `up` `down` `left` `right` `ok` `back` | `{"ok": true}`, or `{"closed": true}` when there is nothing left to go back to |
| `GET /close` | anything |

Home always closes it. The computer should stop by itself when nobody is connected to the stream any more. The TV plays it the same way as
[cameras](video-and-display.md#cameras). Measured on an OLED C1: 0.7 to 1 s from a key to the changed picture.
