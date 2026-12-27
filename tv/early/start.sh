#!/bin/sh
# Offpixel's early start, step 2 of 2 (docs/home-screen.md, "Early start"). webOS's service hub runs this as root when
# filter.js asks for it, about 18 s into a cold start. It puts Offpixel in the place of LG's home and starts the daemon,
# as the boot hooks would do 20 s later. When in doubt it does nothing: the hooks come anyway.
#
# It must never remove anything. This early, a missing app only means that its partition is not there yet.
PATH=/usr/bin:/bin:/usr/sbin:/sbin:$PATH
DIR=/var/lib/webosbrew/offpixel-early
BREW=/var/lib/webosbrew
APPS=/media/developer/apps/usr/palm/applications

# Only while the TV starts.
[ "$(cut -d. -f1 /proc/uptime)" -lt 60 ] || exit 0
# The last start did not get through the hooks. The Homebrew Channel skips them this time, and so do we.
[ -e /var/luna/preferences/webosbrew_failsafe ] && exit 0
[ -f "$APPS/org.webosbrew.offpixel/appinfo.json" ] && [ -x "$BREW/offpixel/offpixeld" ] || exit 0
[ -d "$APPS/org.webosbrew.homechooser" ] && exit 0

# Once per start. filter.js asks several times.
mkdir /tmp/offpixel-early 2>/dev/null || exit 0

# The daemon removes this file when the TV has been up for a while. Still there twice in a row: this start does harm, and
# the daemon switches it off for good.
tried=$(cat "$DIR/tried" 2>/dev/null)
case "$tried" in ''|*[!0-9]*) tried=0 ;; esac
[ "$tried" -lt 2 ] || exit 0
echo $((tried + 1)) > "$DIR/tried"
: > /tmp/offpixel-early/ran
sync

sh "$BREW/init.d/offpixel-home" >/dev/null 2>&1
pidof offpixeld >/dev/null && exit 0
trap '' HUP
setsid "$BREW/offpixel/offpixeld" >/dev/null 2>&1 </dev/null &
exit 0
