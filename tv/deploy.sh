#!/bin/sh
# For development: build, copy to a rooted TV and swap the running installation.
#
# usage: tv/deploy.sh <tv-host> [ssh-key]
set -e
cd "$(dirname "$0")/.."
HOST="$1"; KEY="$2"
[ -n "$HOST" ] || { echo "usage: $0 <tv-host> [ssh-key]" >&2; exit 1; }
OPTS="-o BatchMode=yes -o ConnectTimeout=8 ${KEY:+-i $KEY -o IdentitiesOnly=yes} $OXO_SSH_OPTS"
build/package.sh
ssh $OPTS "root@$HOST" "cd /tmp && rm -rf oxolight && tar xzf - && sh oxolight/install.sh --restart; rm -rf /tmp/oxolight" < dist/oxolight-tv.tar.gz
