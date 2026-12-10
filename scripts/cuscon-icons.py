#!/usr/bin/env python3
"""Copy Cuscon icons (from your own unpacked Cuscon APK) into SaranPod.pak/res/icons.
Cuscon is a paid icon pack: the icons are NOT in this repo. Usage:
  scripts/cuscon-icons.py ~/Applications/cuscon-linux
"""
import json, os, sys
from PIL import Image

src = os.path.expanduser(sys.argv[1] if len(sys.argv) > 1 else "~/Applications/cuscon-linux")
out = os.path.join(os.path.dirname(__file__), "..", "sd/Tools/tg5040/SaranPod.pak/res/icons")
d = json.load(open(os.path.join(src, "drawables.json")))

MAP = {
    # home menu + dock
    "ui/recent": "clock", "ui/collections": "my_game_collection", "ui/games": "my_games",
    "ui/apps": "galaxy_store", "ui/music": "apple_music", "ui/settings": "settings",
    "ui/restart": "sync", "ui/power": "power_app", "ui/control": "quick_settings",
    # NextUI tool paks (folder name without .pak)
    "app/Aesthetics": "themes", "app/Battery": "accubattery", "app/Bootlogo": "gallery",
    "app/Brick Controller": "gamesir", "app/ClassicPod": "music_android", "app/Clock": "clock",
    "app/Developer": "dev_tools", "app/Files": "my_files", "app/Fontleroy": "font_manager",
    "app/Gallery": "google_photos", "app/Game Tracker": "game_center", "app/Immich Sync": "immich",
    "app/Input": "bluetooth_keyboard_and_mouse", "app/LED'oh!": "flashdim", "app/LedControl": "flashdim",
    "app/Media Player": "vlc", "app/MeshClient": "radio", "app/Music Player": "music",
    "app/NativeSSH": "juicessh", "app/Navidrome": "symfonium", "app/Pak Store": "google_play_store",
    "app/Plex Music": "plex", "app/Remote Terminal": "remote_adb_shell", "app/Remove Loading": "performance_control",
    "app/SSH Server": "termux", "app/Settings": "settings", "app/Shaper": "super_status_bar",
    "app/Speed": "cpu_info", "app/Swap": "swap_no_root", "app/Terminal": "terminal_emulator",
    "app/Tuner": "tuner", "app/UIPod": "little_music_player", "app/Updater": "update",
    "app/Moonlight": "moonlight", "app/Kodi": "kodi", "app/PPSSPP": "ppsspp", "app/RetroArch": "retroarch",
}
n = 0
for key, name in MAP.items():
    if name not in d:
        print("missing", name); continue
    dst = os.path.join(out, key + ".png")
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    Image.open(os.path.join(src, "apk", d[name])).convert("RGBA").resize((144, 144), Image.LANCZOS).save(dst, optimize=True)
    n += 1
print(n, "icons →", os.path.normpath(out))
