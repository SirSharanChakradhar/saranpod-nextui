#!/bin/sh
# SaranPod, started from the Brick's internal memory (installed as /usr/saranpod/boot.sh).
# Called by /usr/trimui/bin/runtrimui.sh. Does NextUI's hardware set-up, then SaranPod.
# Exit 1 (before anything is started) hands over to the normal NextUI start-up from the SD card.
# Off switch: put a file named "saranpod-off" on the SD card.
SP=/usr/saranpod
LOG=/tmp/saranpod-boot.log
exec >>"$LOG" 2>&1
echo "saranpod boot $(cut -d' ' -f1 /proc/uptime)"
[ -x "$SP/SaranPod.pak/saranpod-shell" ] || exit 1

export PLATFORM="tg5040"
export SDCARD_PATH="/mnt/SDCARD"
# NextUI's own files: from the SD card when it's there (so NextUI updates apply), else the internal copy
if [ -x "$SDCARD_PATH/.system/$PLATFORM/bin/keymon.elf" ]; then
	export SYSTEM_PATH="$SDCARD_PATH/.system/$PLATFORM"
else
	export SYSTEM_PATH="$SP/system"
fi
export BIOS_PATH="$SDCARD_PATH/Bios" ROMS_PATH="$SDCARD_PATH/Roms" SAVES_PATH="$SDCARD_PATH/Saves" CHEATS_PATH="$SDCARD_PATH/Cheats"
export CORES_PATH="$SYSTEM_PATH/cores"
export USERDATA_PATH="$SDCARD_PATH/.userdata/$PLATFORM"
export SHARED_USERDATA_PATH="$SDCARD_PATH/.userdata/shared"
export LOGS_PATH="$USERDATA_PATH/logs" HOOKS_PATH="$USERDATA_PATH/.hooks" HOME="$USERDATA_PATH"
export TRIMUI_MODEL="Trimui Brick" DEVICE="brick" IS_NEXT="yes"
mkdir -p "$LOGS_PATH" "$SHARED_USERDATA_PATH/.minui"

# 1. SaranPod's folders live on internal memory; show them at the paths everything already uses
T="$SDCARD_PATH/Tools/$PLATFORM"
for d in "SaranPod.pak" "SaranPod Music.pak" "SSH Server.pak"; do
	mkdir -p "$T/$d" && mount --bind "$SP/$d" "$T/$d"
done
mkdir -p "$USERDATA_PATH/SaranPod" && mount --bind "$SP/data" "$USERDATA_PATH/SaranPod"

# 2. hardware, as NextUI's launch.sh does it
echo 107 > /sys/class/gpio/export; echo -n out > /sys/class/gpio/gpio107/direction; echo -n 1 > /sys/class/gpio/gpio107/value  # VCC-5V
echo 227 > /sys/class/gpio/export; echo -n out > /sys/class/gpio/gpio227/direction; echo -n 0 > /sys/class/gpio/gpio227/value  # rumble off
echo 243 > /sys/class/gpio/export; echo -n in > /sys/class/gpio/gpio243/direction  # DIP switch
syslogd -S
export LD_LIBRARY_PATH="$SYSTEM_PATH/lib:/usr/trimui/lib:$LD_LIBRARY_PATH"
export PATH="$SYSTEM_PATH/bin:/usr/trimui/bin:$PATH"
# LEDs off: no effects, black frame, zero brightness
L=/sys/class/led_anim; for k in l r m lr f1 f2; do echo 0 > $L/effect_$k; done; echo 0 > $L/effect_enable; echo 0 > $L/anim_frames_enable
echo "000000 000000 000000 000000 000000 000000 000000" > $L/frame_hex; echo 0 > $L/max_scale; echo 0 > $L/max_scale_lr; echo 0 > $L/max_scale_f1f2
trimui_inputd &
sh "$SYSTEM_PATH/bin/governor.sh" auto
keymon.elf &
batmon.elf &
rm -f "$USERDATA_PATH/.asoundrc"
audiomon.elf &
bt=$(nextval.elf bluetooth | sed -n 's/.*"bluetooth": \([0-9]*\).*/\1/p')
cp -f "$SYSTEM_PATH/etc/bluetooth/bt_init.sh" /etc/bluetooth/bt_init.sh
if [ "$bt" = "0" ]; then /etc/bluetooth/bt_init.sh stop >/dev/null 2>&1 & else /etc/bluetooth/bt_init.sh start >/dev/null 2>&1 & fi
wifi=$(nextval.elf wifi | sed -n 's/.*"wifi": \([0-9]*\).*/\1/p')
cp -f "$SYSTEM_PATH/etc/wifi/wifi_init.sh" /etc/wifi/wifi_init.sh
if [ "$wifi" = "0" ]; then /etc/wifi/wifi_init.sh stop >/dev/null 2>&1 & else /etc/wifi/wifi_init.sh start >/dev/null 2>&1 & fi

# 3. start-on-boot apps (SSH); without an SD card, SSH directly
if [ -x "$USERDATA_PATH/auto.sh" ]; then "$USERDATA_PATH/auto.sh"; else "$T/SSH Server.pak/bin/on-boot"; fi

# 4. SaranPod, forever. Choosing NextUI (or 3 quick crashes) opens NextUI's menu; leaving it returns here.
NEXT=/tmp/next
cd "$SP"
while :; do
	[ -f /tmp/poweroff ] && { poweroff_next; exit 0; }
	[ -f /tmp/reboot ] && { reboot_next; exit 0; }
	"$SP/home.sh"
	[ -f /tmp/poweroff ] && { poweroff_next; exit 0; }
	[ -f /tmp/reboot ] && { reboot_next; exit 0; }
	command -v nextui.elf >/dev/null || { sleep 2; continue; }   # no NextUI (no SD card): back to SaranPod
	touch /tmp/nextui_exec
	while [ -f /tmp/nextui_exec ]; do
		rm -f "$NEXT"
		nextui.elf > "$LOGS_PATH/nextui.txt" 2>&1
		[ -f /tmp/poweroff ] || [ -f /tmp/reboot ] && break
		[ -f "$NEXT" ] || break
		grep -q "SaranPod.pak" "$NEXT" && break      # picked SaranPod in NextUI
		sh "$SYSTEM_PATH/bin/governor.sh" performance
		CMD=$(cat "$NEXT"); rm -f "$NEXT"
		eval "$CMD"
	done
	rm -f "$NEXT" /tmp/nextui_exec
done
