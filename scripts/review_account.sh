#!/usr/bin/env bash
# Creates (or resets) the App Review account on Takt's own auth server
# (auth.takt) and gives it Takt Sync free. docs/store-listing.md says where
# the password goes.
#
#   TAKT_HOST=user@server scripts/review_account.sh           # new random password
#   REVIEW_PASSWORD='…' TAKT_HOST=… scripts/review_account.sh # a password of your own
#   TAKT_HOST=… scripts/review_account.sh --check             # changes nothing
#
# --check says whether the account exists and has Takt Sync; with
# REVIEW_PASSWORD set it also signs in with it.
#
# Needs SSH access to the server. The work happens there
# (scripts/review_account.py), so no server secret comes to this machine.
# A new password is printed once and stored nowhere; put it in your password
# manager.
set -euo pipefail

usage() { echo "usage: TAKT_HOST=user@server $0 [--check]" >&2; exit 2; }

MODE=set
case "${1:-}" in
  "") ;;
  --check) MODE=check ;;
  *) usage ;;
esac
[ -n "${TAKT_HOST:-}" ] || usage

EMAIL="${REVIEW_EMAIL:-appreview@maybeitssoftware.co.uk}"
PASSWORD="${REVIEW_PASSWORD:-}"
if [ "$MODE" = set ]; then
  [ -n "$PASSWORD" ] || PASSWORD=$(openssl rand -base64 24 | tr -d '/+=' | cut -c1-20)
  if [ "${#PASSWORD}" -lt 8 ]; then echo "The password needs at least 8 characters." >&2; exit 1; fi
fi

# The settings travel on stdin ahead of the program, so the password is never
# in a command line on either machine.
here=$(cd "$(dirname "$0")" && pwd)
{
  REVIEW_EMAIL="$EMAIL" REVIEW_PASSWORD="$PASSWORD" REVIEW_MODE="$MODE" python3 -I -c '
import os
names = ("REVIEW_EMAIL", "REVIEW_PASSWORD", "REVIEW_MODE")
print("import os; os.environ.update(%r)" % {n: os.environ[n] for n in names})'
  cat "$here/review_account.py"
} | ssh "$TAKT_HOST" python3 -

[ "$MODE" = set ] || exit 0

cat <<EOF

  Email:    $EMAIL
  Password: $PASSWORD

Put the email and password in App Store Connect (App Review Information) and
Play Console (App content → App access), noting that Takt works fully without
signing in.
EOF
