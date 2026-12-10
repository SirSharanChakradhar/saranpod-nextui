//! Reads the NextUI theme the user applied (Aesthetics pak / NextUI-Themes format):
//! accent colours from minuisettings.txt, wallpapers at `<folder>/.media/bg.png`
//! (root: /mnt/SDCARD/bg.png) and icons at `<parent>/.media/<name>.png`.
use crate::gfx;
use std::collections::HashMap;
use tiny_skia::Pixmap;

pub const SD: &str = "/mnt/SDCARD";

pub struct Theme {
    /// accent colour (ARGB); SaranPod red unless the user follows the NextUI theme
    pub accent: u32,
    pub nextui_accent: Option<u32>,
    cache: HashMap<String, Option<Pixmap>>,
}

fn rgba_to_argb(v: &str) -> Option<u32> {
    let h = v.trim().trim_start_matches("0x").trim_start_matches("0X");
    let n = u32::from_str_radix(h, 16).ok()?;
    if h.len() == 8 { Some((n >> 8) | 0xff000000) } else { Some(n | 0xff000000) }
}

impl Theme {
    pub fn load(follow_nextui: bool) -> Theme {
        let txt = std::fs::read_to_string(format!("{SD}/.userdata/shared/minuisettings.txt")).unwrap_or_default();
        let nextui_accent = txt.lines().find_map(|l| l.strip_prefix("color1=")).and_then(rgba_to_argb);
        let accent = if follow_nextui { nextui_accent.unwrap_or(gfx::RED) } else { gfx::RED };
        Theme { accent, nextui_accent, cache: HashMap::new() }
    }

    fn load_png(&mut self, path: String, max: u32) -> Option<Pixmap> {
        if let Some(p) = self.cache.get(&path) {
            return p.clone();
        }
        let px = std::fs::read(&path).ok().and_then(|b| gfx::decode(&b, max));
        self.cache.insert(path, px.clone());
        px
    }

    /// Any PNG file (cached).
    pub fn file(&mut self, path: &str, max: u32) -> Option<Pixmap> {
        self.load_png(path.to_string(), max)
    }

    /// Icon for an item `name` that lives in folder `parent` (theme: parent/.media/name.png).
    pub fn icon(&mut self, parent: &str, name: &str) -> Option<Pixmap> {
        self.load_png(format!("{parent}/.media/{name}.png"), 600)
    }

    /// Wallpaper for a folder (theme: folder/.media/bg.png), root = /mnt/SDCARD/bg.png.
    pub fn wallpaper(&mut self, folder: Option<&str>) -> Option<Pixmap> {
        match folder {
            None => self.load_png(format!("{SD}/bg.png"), 1024),
            Some(f) => self.load_png(format!("{f}/.media/bg.png"), 1024),
        }
    }

    pub fn forget(&mut self) {
        self.cache.clear();
    }
}
