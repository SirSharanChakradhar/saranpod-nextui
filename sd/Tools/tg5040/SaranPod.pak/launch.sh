#!/bin/sh
# SaranPod theme (home screen). Started at boot by .userdata/tg5040/.hooks/boot.d/50-saranpod-home.sync.sh
PAK_DIR="$(CDPATH= cd -- "$(dirname "$0")" && pwd)"
cd "$PAK_DIR" || exit 1
unset SDL_HQ_SCALER SDL_ROTATION SDL_BLITTER_DISABLED
exec ./saranpod-shell "$@" > /tmp/saranpod-shell.out 2>&1
