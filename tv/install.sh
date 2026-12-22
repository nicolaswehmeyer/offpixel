#!/bin/sh
# Installs or updates Oxolight. Runs on the TV, as root, from the unpacked package.
#
#   install.sh             install, active after the next restart
#   install.sh --restart   swap a running installation without restarting the TV
#
# Writes to two folders only, its own app and /var/lib/webosbrew. No system partition is touched.
set -e
cd "$(dirname "$0")"

APP=/media/developer/apps/usr/palm/applications/org.webosbrew.oxolight
BREW=/var/lib/webosbrew
BASE=$BREW/oxolight

fail() { echo "error: $*" >&2; exit 1; }

[ "$(id -u)" = 0 ] || fail "needs root"
[ -d "$BREW" ] || fail "Homebrew Channel is missing"
[ -d "$(dirname "$APP")" ] || fail "no folder for homebrew apps"
grep -q SDL_webOSCreateExportedWindow /usr/lib/libSDL2-2.0.so.0 2>/dev/null || fail "this webOS version is too old"
case "$(uname -m)" in
    aarch64) arch=aarch64 ;;
    armv7*) arch=armv7 ;;
    *) fail "unknown processor $(uname -m)" ;;
esac
[ "$(df -k "$(dirname "$APP")" | awk 'END { print $(NF-2) }')" -gt 8192 ] || fail "less than 8 MB of free space"

mkdir -p "$APP" "$BASE" "$BREW/init.d"

# A running program has to be replaced by a new file, not overwritten.
put() { cp "$1" "$2.new"; chmod "$3" "$2.new"; mv "$2.new" "$2"; }

put "bin/oxo-launchd.$arch" "$BASE/oxo-launchd" 755
put uninstall.sh "$BASE/uninstall.sh" 755
rm -rf "$APP/assets.new"; cp -R app/assets "$APP/assets.new"
# Tile art and videos the user has put there stay.
for own in tiles aerials fonts/local; do
    [ -d "$APP/assets/$own" ] && [ ! -d "$APP/assets.new/$own" ] && mv "$APP/assets/$own" "$APP/assets.new/$own"
done
[ -f "$APP/assets/start.png" ] && mv "$APP/assets/start.png" "$APP/assets.new/"
rm -rf "$APP/assets"; mv "$APP/assets.new" "$APP/assets"
put app/appinfo.json "$APP/appinfo.json" 644
put app/icon.png "$APP/icon.png" 644
put app/oxo-gl "$APP/oxo-gl" 755
chown -R root:root "$APP/assets" "$APP/oxo-gl" "$APP/appinfo.json" "$APP/icon.png"
chmod -R a+rX "$APP"
# The home screen runs without rights of its own and keeps a small cache here.
chmod 777 "$APP"
# The first time: start with Oxolight instead of live TV or the last input. The user can change that in Settings, Home
# screen. webOS is told to start with its own home, because Oxolight takes that place (docs/home-screen.md).
if [ ! -f "$BASE/service.json" ] && [ ! -f "$BASE/external-service" ]; then
    echo '{"bootHome":true}' > "$BASE/service.json"
    HOME_APP=com.webos.app.home
    [ -f /var/lib/eim/lastinput ] && printf '{"type":"","appId":"%s","physicalLastSourceId":"","physicalLastSourceAppId":"%s"}' \
        $HOME_APP $HOME_APP > /var/lib/eim/lastinput
fi
for hook in init.d/*; do put "$hook" "$BREW/$hook" 755; done
sync

if [ "$1" = --restart ]; then
    for p in $(pidof oxo-launchd) $(pidof oxo-gl); do kill -9 "$p"; done
    sleep 1
    umount /usr/bin/com.webos.app.home 2>/dev/null || true # it still shows the old program
    "$BREW/init.d/oxohome"
    "$BREW/init.d/oxolight"
fi
echo "installed $(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' app/appinfo.json)"
