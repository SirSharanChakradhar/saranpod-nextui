#!/bin/sh
# Saran (the OS) start-up (installed as /usr/saranpod/boot.sh), called by /usr/trimui/bin/runtrimui.sh.
#   kernel -> stock services (Wi-Fi radio, USB/ADB, sound) -> this -> saranpod-sysd + SaranPod
# Only stock firmware tools and SaranPod's own programs are used.
# Exit 1 (before anything is started) hands over to the normal start-up from the SD card.
# Off switch: put a file named "saranpod-off" on the SD card.
SP=/usr/saranpod
LOG=/tmp/saranpod-boot.log
exec >>"$LOG" 2>&1
echo "saranpod boot $(cut -d' ' -f1 /proc/uptime)"
[ -x "$SP/SaranPod.pak/saranpod-shell" ] && [ -x "$SP/bin/saranpod-sysd" ] || exit 1

export PLATFORM="tg5040"
export SDCARD_PATH="/mnt/SDCARD"
export USERDATA_PATH="$SDCARD_PATH/.userdata/$PLATFORM"
export LOGS_PATH="$USERDATA_PATH/logs" HOME="$USERDATA_PATH"
export LD_LIBRARY_PATH="/usr/trimui/lib:$LD_LIBRARY_PATH"
export PATH="$SP/bin:/usr/trimui/bin:$PATH"
mkdir -p "$LOGS_PATH"

# 1. SaranPod's folders live on internal memory; show them at the paths the programs use
T="$SDCARD_PATH/Tools/$PLATFORM"
for d in "SaranPod.pak" "SaranPod Music.pak"; do
	mkdir -p "$T/$d" && mount --bind "$SP/$d" "$T/$d"
done
mkdir -p "$USERDATA_PATH/SaranPod" && mount --bind "$SP/data" "$USERDATA_PATH/SaranPod"

# 2. hardware (5 V rail, LEDs off, CPU policy, sound, backlight, display colour), then the daemon
syslogd -S
trimui_inputd &                       # stock: turns the buttons into a gamepad
saranpod-sysd init
( while :; do saranpod-sysd 2>>"$LOGS_PATH/saranpod-sysd.txt"; sleep 1; done ) &   # keys, side switch, jack, audio output, Wi-Fi/BT
( while :; do saranpod-media 2>>"$LOGS_PATH/saranpod-media.txt"; sleep 1; done ) &   # now playing, one sound at a time

# 3. SSH (saranpod-sshd; if it isn't listening on port 22 within 3 s, the old dropbear from the SD card as a safety net)
( while :; do saranpod-sshd 22; sleep 2; done ) &
n=0; while ! grep -q ":0016 00000000:0000 0A" /proc/net/tcp && [ $n -lt 6 ]; do sleep 0.5; n=$((n + 1)); done
[ -f "$SP/data/ssh-off" ] || grep -q ":0016 00000000:0000 0A" /proc/net/tcp || { echo "saranpod-sshd not up, starting dropbear"; "$T/SSH Server.pak/bin/on-boot"; }

# fonts and icons live on the internal UDISK partition (/mnt/UDISK/saranpod); wait for it (up to 5 s)
n=0; while ! grep -q " /mnt/UDISK " /proc/mounts && [ $n -lt 10 ]; do sleep 0.5; n=$((n + 1)); done

# apps kept on internal memory (/mnt/UDISK/Apps/<name>.pak) show up in Tools like the others
for p in /mnt/UDISK/Apps/*.pak; do
	[ -f "$p/launch.sh" ] || continue
	d="$T/${p##*/}"
	mountpoint -q "$d" || { mkdir -p "$d" && mount --bind "$p" "$d"; }
done

# 4. SaranPod, forever. If it ever stops, it is started again.
cd "$SP"
while :; do
	[ -f /tmp/poweroff ] && exec saranpod-sysd poweroff
	[ -f /tmp/reboot ] && exec saranpod-sysd reboot
	rm -f /tmp/saranpod_games /tmp/saranpod_exit /tmp/next
	"$SP/home.sh"
	[ -f /tmp/poweroff ] && exec saranpod-sysd poweroff
	[ -f /tmp/reboot ] && exec saranpod-sysd reboot
	sleep 1
done
