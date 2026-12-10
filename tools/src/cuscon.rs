//! Copy Cuscon icons from your own unpacked Cuscon icon pack into SaranPod.pak.
//! Cuscon is a paid icon pack, so the icons are NOT in this repo.
//!
//!   cargo run -p saranpod-tools --release --bin cuscon -- icons ~/Applications/cuscon-linux
//!       the hand-picked icons for the home menu, dock and NextUI paks (res/icons, 144 px)
//!   cargo run -p saranpod-tools --release --bin cuscon -- pack ~/Applications/cuscon-linux
//!       the whole pack (res/cuscon, 112 px + index.txt), so apps installed later find
//!       their icon by name
//!
//! The source folder holds `drawables.json` (icon name → path inside the APK) and the
//! unpacked APK under `apk/`.
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// (where it goes under res/icons, Cuscon icon name)
const MAP: &[(&str, &str)] = &[
    // home menu + dock
    ("ui/recent", "clock"),
    ("ui/collections", "my_game_collection"),
    ("ui/games", "my_games"),
    ("ui/apps", "galaxy_store"),
    ("ui/music", "apple_music"),
    ("ui/settings", "settings"),
    ("ui/restart", "sync"),
    ("ui/power", "power_app"),
    ("ui/control", "quick_settings"),
    // NextUI tool paks (folder name without .pak)
    ("app/Aesthetics", "themes"),
    ("app/Battery", "accubattery"),
    ("app/Bootlogo", "gallery"),
    ("app/Brick Controller", "gamesir"),
    ("app/ClassicPod", "music_android"),
    ("app/Clock", "clock"),
    ("app/Developer", "dev_tools"),
    ("app/Files", "my_files"),
    ("app/Fontleroy", "font_manager"),
    ("app/Gallery", "google_photos"),
    ("app/Game Tracker", "game_center"),
    ("app/Immich Sync", "immich"),
    ("app/Input", "bluetooth_keyboard_and_mouse"),
    ("app/LED'oh!", "flashdim"),
    ("app/LedControl", "flashdim"),
    ("app/Media Player", "vlc"),
    ("app/MeshClient", "radio"),
    ("app/Music Player", "music"),
    ("app/NativeSSH", "juicessh"),
    ("app/Navidrome", "symfonium"),
    ("app/Pak Store", "google_play_store"),
    ("app/Plex Music", "plex"),
    ("app/Remote Terminal", "remote_adb_shell"),
    ("app/Remove Loading", "performance_control"),
    ("app/SSH Server", "termux"),
    ("app/Settings", "settings"),
    ("app/Shaper", "super_status_bar"),
    ("app/Speed", "cpu_info"),
    ("app/Swap", "swap_no_root"),
    ("app/Terminal", "terminal_emulator"),
    ("app/Tuner", "tuner"),
    ("app/UIPod", "little_music_player"),
    ("app/Updater", "update"),
    ("app/Moonlight", "moonlight"),
    ("app/Kodi", "kodi"),
    ("app/PPSSPP", "ppsspp"),
    ("app/RetroArch", "retroarch"),
];

/// Library / framework drawables that are not app icons.
const SKIP: &[&str] = &[
    "abc_", "mtrl", "m3_", "design_", "material_", "common_", "notification", "btn_", "tooltip", "ic_", "md_", "test_", "exo_", "googleg", "clock_",
];

fn pak_res() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../sd/Tools/tg5040/SaranPod.pak/res")
}

/// Load an icon, scale it to `size` and write it as a well-compressed PNG.
fn convert(src: &Path, dst: &Path, size: u32) -> Result<(), String> {
    let img = image::open(src).map_err(|e| e.to_string())?.to_rgba8();
    if img.width() < 64 {
        return Err("too small".into());
    }
    let img = image::imageops::resize(&img, size, size, FilterType::Lanczos3);
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(dst).map_err(|e| e.to_string())?;
    let enc = PngEncoder::new_with_quality(std::io::BufWriter::new(f), CompressionType::Best, PngFilter::Adaptive);
    img.write_with_encoder(enc).map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(mode), Some(src)) = (args.get(1), args.get(2)) else {
        eprintln!("usage: cuscon <icons|pack> <unpacked Cuscon folder>");
        std::process::exit(2);
    };
    let src = PathBuf::from(src);
    let json = std::fs::read_to_string(src.join("drawables.json")).unwrap_or_else(|e| panic!("drawables.json: {e}"));
    let d: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&json).expect("drawables.json is not a JSON object");
    let path_of = |name: &str| d.get(name).and_then(|v| v.as_str()).map(|rel| src.join("apk").join(rel));

    match mode.as_str() {
        "icons" => {
            let out = pak_res().join("icons");
            let mut n = 0;
            for (key, name) in MAP {
                let Some(p) = path_of(name) else {
                    eprintln!("missing {name}");
                    continue;
                };
                match convert(&p, &out.join(format!("{key}.png")), 144) {
                    Ok(()) => n += 1,
                    Err(e) => eprintln!("skip {name}: {e}"),
                }
            }
            println!("{n} icons → {}", out.display());
        }
        "pack" => {
            let out = pak_res().join("cuscon");
            std::fs::create_dir_all(&out).expect("create res/cuscon");
            let mut todo: Vec<(String, PathBuf)> = d
                .iter()
                .filter_map(|(n, v)| Some((n.clone(), v.as_str()?.to_string())))
                .filter(|(n, rel)| !SKIP.iter().any(|s| n.starts_with(s)) && !rel.ends_with(".9.png") && !rel.ends_with(".xml"))
                .map(|(n, rel)| (n, src.join("apk").join(rel)))
                .collect();
            todo.sort();
            // convert on every core; keep the names that worked
            let next = AtomicUsize::new(0);
            let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
            let mut ok: Vec<String> = std::thread::scope(|sc| {
                let hs: Vec<_> = (0..threads)
                    .map(|_| {
                        sc.spawn(|| {
                            let mut done = Vec::new();
                            loop {
                                let i = next.fetch_add(1, Ordering::Relaxed);
                                let Some((name, p)) = todo.get(i) else { break };
                                let dst = out.join(format!("{name}.png"));
                                if dst.exists() || convert(p, &dst, 112).is_ok() {
                                    done.push(name.clone());
                                }
                            }
                            done
                        })
                    })
                    .collect();
                hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
            });
            ok.sort();
            std::fs::write(out.join("index.txt"), ok.join("\n") + "\n").expect("write index.txt");
            println!("{} icons → {}", ok.len(), out.display());
        }
        _ => {
            eprintln!("unknown mode {mode}: use icons or pack");
            std::process::exit(2);
        }
    }
}
