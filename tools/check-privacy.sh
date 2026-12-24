#!/bin/sh
# Fails if tracked or staged files, commit identities or release binaries contain personal data.
# Extra terms (names, project names) can be listed one per line in the untracked private/denylist.txt.
cd "$(git rev-parse --show-toplevel)" || exit 2
bad=0
report() { [ -z "$2" ] || { printf '%s:\n%s\n' "$1" "$2" >&2; bad=1; }; }

# All four parts: "10.3.1" is a webOS version.
ip='(10\.[0-9]{1,3}|192\.168|172\.(1[6-9]|2[0-9]|3[01]))(\.[0-9]{1,3}){2}'
generic="$ip|([0-9a-f]{2}:){5}[0-9a-f]{2}|/(Users|home)/[a-z0-9._-]+/\.?(Dev|Doc|Desk|Lib|ssh|src|proj)|BEGIN [A-Z ]*PRIVATE KEY|[a-z0-9._%+-]+@(gmail|icloud|me|outlook|hotmail|gmx|web|yahoo)\.[a-z]+"
# /home/root is the TV's own, the same on every device. 192.168.0.20 is the example in the guide for backgrounds.
report "Personal data in files" "$(git grep --cached -nIiE "$generic" -- ':!tools/check-privacy.sh' | grep -v -e '/home/root/' -e '192\.168\.0\.20[^0-9]')"

deny=private/denylist.txt
if [ -s "$deny" ]; then
  report "Denylisted term in files" "$(git grep --cached -nIiF -f "$deny")"
  report "Denylisted term in commits" "$(git log --branches --tags --format='%h %an %ae %cn %ce %s %b' | grep -iFf "$deny")"
  report "Denylisted term in the next commit's author" "$(git var GIT_AUTHOR_IDENT | grep -iFf "$deny")"
  for f in target/*/release/offpixel*; do
    case "$f" in *.d) continue ;; esac
    [ -f "$f" ] && report "Denylisted term in $f" "$(strings "$f" | grep -iFf "$deny" | head -5)"
  done
fi
[ "$bad" = 0 ] && echo "privacy check ok"
exit "$bad"
