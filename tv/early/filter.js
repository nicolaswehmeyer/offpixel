/* Offpixel's early start, step 1 of 2 (docs/home-screen.md, "Early start").
 *
 * LG's window manager loads the files in its list of key filters within seconds of a cold start, long before the
 * Homebrew hooks run. While the TV starts, this one asks for `start.sh`, and that is all it does: keys pass untouched.
 *
 * The idea, and the way into the filter list, come from Luma (https://github.com/ecklf/lg-luma), MIT License,
 * Copyright (c) 2026 Luma contributors. The full notice is in LICENSES/luma-MIT.txt.
 *
 * ES5, for LG's QML engine.
 */
var offpixelStarting = false;
var offpixelAsked = 0;

function offpixelAsk() {
  if (!offpixelStarting || offpixelAsked >= 20) return;
  offpixelAsked++;
  // Nobody answers. The call reaches the script only once webOS has read our service file, so keep asking for a
  // while; the script itself sees to it that it works only once.
  genericTimer.set(1500, offpixelAsk);
  lunaCall.send('com.webos.service.offpixelearly', '/start', '{}', function () {});
}

function init() {
  try {
    lunaCall.subscribe(
      'com.webos.bootManager',
      '/getBootStatus',
      '{}',
      function (payload) {
        try {
          var r = typeof payload === 'string' ? JSON.parse(payload) : payload;
          if (!r || !r.returnValue || !r.signals) return;
          var before = offpixelStarting;
          offpixelStarting = !r.signals['boot-done'];
          if (offpixelStarting && !before) offpixelAsk();
        } catch (error) {
          console.warn('offpixel early start: ' + error);
        }
      },
      true
    );
  } catch (error) {
    console.warn('offpixel early start: ' + error);
  }
}

function offpixelKey() {
  return KeyPolicy.NextPolicy;
}
