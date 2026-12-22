#!/bin/sh
# Removes Offpixel from the TV. After the restart LG's own home screen is back.
# Root and the Homebrew Channel stay; the Homebrew Channel removes itself in its own settings.
APP=/media/developer/apps/usr/palm/applications/org.webosbrew.offpixel
BREW=/var/lib/webosbrew
rm -f "$BREW/init.d/offpixel" "$BREW/init.d/offpixel-home" "$BREW/init.d/lean" "$BREW/lean.conf"
rm -rf "$APP" "$BREW/offpixel"
# "Home screen at power-on" makes webOS start with its home. Without Offpixel standing in, that ends in a dark
# screen; without the file webOS begins with live TV, as it came from the shop.
LAST=/var/lib/eim/lastinput
grep -q '"com.webos.app.home"' "$LAST" 2>/dev/null && rm -f "$LAST"
sync
echo "removed"
[ "$1" = --reboot ] && (sleep 1; reboot) >/dev/null 2>&1 &
exit 0
