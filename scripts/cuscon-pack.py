#!/usr/bin/env python3
"""Copy the whole Cuscon pack (app icons only, 112 px) into SaranPod.pak/res/cuscon so apps
installed later find their icon by name. Cuscon is a paid pack: NOT in the repo.
Usage: scripts/cuscon-pack.py ~/Applications/cuscon-linux
"""
import json, os, sys
from PIL import Image
src = os.path.expanduser(sys.argv[1] if len(sys.argv) > 1 else "~/Applications/cuscon-linux")
out = os.path.join(os.path.dirname(__file__), "..", "sd/Tools/tg5040/SaranPod.pak/res/cuscon")
os.makedirs(out, exist_ok=True)
d = json.load(open(os.path.join(src, "drawables.json")))
skip = ("abc_", "mtrl", "m3_", "design_", "material_", "common_", "notification", "btn_", "tooltip", "ic_", "md_", "test_", "exo_", "googleg", "clock_")
names = []
for n, rel in sorted(d.items()):
    if n.startswith(skip) or rel.endswith(".9.png") or rel.endswith(".xml"):
        continue
    dst = os.path.join(out, n + ".png")
    try:
        if not os.path.exists(dst):
            im = Image.open(os.path.join(src, "apk", rel)).convert("RGBA")
            if im.width < 64:
                continue
            im.resize((112, 112), Image.LANCZOS).save(dst, optimize=True)
        names.append(n)
    except Exception as e:
        print("skip", n, e)
open(os.path.join(out, "index.txt"), "w").write("\n".join(names) + "\n")
print(len(names), "icons")
