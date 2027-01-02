#!/bin/sh
# Removes Offpixel from the TV. Root and the Homebrew Channel stay; the Homebrew Channel removes itself in its own
# settings.
#
#   uninstall.sh            LG's home screen is back after the next restart
#   uninstall.sh --reboot   restart right away
#   uninstall.sh --now      no restart; for when the app was deleted on the TV and the Home key has to work again
APP=/media/developer/apps/usr/palm/applications/org.webosbrew.offpixel
BREW=/var/lib/webosbrew
# The early start has an entry in a list of LG's. The daemon knows how to take it out.
[ -d "$BREW/offpixel-early" ] && "$BREW/offpixel/offpixeld" --early off
# LG's voice comes back, whatever was set.
if [ -f "$BREW/init.d/lean" ]; then
    sed -i 's/"voice": *true/"voice":false/' "$BREW/lean.conf" 2>/dev/null
    sh "$BREW/init.d/lean" voice
fi
rm -f "$BREW/init.d/offpixel" "$BREW/init.d/offpixel-home" "$BREW/init.d/lean" "$BREW/lean.conf"
rm -rf "$APP" "$APP.voice" "$BREW/offpixel" "$BREW/offpixel-voice"
rm -f /var/luna-service2/*/offpixel-decoder.json
# "Home screen at power-on" makes webOS start with its home. Without Offpixel standing in, that ends in a dark
# screen; without the file webOS begins with live TV, as it came from the shop.
LAST=/var/lib/eim/lastinput
grep -q '"com.webos.app.home"' "$LAST" 2>/dev/null && rm -f "$LAST"
sync
echo "removed"
case "$1" in
    --reboot) (sleep 1; reboot) >/dev/null 2>&1 & ;;
    --now)
        umount /usr/bin/com.webos.app.home 2>/dev/null
        umount /etc/palm/webos-preload-manager-conf.json 2>/dev/null && systemctl restart preload-manager
        for p in $(pidof offpixel-ui) $(pidof offpixeld); do kill -9 "$p"; done
        # Without the socket a new installation knows that it has to set itself up.
        rm -f /tmp/offpixel.sock /tmp/offpixel-home.sock /tmp/offpixel-voice.sock ;;
esac
exit 0
