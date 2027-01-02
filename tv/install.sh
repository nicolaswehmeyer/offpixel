#!/bin/sh
# Installs or updates Offpixel. Runs on the TV, as root.
#
#   install.sh             install, active after the next restart
#   install.sh --restart   swap a running installation without restarting the TV
#   install.sh --update    the same, and go back to the version before if the new one does not come up
#   install.sh --setup     the app is in place already (installed from the Homebrew Channel); add the rest and start it
#
# Writes to two folders only, its own app and /var/lib/webosbrew. No system partition is touched.
set -e
cd "$(dirname "$0")"

APPS=/media/developer/apps/usr/palm/applications
APP=$APPS/org.webosbrew.offpixel
BREW=/var/lib/webosbrew
BASE=$BREW/offpixel
VOICE=$APP.voice
CHOOSER=org.webosbrew.homechooser

fail() { echo "error: $*" >&2; exit 1; }

[ "$(id -u)" = 0 ] || fail "needs root"
[ -d "$BREW" ] || fail "Homebrew Channel is missing"
[ -d "$APPS" ] || fail "no folder for homebrew apps"
grep -q SDL_webOSCreateExportedWindow /usr/lib/libSDL2-2.0.so.0 2>/dev/null || fail "this webOS version is too old"
case "$(uname -m)" in
    aarch64) arch=aarch64 ;;
    armv7*) arch=armv7 ;;
    *) fail "unknown processor $(uname -m)" ;;
esac
[ "$(df -k "$APPS" | awk 'END { print $(NF-2) }')" -gt 12288 ] || fail "less than 12 MB of free space"

mkdir -p "$APP" "$BASE" "$BREW/init.d"

# A running program has to be replaced by a new file, not overwritten.
put() { cp "$1" "$2.new"; chmod "$3" "$2.new"; mv "$2.new" "$2"; }

copy_app() {
    rm -rf "$APP/assets.new"; cp -R app/assets "$APP/assets.new"
    # Pictures and fonts the user has put there stay.
    for own in tiles fonts/local; do
        [ -d "$APP/assets/$own" ] && [ ! -d "$APP/assets.new/$own" ] && mv "$APP/assets/$own" "$APP/assets.new/$own"
    done
    [ -f "$APP/assets/start.png" ] && mv "$APP/assets/start.png" "$APP/assets.new/"
    rm -rf "$APP/assets"; mv "$APP/assets.new" "$APP/assets"
    put app/appinfo.json "$APP/appinfo.json" 644
    put app/icon.png "$APP/icon.png" 644
    put app/offpixel-ui "$APP/offpixel-ui" 755
    # What --setup needs, so that the app can repair itself.
    rm -rf "$APP/system"; mkdir "$APP/system"
    cp -R bin init.d voice install.sh uninstall.sh "$APP/system/"
    chown -R root:root "$APP/assets" "$APP/system" "$APP/offpixel-ui" "$APP/appinfo.json" "$APP/icon.png"
}

# What is seen of voice control is the same program under another id. Hard links, so that it takes no space; the app manager
# finds it at the next restart.
copy_voice() {
    rm -rf "$VOICE"; mkdir -p "$VOICE/assets/fonts"
    ln "$APP/offpixel-ui" "$APP/icon.png" "$VOICE/"
    ln "$APP/assets/fonts/icons.ttf" "$VOICE/assets/fonts/"
    for set in open local; do
        mkdir "$VOICE/assets/fonts/$set"
        for f in "$APP/assets/fonts/$set"/*; do
            if [ -f "$f" ]; then ln "$f" "$VOICE/assets/fonts/$set/"; fi
        done
    done
    cp voice/appinfo.json "$VOICE/"
    chmod -R a+rX "$VOICE"
}

put "bin/offpixeld.$arch" "$BASE/offpixeld" 755
put bin/offpixel-decoder "$BASE/offpixel-decoder" 755
put "bin/offpixel-voice.$arch" "$BASE/offpixel-voice" 755
[ ! -f "bin/offpixel-voice-fast.$arch" ] || put "bin/offpixel-voice-fast.$arch" "$BASE/offpixel-voice-fast" 755
put uninstall.sh "$BASE/uninstall.sh" 755
[ "$1" = --setup ] || copy_app
copy_voice
chmod -R a+rX "$APP"
# The home screen runs without rights of its own and keeps a small cache here.
chmod 777 "$APP"
# The first time: start with Offpixel instead of live TV or the last input. The user can change that in Settings, Home
# screen. webOS is told to start with its own home, because Offpixel takes that place (docs/home-screen.md).
if [ ! -f "$BASE/service.json" ] && [ ! -f "$BASE/external-service" ]; then
    echo '{"bootHome":true}' > "$BASE/service.json"
    HOME_APP=com.webos.app.home
    [ -f /var/lib/eim/lastinput ] && printf '{"type":"","appId":"%s","physicalLastSourceId":"","physicalLastSourceAppId":"%s"}' \
        $HOME_APP $HOME_APP > /var/lib/eim/lastinput
fi
for hook in init.d/*; do put "$hook" "$BREW/$hook" 755; done
sync

start_daemon() {
    for p in $(pidof offpixeld); do kill -9 "$p"; done
    sleep 1
    umount /usr/bin/com.webos.app.home 2>/dev/null || true # it still shows the old program
    "$BREW/init.d/offpixel-home"
    "$BREW/init.d/offpixel"
}

restart() {
    for p in $(pidof offpixeld) $(pidof offpixel-ui); do kill -9 "$p"; done
    start_daemon
}

# The home screen has to be up and stay the same process for 15 seconds, within a minute and a half.
comes_up() {
    waited=0; steady=0; seen=
    while [ $waited -lt 90 ]; do
        sleep 1; waited=$((waited + 1))
        now=$(pidof offpixel-ui || true)
        if [ -n "$now" ] && [ "$now" = "$seen" ] && pidof offpixeld >/dev/null; then steady=$((steady + 1)); else steady=0; fi
        [ $steady -ge 15 ] && return 0
        seen=$now
    done
    return 1
}

# Who opens Offpixel on the Home key: `chooser` if the user has Home Chooser (which then asks), `own` where our hook
# works, `none` where the user still has to install Home Chooser.
home_key() {
    if [ -d "$APPS/$CHOOSER" ]; then
        echo chooser
        grep -qx org.webosbrew.offpixel "$BREW/homechooser/home" 2>/dev/null ||
            luna-send -n 1 -w 5000 luna://com.webos.applicationManager/launch \
                "{\"id\":\"$CHOOSER\",\"params\":{\"request\":\"org.webosbrew.offpixel\"}}" >/dev/null 2>&1
    elif grep -q " /usr/bin/com.webos.app.home " /proc/mounts; then
        echo own
    else
        echo none
    fi
}

# The package is kept, so that the next update can come back to it.
keep() { rm -rf "$BASE/package.new"; cp -R . "$BASE/package.new"; rm -rf "$BASE/package"; mv "$BASE/package.new" "$BASE/package"; sync; }

version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$APP/appinfo.json")
case "$1" in
    --setup) start_daemon; echo "home $(home_key)" ;;
    --restart) restart; keep ;;
    --update)
        # Read by the new daemon as soon as the new home screen has connected.
        echo "done $version" > /tmp/offpixel-update.result
        restart
        if comes_up || [ ! -f "$BASE/package/install.sh" ]; then
            keep
        else
            echo "failed $version" > /tmp/offpixel-update.result
            sh "$BASE/package/install.sh" --back
            rm -rf /tmp/offpixel-update
            fail "version $version did not start, the one before is back"
        fi
        rm -rf /tmp/offpixel-update ;;
    --back) restart ;;
    *) keep ;;
esac
echo "installed $version"
