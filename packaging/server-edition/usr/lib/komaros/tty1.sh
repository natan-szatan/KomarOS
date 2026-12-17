#!/bin/sh
# TTY1 supervisor: show the KomarOS Server status panel on tty1. Closing the
# panel with q or Ctrl+C hands the terminal to a normal login prompt; logging
# out returns to the panel. A second emergency console is available on tty2
# (Ctrl+Alt+F2).
set -u
export TERM="${TERM:-linux}"
clear 2>/dev/null || true
/usr/bin/python3 /usr/lib/komaros/display.py
rc=$?
stty sane 2>/dev/null || true
clear 2>/dev/null || true
printf 'KomarOS Server: panel zamkniety. Logowanie na tty1.\n'
printf 'Wylogowanie (exit / Ctrl+D) przywraca panel. Konsola awaryjna: Ctrl+Alt+F2.\n\n'
exec /sbin/agetty --noclear tty1 linux
