#!/bin/sh
# SaranPod for NextUI (TrimUI Brick)
PAK_DIR="$(CDPATH= cd -- "$(dirname "$0")" && pwd)"
cd "$PAK_DIR" || exit 1
unset SDL_HQ_SCALER SDL_ROTATION SDL_BLITTER_DISABLED

# NextUI latches the speaker's hard mute at volume 0; open it for the session
SPK=/sys/class/speaker/mute
SPKOLD="$(cat $SPK 2>/dev/null)"
[ -w "$SPK" ] && echo 0 > $SPK

CPU=/sys/devices/system/cpu/cpu0/cpufreq
GOV="$(cat $CPU/scaling_governor)"; MIN="$(cat $CPU/scaling_min_freq)"; MAX="$(cat $CPU/scaling_max_freq)"
restore() {
  [ -n "$SPKOLD" ] && echo "$SPKOLD" > $SPK
  echo "$GOV" > $CPU/scaling_governor
  echo "$MIN" > $CPU/scaling_min_freq; echo "$MAX" > $CPU/scaling_max_freq
}
trap restore EXIT
./saranpod > /tmp/saranpod.out 2>&1
