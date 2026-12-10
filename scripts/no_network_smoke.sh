#!/usr/bin/env bash
# macOS/Linux: start the built app, watch for 20 s, and fail if it or any
# child process (web view helpers, FFmpeg) holds an internet socket.
#   scripts/no_network_smoke.sh /path/to/Framelark.app/Contents/MacOS/framelark
set -uo pipefail
APP="${1:?path to app executable}"
"$APP" &
PID=$!
trap 'kill $PID 2>/dev/null' EXIT
bad=0
for _ in $(seq 1 20); do
  sleep 1
  kill -0 $PID 2>/dev/null || { echo "app exited early"; exit 1; }
  PIDS="$PID $(pgrep -P $PID | tr '\n' ' ')"
  # On macOS the web view runs in WebKit XPC services started for the app.
  if [ "$(uname)" = Darwin ]; then PIDS="$PIDS $(pgrep -f 'com.apple.WebKit' | tr '\n' ' ')"; fi
  for p in $PIDS; do
    out="$(lsof -nP -a -p "$p" -i 2>/dev/null | tail -n +2 | grep -v -E '127\.0\.0\.1|\[::1\]|localhost' || true)"
    if [ -n "$out" ]; then echo "network socket in pid $p:"; echo "$out"; bad=1; fi
  done
done
if [ $bad = 0 ]; then echo "no network sockets in 20 s"; else exit 1; fi
