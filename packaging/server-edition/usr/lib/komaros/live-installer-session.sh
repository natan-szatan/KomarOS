#!/bin/sh
# Minimal X session for the Calamares installer on the live ISO. Only openbox
# and Calamares run; no desktop environment is installed in the target.
set -u
xsetroot -solid '#0b0f12' 2>/dev/null || true
openbox >/tmp/openbox.log 2>&1 &
sleep 1
exec calamares --debug
