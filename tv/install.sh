#!/bin/sh
# Installs or updates Oxolight. Runs on the TV, as root, from the unpacked package.
#
#   install.sh             install, active after the next restart
#   install.sh --restart   swap a running installation without restarting the TV
#   install.sh --update    the same, and go back to the version before if the new one does not come up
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
# Pictures and fonts the user has put there stay.
[ -d "$APP/assets/aerials" ] && [ ! -d "$APP/wallpapers" ] && mv "$APP/assets/aerials" "$APP/wallpapers" # before 0.3.0
for own in tiles fonts/local; do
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

restart() {
    for p in $(pidof oxo-launchd) $(pidof oxo-gl); do kill -9 "$p"; done
    sleep 1
    umount /usr/bin/com.webos.app.home 2>/dev/null || true # it still shows the old program
    "$BREW/init.d/oxohome"
    "$BREW/init.d/oxolight"
}

# The home screen has to be up and stay the same process for 15 seconds, within a minute and a half.
comes_up() {
    waited=0; steady=0; seen=
    while [ $waited -lt 90 ]; do
        sleep 1; waited=$((waited + 1))
        now=$(pidof oxo-gl || true)
        if [ -n "$now" ] && [ "$now" = "$seen" ] && pidof oxo-launchd >/dev/null; then steady=$((steady + 1)); else steady=0; fi
        [ $steady -ge 15 ] && return 0
        seen=$now
    done
    return 1
}

# The package is kept, so that the next update can come back to it.
keep() { rm -rf "$BASE/package.new"; cp -R . "$BASE/package.new"; rm -rf "$BASE/package"; mv "$BASE/package.new" "$BASE/package"; sync; }

version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' app/appinfo.json)
case "$1" in
    --restart) restart; keep ;;
    --update)
        # Read by the new daemon as soon as the new home screen has connected.
        echo "done $version" > /tmp/oxolight-update.result
        restart
        if comes_up || [ ! -f "$BASE/package/install.sh" ]; then
            keep
        else
            echo "failed $version" > /tmp/oxolight-update.result
            sh "$BASE/package/install.sh" --back
            rm -rf /tmp/oxolight-update
            fail "version $version did not start, the one before is back"
        fi
        rm -rf /tmp/oxolight-update ;;
    --back) restart ;;
    *) keep ;;
esac
echo "installed $version"
