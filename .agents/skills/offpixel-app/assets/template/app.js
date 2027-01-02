// Plain JavaScript for webOS 6 (Chromium 79): no `?.`, no `??`. A build step that targets `chrome79` lifts that limit.
'use strict';

// Errors on the screen: whoever looks at a picture of the TV sees them too.
function problem(text) {
  var box = document.getElementById('problem');
  box.hidden = false;
  box.textContent += text + '\n';
}
window.addEventListener('error', function (e) { problem(e.message + ' (' + e.filename + ':' + e.lineno + ')'); });
window.addEventListener('unhandledrejection', function (e) { problem('Promise: ' + e.reason); });

var KEY = { LEFT: 37, UP: 38, RIGHT: 39, DOWN: 40, OK: 13, BACK: 461 };
var status = document.getElementById('status');

var cards = [
  { title: 'First', text: 'Press OK', open: function () { status.textContent = 'You opened the first card.'; } },
  { title: 'Time', text: 'What the TV thinks', open: function () { status.textContent = new Date().toLocaleString(); } },
  { title: 'Close', text: 'Back to the home screen', open: leave }
];

cards.forEach(function (card) {
  var button = document.createElement('button');
  button.className = 'card';
  button.textContent = card.title;
  var small = document.createElement('small');
  small.textContent = card.text;
  button.appendChild(small);
  button.addEventListener('click', card.open);
  // The pointer of the Magic Remote moves the same focus as the arrows.
  button.addEventListener('mouseenter', function () { button.focus(); });
  document.getElementById('cards').appendChild(button);
});

/** The next element in this direction: the closest one, counting sideways distance more than distance ahead. */
function move(dx, dy) {
  var all = Array.prototype.slice.call(document.querySelectorAll('button'));
  var from = document.activeElement;
  if (all.indexOf(from) < 0) { all[0].focus(); return; }
  var a = from.getBoundingClientRect();
  var best = null;
  all.forEach(function (el) {
    var b = el.getBoundingClientRect();
    var x = (b.left + b.width / 2) - (a.left + a.width / 2);
    var y = (b.top + b.height / 2) - (a.top + a.height / 2);
    var ahead = x * dx + y * dy;
    var aside = Math.abs(x * dy) + Math.abs(y * dx);
    if (el !== from && ahead > 1 && (!best || ahead + 3 * aside < best.far)) best = { el: el, far: ahead + 3 * aside };
  });
  if (best) best.el.focus();
}

document.addEventListener('keydown', function (e) {
  switch (e.keyCode) {
    case KEY.LEFT: move(-1, 0); break;
    case KEY.RIGHT: move(1, 0); break;
    case KEY.UP: move(0, -1); break;
    case KEY.DOWN: move(0, 1); break;
    case KEY.BACK: leave(); break;
    default: return; // OK clicks the button by itself
  }
  e.preventDefault();
});

/** One level up inside the app, or out of it. */
function leave() {
  var webos = window.webOSSystem || window.PalmSystem;
  if (webos && webos.platformBack) webos.platformBack();
  else window.close();
}

// How the app was started. Somebody who says "search for jazz in Hello" ends up here, see `inAppVoiceIntent`.
function started(e) {
  var detail = (e && e.detail) || {};
  if (detail.intentParam) status.textContent = 'You are looking for: ' + detail.intentParam;
}
document.addEventListener('webOSLaunch', started, true);
document.addEventListener('webOSRelaunch', started, true);

// Nobody is watching: stop timers, sound and network.
document.addEventListener('visibilitychange', function () {
  if (!document.hidden) move(0, 0);
});

document.querySelector('button').focus();
