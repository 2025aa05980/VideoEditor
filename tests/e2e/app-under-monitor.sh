#!/bin/sh
# Launches the app for end-to-end tests with a connection monitor: strace
# records every connect() the app and all its child processes (web view,
# FFmpeg) make. run.mjs fails the suite if any of them is a network socket.
# WebKitWebDriver tells the web view where its automation server is; that
# loopback channel is the test harness itself, so the checker excludes it.
env | grep -i -E "inspector|automation|webdriver" > "$FRAMELARK_E2E_NETLOG.env.$$" || true
exec strace -f -qq -e trace=connect,sendto,sendmsg -e signal=none -o "$FRAMELARK_E2E_NETLOG.$$" "$FRAMELARK_APP" "$@"
