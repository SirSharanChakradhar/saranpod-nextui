#!/bin/sh
# SaranPod, started from the Brick's internal memory (installed as /usr/saranpod/boot.sh).
# Called by /usr/trimui/bin/runtrimui.sh: kernel -> stock services -> this -> SaranPod. No NextUI, no stock menu.
# Exit 1 (before anything is started) hands over to the normal NextUI start-up from the SD card.
# Off switch: put a file named "saranpod-off" on the SD card.
SP=/usr/saranpod
LOG=/tmp/saranpod-boot.log
exec >>"$LOG" 2>&1
echo "saranpod boot $(cut -d' ' -f1 /proc/uptime)"
[ -x "$SP/SaranPod.pak/saranpod-shell" ] || exit 1

export PLATFORM="tg5040"
export SDCARD_PATH="/mnt/SDCARD"
# system helpers (buttons, volume, battery, audio, Wi-Fi/BT set-up): SaranPod's own internal copy
export SYSTEM_PATH="$SP/system"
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

# 3. SSH
"$T/SSH Server.pak/bin/on-boot"

# fonts and icons live on the internal UDISK partition (/mnt/UDISK/saranpod); wait for it (up to 5 s)
n=0; while ! grep -q " /mnt/UDISK " /proc/mounts && [ $n -lt 10 ]; do sleep 0.5; n=$((n + 1)); done

# 4. SaranPod, forever. No other menu: if it ever stops, it is started again.
cd "$SP"
while :; do
	[ -f /tmp/poweroff ] && { poweroff_next; exit 0; }
	[ -f /tmp/reboot ] && { reboot_next; exit 0; }
	rm -f /tmp/saranpod_games /tmp/saranpod_exit /tmp/next
	"$SP/home.sh"
	[ -f /tmp/poweroff ] && { poweroff_next; exit 0; }
	[ -f /tmp/reboot ] && { reboot_next; exit 0; }
	sleep 1
done
