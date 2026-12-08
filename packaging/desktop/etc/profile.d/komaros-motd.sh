#!/bin/sh
# KomarOS terminal banner. Every line is measured; nothing is assumed.
if command -v komaros >/dev/null 2>&1; then
    komaros motd 2>/dev/null || true
fi
