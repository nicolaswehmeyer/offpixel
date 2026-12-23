# Video plane, picture control and settings

Findings from an OLED C1 with webOS 6.5.3. All values were read back from the TV.

## Video below the UI
- LG's SDL2 exports `SDL_webOSCreateExportedWindow(0)`: an id (`_Window_Id_N`) that binds the hardware video
  plane to our window. The GL surface needs an alpha channel (`SDL_GL_ALPHA_SIZE 8`); cleared to
  transparent, the video shows through.
- Playback is `luna://com.webos.media/load` with `appId` and that `windowId`. The jailed app may not call it,
  so `offpixeld` does and relays `ready`, `time`, `end` and `error` over `/tmp/offpixel.sock`.
- After `load` the first frame already stands on the plane; `play` starts from it. Load to motion: ~0.6 s.
- There is one 4K plane. The dissolve is therefore a still of the next clip's first frame faded in over the
  running clip, with the clip loading underneath (see `wall.rs`).
- A clip loaded before the app has the foreground is suspended at once: wait for `fg`.
- Sessions of a killed daemon stay loaded forever; the daemon unloads leftovers when it starts.
- A cold file on the server can take longer than the TV waits, so the next clip is touched 30 s ahead.
- `loadCompleted` does not mean visible. After a cold start the plane stayed black for most of a second longer,
  so the still only fades once the clip's clock moves.

## Coming back from an app
A `launch` of the running native app makes SAM kill and restart it (~2.3 s). Raising our own window
(`SDL_RaiseWindow` and re-entering fullscreen) takes ~0.8 s and keeps the process. The daemon only launches
when the UI is gone or did not come forward within 1.2 s.

A window only comes forward once it has content. The UI stops drawing while an app covers it, so a UI that was started behind an
app has to draw anyway until it has been in front once. Otherwise it waits for the screen and the screen waits for it.

## Loading screens
The grey picture with a spinner came from webOS: on every launch the compositor covers the screen with the
app's `splashBackground`, or `splash_default_2k.png`, which has the spinner painted into it. `launch` accepts
`"noSplash": true, "spinner": false`; the screen then keeps showing us until the app has drawn. We use that
for every app and for ourselves (also in `tv/app/appinfo.json`), and bridge the time with one movement: the
tile glides to the centre while the rest goes dark, and rests there. Back or Home on the way closes the app
again. After 15 s without an app the home screen returns with a message.

## Brightness
- `pqcontroller/getInfo {"key":"backlight"}` returns the real panel drive.
- With `energySaving` off the slider is that value, 1:1, from 0 to 100, also on the home screen.
- With `energySaving` on `auto` a slider at 80 drives the panel at 38, whatever is set. The TV puts it back
  to `auto` by itself at power-on. The control service watches it (and `ai_Brightness`, `oledCareMode`) and
  undoes changes the user did not make in our menu.
- `getPanelUsageTime` counts units of ten minutes, not hours.

## Cameras
The same player takes `rtsp://` addresses. By default it collects some five seconds of video before it starts and stays that
far behind. With `transmission.contentsType: LIVE` and a 200 ms buffer the first moving picture comes after 1.5 s
instead of 5.4 s.

## Test patterns
`pqcontroller` holds two HDR tone-mapping tables, `gstTonemapTblHDR` and `gstTonemapTblHDR_Patt`, chosen by a
pattern detector (`usePatternDetect`, `isPattern`), and `VPQ_ENGINE_SetOledTestPatternDetection`. What the
pattern table changes has not been measured. We do not patch it.

## What we leave alone
TPC and GSR (panel protection) stay on. The "maximum" profile only uses user settings: `peakBrightness` high
in SDR, HDR backlight and contrast at 100, dynamic tone mapping on.

## Settings layout
Measured in the tvOS 27.3 simulator at 1920 x 1080: rows of 780 x 66 at x 1060, 80 apart, with half circles at the ends; the focused
row reaches 4 further on each side. Headings between groups take the place of a row. The tile at the left is 540 wide. Labels are
38 px medium, the title is 57 px bold. Tracking is that of the HIG's tvOS tables, baked into the fonts by
`build/fonts/build.py`.
