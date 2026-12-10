#!/bin/sh
# SaranPod Music. The player runs as a background service, so music continues after you leave.
PAK_DIR="$(CDPATH= cd -- "$(dirname "$0")" && pwd)"
cd "$PAK_DIR" || exit 1
unset SDL_HQ_SCALER SDL_ROTATION SDL_BLITTER_DISABLED
exec ./saranpod-music "$@" > /tmp/saranpod-music.out 2>&1
