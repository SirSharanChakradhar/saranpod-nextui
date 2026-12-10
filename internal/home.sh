#!/bin/sh
# SaranPod home loop (installed as /usr/saranpod/home.sh, run by boot.sh).
# Returns when NextUI's menu is wanted, on power-off/reboot, or after 3 quick crashes.
# Safe mode: create .userdata/tg5040/SaranPod/disable (or delete this file) to boot straight to NextUI.
PAK="$SDCARD_PATH/Tools/$PLATFORM/SaranPod.pak"  # bind-mounted from /usr/saranpod
DATA="$USERDATA_PATH/SaranPod"
mkdir -p "$DATA"
[ -f "$DATA/disable" ] && exit 0
[ -x "$PAK/saranpod-shell" ] || exit 0

NEXT=/tmp/next
export SARANPOD_HOME=1
fails=0
while :; do
	rm -f "$NEXT" /tmp/saranpod_games
	start=$(cut -d. -f1 /proc/uptime)
	( cd "$PAK" && ./launch.sh )
	code=$?
	[ -f /tmp/poweroff ] || [ -f /tmp/reboot ] && exit 0   # NextUI's loop handles these

	# crash guard: three quick failures in a row -> give up and let NextUI's menu run
	now=$(cut -d. -f1 /proc/uptime)
	if [ "$code" -ne 0 ] && [ $((now - start)) -lt 5 ]; then
		fails=$((fails + 1)); [ $fails -ge 3 ] && exit 0
		continue
	fi
	fails=0

	if [ -f /tmp/saranpod_games ]; then
		# NextUI's own menu for games; leaving it (or picking SaranPod) comes back here
		while :; do
			rm -f "$NEXT"
			nextui.elf > "$LOGS_PATH/nextui.txt" 2>&1
			[ -f /tmp/poweroff ] || [ -f /tmp/reboot ] && exit 0
			[ -f "$NEXT" ] || break
			grep -q "SaranPod.pak" "$NEXT" && break
			sh "$SYSTEM_PATH/bin/governor.sh" performance
			CMD=$(cat "$NEXT"); rm -f "$NEXT"
			eval "$CMD"
		done
		rm -f "$NEXT"
		continue
	fi

	if [ -f "$NEXT" ]; then
		# an app chosen in SaranPod
		sh "$SYSTEM_PATH/bin/governor.sh" performance
		CMD=$(cat "$NEXT"); rm -f "$NEXT"
		eval "$CMD"
		continue
	fi
	# plain exit (Menu held / chose NextUI): fall through to NextUI's menu
	[ -f /tmp/saranpod_exit ] && { rm -f /tmp/saranpod_exit; exit 0; }
done
