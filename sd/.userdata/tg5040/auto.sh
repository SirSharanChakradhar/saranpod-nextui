#!/bin/sh
# SaranPod dev hook: runs on every NextUI boot.
D=/mnt/SDCARD/.userdata/tg5040/dev
(
  # one-time recon dump
  if [ ! -f $D/recon.txt ]; then
    {
      echo "== uname"; uname -a
      echo "== libc"; ls -la /lib/libc* /lib/ld-* /usr/lib/libc.so* 2>&1
      echo "== sdl/alsa"; ls -la /usr/lib/libSDL2* /usr/trimui/lib/libSDL2* /usr/lib/libasound* /usr/lib/libEGL* /usr/lib/libGLES* 2>&1
      echo "== busybox"; busybox --list 2>&1 | tr '\n' ' '
      echo; echo "== passwd"; cat /etc/passwd
      echo "== input"; cat /proc/bus/input/devices
      echo "== aplay"; aplay -l 2>&1
      echo "== amixer"; amixer scontrols 2>&1; amixer 2>&1 | head -80
      echo "== fb"; cat /sys/class/graphics/fb0/virtual_size /sys/class/graphics/fb0/bits_per_pixel 2>&1
      echo "== mounts"; cat /proc/mounts
      echo "== mem"; free 2>&1; cat /proc/cpuinfo | grep -m3 -iE 'processor|Hardware|model'
      echo "== env"; env
    } > $D/recon.txt 2>&1
    sync
  fi
  # wait for wifi, then start ssh (key auth only)
  i=0
  while [ $i -lt 120 ]; do
    ip -4 addr show wlan0 2>/dev/null | grep -q 'inet ' && break
    i=$((i+1)); sleep 2
  done
  [ -f $D/hostkey ] || $D/dropbear dropbearkey -t ed25519 -f $D/hostkey >/dev/null 2>&1
  pidof dropbear >/dev/null || $D/dropbear dropbear -r $D/hostkey -D $D -s -g -p 22 -P /tmp/dropbear.pid >> $D/dropbear.log 2>&1
) &
