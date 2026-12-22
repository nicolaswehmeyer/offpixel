#!/bin/sh
# For development: build, copy to a rooted TV and swap the running installation.
#
# usage: tv/deploy.sh <tv-host> [ssh-key]
set -e
cd "$(dirname "$0")/.."
HOST="$1"; KEY="$2"
[ -n "$HOST" ] || { echo "usage: $0 <tv-host> [ssh-key]" >&2; exit 1; }
set -- -o BatchMode=yes -o ConnectTimeout=8 $OFFPIXEL_SSH_OPTS
[ -z "$KEY" ] || set -- "$@" -o IdentitiesOnly=yes -i "$KEY"
build/package.sh
ssh "$@" "root@$HOST" "cd /tmp && rm -rf offpixel && tar xzf - && sh offpixel/install.sh --restart; rm -rf /tmp/offpixel" < dist/offpixel-tv.tar.gz
