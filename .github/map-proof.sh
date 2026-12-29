#!/usr/bin/env bash
# Temporary (map-proof.yml): opens the bundle at the map, pictures it, quits it.
set -uo pipefail
APP="$PWD/build/desktop/Takt.app"; BIN="$APP/Contents/MacOS/Takt"
DATA="$HOME/Library/Application Support/Takt"; mkdir -p shots; failed=0
system_profiler SPHardwareDataType SPDisplaysDataType | grep -E "Chip|Processor Name|Metal|Chipset|Resolution"
TAKT_DESKTOP_SMOKE=1 "$BIN" | cut -c1-200; ls "$DATA"
pref() { python3 - "$DATA/desktop.json" "$1" <<'PY'
import json,sys
p,style=sys.argv[1:];d=json.load(open(p));d["view_mode"]="map";d["map_style"]=style;d["plugins"]["places"]=True;json.dump(d,open(p,"w"))
PY
}
place() { sqlite3 "$DATA/priority.sqlite" "INSERT INTO preferences VALUES('places.place.$1','{\"name\":\"$2\",\"latitude\":$3,\"longitude\":$4}',datetime('now'))"; }
place a "Trafalgar Square" 51.50806 -0.12806; place b "Tower Bridge" 51.5055 -0.0754; place c "Kings Cross" 51.5308 -0.1238
for arch in "$@"; do for style in liberty dark; do
  pref "$style"
  arch "-$arch" "$BIN" >"shots/$arch-$style.log" 2>&1 & pid=$!
  sleep 20; screencapture -x "shots/$arch-$style.png"
  osascript -e 'tell application id "uk.co.maybeitssoftware.takt" to quit'
  for i in $(seq 50); do kill -0 $pid 2>/dev/null || break; sleep .1; done
  kill -0 $pid 2>/dev/null && { echo "still running"; sample $pid 2 | head -60; kill -9 $pid; }
  wait $pid; code=$?; echo "$arch $style: exit $code after ${i} tenths"; [[ $code -eq 0 ]] || failed=1
done
# Quit in the middle of drawing.
rm -f "$HOME/Library/Caches/uk.co.maybeitssoftware.takt/map.db"*
for wait in 1.5 2 2.5 3 4; do
  arch "-$arch" "$BIN" >/dev/null 2>&1 & pid=$!; sleep $wait
  osascript -e 'tell application id "uk.co.maybeitssoftware.takt" to quit'; wait $pid; code=$?
  echo "$arch quit at ${wait}s: exit $code"; [[ $code -eq 0 ]] || failed=1
done; done
TAKT_DESKTOP_SMOKE=1 TAKT_DESKTOP_SMOKE_SETTINGS_PAGE=Places TAKT_DESKTOP_SMOKE_SHOT="$PWD/shots/settings.png" "$BIN" | cut -c1-300
ls -la "$HOME/Library/Caches/uk.co.maybeitssoftware.takt" shots; ls "$HOME/Library/Logs/DiagnosticReports" 2>/dev/null | grep -i takt && failed=1
exit $failed
