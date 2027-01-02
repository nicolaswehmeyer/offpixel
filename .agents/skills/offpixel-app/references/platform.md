# The platform

## Web engine

| webOS | TVs from | Chromium |
|---|---|---|
| 5 | 2020 | 68 |
| 6 | 2021 | 79 |
| 22 | 2022 | 87 |
| 23 | 2023 | 94 |
| 24 | 2024 | 108 |
| 25 | 2025 | 120 |
| 26 | 2026 | 132 |

From [LG's table](https://webostv.developer.lge.com/develop/specifications/web-api-and-web-engine). LG brings newer versions to older TVs, so
ask the TV: `navigator.userAgent`, or Settings, System in Offpixel. `7`, `8`, `9`, `10` and `11` are the internal numbers of 22 to 26.

## Keys

| Key | `keyCode` | |
|---|---|---|
| Left, Up, Right, Down | 37, 38, 39, 40 | |
| OK | 13 | |
| Back | 461 | only with `disableBackHistoryAPI` |
| Play, Pause, Stop | 415, 19, 413 | also sent by Offpixel's voice control |
| Rewind, Fast forward | 412, 417 | the same |
| Red, Green, Yellow, Blue | 403, 404, 405, 406 | not on every remote |

The Magic Remote is a pointer as well: `mousemove`, `mouseenter` and `click` arrive as on a computer. The first arrow key hides the pointer.
`cursorStateChange` on `document` tells about it (`event.detail.visibility`). Do not build anything that only works with the pointer.

## `appinfo.json`

| Key | |
|---|---|
| `id` | small letters, digits, dots, dashes. Choose once: a new id is a new app |
| `version` | three numbers. Raise it for every update |
| `type`, `main` | `web` and the HTML file |
| `title` | the name on the home screen and the name to say |
| `resolution` | `1920x1080` |
| `disableBackHistoryAPI` | `true`, or Back never reaches the app |
| `handlesRelaunch` | leave it out: webOS then brings the app forward by itself when it is started again |
| `visible` | `false` hides it from the home screen |

## Start and end

- `webOSLaunch` on `document`: started, parameters in `event.detail`. `webOSRelaunch`: started again while running.
- `visibilitychange`: `document.hidden` is true as soon as another app is in front. webOS may end a hidden app at any time, so store what matters
  at once (`localStorage` stays when the app is updated).
- The Home key always leads to Offpixel. An app cannot catch it.

## Video and sound

`<video>` plays H.264 and HEVC in MP4, and HLS, up to 4K, in hardware. Only one video with full hardware support runs at a time. For a video with the index at
the end of the file the server has to support partial requests (nginx and Caddy do, Python's `http.server` does not).

## Installing by hand

What the script does, for other languages and tools: an IPK is an `ar` archive of `debian-binary`, `control.tar.gz` and `data.tar.gz` with the app under
`./usr/palm/applications/<id>/`. The `ar` of macOS makes archives webOS finds empty. Copy it to the TV and call

```sh
luna-send -i luna://com.webos.appInstallService/dev/install \
    '{"id":"com.ares.defaultName","ipkUrl":"/tmp/app.ipk","subscribe":true}' </dev/null
```

until `details.state` is `installed`. Apps lie in `/media/developer/apps/usr/palm/applications`.
