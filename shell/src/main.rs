// SaranPod theme for NextUI: the Brick's home screen (iPhone Duo / iOS 27 style).
// Games are launched through NextUI's own emulator paks; NextUI themes (Aesthetics /
// NextUI-Themes) provide console art and wallpapers. Music comes from SaranPod Music's
// background service, which keeps playing while you browse.
mod adb;
mod apps;
mod logs;
mod settings;
mod tasks;

use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::ipc::{self, State};
use saranpod_ui::media;
use saranpod_ui::theme::{SD, Theme};
use saranpod_ui::widgets::{self as wd, Icon, ListState, ROWS};
use saranpod_ui::{log, mmss};
use sdl2::event::Event;
use sdl2::keyboard::Scancode;
use sdl2::pixels::PixelFormatEnum;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const B_B: u8 = 0;
const B_A: u8 = 1;
const B_Y: u8 = 2;
const B_X: u8 = 3;
const B_L1: u8 = 4;
const B_R1: u8 = 5;
const B_SELECT: u8 = 6;
const B_START: u8 = 7;
const B_MENU: u8 = 8;
// the two buttons with lights (kernel codes 317 and 318)
const B_LED1: u8 = 9;
const B_LED2: u8 = 10;

/// What a light button can do (Settings > System > Buttons).
pub const LED_ACTIONS: [&str; 6] = ["Recent apps", "Now Playing", "Control Centre", "Play / Pause", "Home", "Nothing"];

const DATA: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod";
const PAKS: &str = "/usr/saranpod/bin/saranpod-paks";
const MUSIC_PAK: &str = "/mnt/SDCARD/Tools/tg5040/SaranPod Music.pak";

// ---------------------------------------------------------------- settings

#[derive(Clone)]
struct Cfg {
    follow_theme: bool, // use the NextUI theme's accent colour instead of SaranPod red
    wallpaper: bool,    // show the NextUI theme wallpaper on the home screen
    clock12: bool,      // 12-hour clock
    clocks: bool,       // show the clock widgets on the Widgets page (off by default)
    tiles: bool,        // Home menu as 2×2 tiles + Control Centre/Power, not the list
    title: String,      // the name on Home's title card
    datefmt: usize,     // which of DATE_FORMATS Home shows
    pins: Vec<String>,  // apps pinned to the dock (their launch.sh), at most MAX_PINS
    recents: Vec<String>, // apps opened lately, newest first (the dock shows them after the pins)
    led: [usize; 2],      // what the two light buttons do: indexes into LED_ACTIONS
    home: Vec<String>,  // widgets shown on the Home screen (up to 2)
}

impl Cfg {
    fn load() -> Cfg {
        let t = std::fs::read_to_string(format!("{DATA}/theme.cfg")).unwrap_or_default();
        let raw = |k: &str| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string());
        let get = |k: &str, d: bool| raw(k).map(|v| v == "1").unwrap_or(d);
        let home = match raw("home") {
            Some(v) => v.split(',').filter(|w| WIDGETS.iter().any(|(k, _)| k == w)).map(String::from).take(2).collect(),
            None => vec!["battery".into(), "calendar".into()],
        };
        Cfg { follow_theme: get("follow_theme", false), wallpaper: get("wallpaper", true), clock12: get("clock12", false), clocks: get("clocks", false), tiles: get("tiles", false), title: raw("title").filter(|t| !t.is_empty()).unwrap_or_else(|| "SaranPod".into()), datefmt: raw("datefmt").and_then(|v| v.parse().ok()).filter(|&i: &usize| i < DATE_FORMATS.len()).unwrap_or(0), pins: raw("pins").map(|v| v.split(';').filter(|p| !p.is_empty()).map(String::from).take(MAX_PINS).collect()).unwrap_or_default(), recents: raw("recents").map(|v| v.split(';').filter(|p| !p.is_empty()).map(String::from).take(8).collect()).unwrap_or_default(), led: {
            let v: Vec<usize> = raw("led").unwrap_or_else(|| "0,1".into()).split(',').filter_map(|x| x.parse().ok()).filter(|&i: &usize| i < LED_ACTIONS.len()).collect();
            [v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(1)]
        }, home }
    }
    fn save(&self) {
        let _ = std::fs::create_dir_all(DATA);
        let _ = std::fs::write(
            format!("{DATA}/theme.cfg"),
            format!("follow_theme={}\nwallpaper={}\nclock12={}\nclocks={}\ntiles={}\ntitle={}\ndatefmt={}\npins={}\nrecents={}\nled={},{}\nhome={}\n", self.follow_theme as u8, self.wallpaper as u8, self.clock12 as u8, self.clocks as u8, self.tiles as u8, self.title.replace('\n', " "), self.datefmt, self.pins.join(";"), self.recents.join(";"), self.led[0], self.led[1], self.home.join(",")),
        );
    }
}

// ---------------------------------------------------------------- widgets

/// (key, name) of every widget; the Widgets page shows them all.
const WIDGETS: [(&str, &str); 15] = [
    ("status", "Status"),
    ("clock", "Clock"),
    ("world", "World Clock"),
    ("calendar", "Calendar"),
    ("analog", "Analog Clock"),
    ("glass", "Glass Time"),
    ("battery", "Battery"),
    ("wifi", "Wi-Fi"),
    ("storage", "Storage"),
    ("system", "System"),
    ("speed", "Speed Test"),
    ("lan", "LAN Devices"),
    ("memos", "Memos"),
    ("tv", "TV Remote"),
    ("claude", "Claude"),
];
const NW: usize = WIDGETS.len();
/// Widgets page grid: 4 square cells a row; small widgets take 1 cell, medium ones 2 (like iOS).
const WCOLS: usize = 4;
const WLAYOUT: [(&str, usize); 14] = [
    ("calendar", 2),
    ("battery", 1),
    ("wifi", 1),
    ("storage", 2),
    ("system", 2),
    ("claude", 2),
    ("speed", 1),
    ("lan", 1),
    ("memos", 2),
    ("tv", 2),
    ("clock", 1),
    ("world", 1),
    ("analog", 1),
    ("glass", 1),
];
const CLOCKS: [&str; 4] = ["clock", "world", "analog", "glass"];

/// (widget index, row, column, span) of every widget shown on the Widgets page.
fn wslots(clocks: bool) -> Vec<(usize, usize, usize, usize)> {
    let (mut out, mut row, mut col) = (Vec::new(), 0, 0);
    for (key, span) in WLAYOUT {
        if !clocks && CLOCKS.contains(&key) {
            continue;
        }
        if col + span > WCOLS {
            row += 1;
            col = 0;
        }
        let idx = WIDGETS.iter().position(|w| w.0 == key).unwrap_or(0);
        out.push((idx, row, col, span));
        col += span;
    }
    out
}

/// Settings shown on the Widgets page, under the widgets.

#[derive(Default, Clone)]
struct Stats {
    sd_free: f64, // GB
    sd_total: f64,
    int_free: f64, // internal memory: system space + the UDISK partition
    int_total: f64,
    ip: String,
    mem_pct: f32,
    temp: f32,
    uptime: u64,
    ssid: String,
    bt_on: bool,
}

impl Stats {
    fn read() -> Stats {
        let mut st = Stats::default();
        unsafe {
            // (free, total) in GB
            let fs = |p: &std::ffi::CStr| -> Option<(f64, f64)> {
                let mut v: libc::statvfs = std::mem::zeroed();
                (libc::statvfs(p.as_ptr(), &mut v) == 0).then(|| {
                    let gb = |n: u64| n as f64 * v.f_frsize as f64 / 1e9;
                    (gb(v.f_bavail as u64), gb(v.f_blocks as u64))
                })
            };
            if let Some((f, t)) = fs(c"/mnt/SDCARD") {
                (st.sd_free, st.sd_total) = (f, t);
            }
            for p in [c"/", c"/mnt/UDISK"] {
                if let Some((f, t)) = fs(p) {
                    st.int_free += f;
                    st.int_total += t;
                }
            }
            let mut ifs: *mut libc::ifaddrs = std::ptr::null_mut();
            if libc::getifaddrs(&mut ifs) == 0 {
                let mut p = ifs;
                while !p.is_null() {
                    let a = (*p).ifa_addr;
                    if !a.is_null() && (*a).sa_family as i32 == libc::AF_INET && std::ffi::CStr::from_ptr((*p).ifa_name).to_bytes() == b"wlan0" {
                        let sin = a as *const libc::sockaddr_in;
                        st.ip = std::net::Ipv4Addr::from(u32::from_be((*sin).sin_addr.s_addr)).to_string();
                    }
                    p = (*p).ifa_next;
                }
                libc::freeifaddrs(ifs);
            }
        }
        let mi = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let kb = |k: &str| mi.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        let (tot, avail) = (kb("MemTotal:"), kb("MemAvailable:"));
        st.mem_pct = if tot > 0.0 { 100.0 * (1.0 - avail / tot) } else { 0.0 };
        st.temp = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0) / 1000.0;
        let link = std::process::Command::new("iw").args(["dev", "wlan0", "link"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        st.ssid = link.lines().find_map(|l| l.trim().strip_prefix("SSID: ").map(String::from)).unwrap_or_default();
        st.bt_on = std::fs::read_to_string(format!("{SD}/.userdata/shared/minuisettings.txt")).unwrap_or_default().lines().any(|l| l.trim() == "bluetooth=1");
        st.uptime = std::fs::read_to_string("/proc/uptime").ok().and_then(|v| v.split('.').next().and_then(|x| x.parse().ok())).unwrap_or(0);
        st
    }
}

// ---------------------------------------------------------------- content on the card

#[derive(Clone)]
struct Rom {
    name: String,
    path: String,   // absolute
    system: String, // folder name, e.g. "Game Boy (GB)"
}

fn tag(system: &str) -> Option<String> {
    let a = system.rfind('(')?;
    let b = system.rfind(')')?;
    (b > a).then(|| system[a + 1..b].to_string())
}

/// NextUI emulator pak for a ROM folder: user Emus first, then the built-in ones.
fn emulator(system: &str) -> Option<String> {
    let t = tag(system)?;
    [format!("{SD}/Emus/tg5040/{t}.pak/launch.sh"), format!("{SD}/.system/tg5040/paks/Emus/{t}.pak/launch.sh")]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
}

fn display_name(file: &str) -> String {
    let stem = match file.rfind('.') {
        Some(i) if i > 0 => &file[..i],
        _ => file,
    };
    // drop "(USA)" style tags and leading "001 " sort numbers like NextUI does
    let mut s = stem.to_string();
    while let (Some(a), true) = (s.rfind(" ("), s.ends_with(')')) {
        s.truncate(a);
    }
    while let (Some(a), true) = (s.rfind(" ["), s.ends_with(']')) {
        s.truncate(a);
    }
    s.trim().to_string()
}

fn systems() -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = std::fs::read_dir(format!("{SD}/Roms"))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.starts_with('.') {
                        return None;
                    }
                    let count = std::fs::read_dir(e.path()).map(|r| r.filter_map(|x| x.ok()).filter(|x| !x.file_name().to_string_lossy().starts_with('.')).count()).unwrap_or(0);
                    Some((n, count))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|s| s.0.to_lowercase());
    v
}

fn roms(system: &str) -> Vec<Rom> {
    let dir = format!("{SD}/Roms/{system}");
    let mut v: Vec<Rom> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let f = e.file_name().to_string_lossy().into_owned();
                    if f.starts_with('.') || f.ends_with(".txt") || f.ends_with(".png") {
                        return None;
                    }
                    Some(Rom { name: display_name(&f), path: format!("{dir}/{f}"), system: system.to_string() })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|r| r.name.to_lowercase());
    v
}

fn rom_from_path(p: &str, alias: Option<&str>) -> Option<Rom> {
    let abs = if p.starts_with(SD) { p.to_string() } else { format!("{SD}{p}") };
    let rel = abs.strip_prefix(&format!("{SD}/Roms/"))?;
    let system = rel.split('/').next()?.to_string();
    let file = abs.rsplit('/').next()?.to_string();
    Some(Rom { name: alias.map(String::from).unwrap_or_else(|| display_name(&file)), path: abs, system })
}

/// NextUI's recently played list (paths relative to the SD card, optional "\talias").
fn recents() -> Vec<Rom> {
    std::fs::read_to_string(format!("{SD}/.userdata/shared/.minui/recent.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.splitn(2, '\t');
            let p = it.next()?;
            rom_from_path(p, it.next())
        })
        .filter(|r| std::path::Path::new(&r.path).exists())
        .collect()
}

fn add_recent(r: &Rom) {
    let path = format!("{SD}/.userdata/shared/.minui/recent.txt");
    let rel = r.path.strip_prefix(SD).unwrap_or(&r.path).to_string();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines = vec![rel.clone()];
    lines.extend(old.lines().filter(|l| l.split('\t').next() != Some(rel.as_str())).map(String::from));
    lines.truncate(24);
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

fn collections() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(format!("{SD}/Collections"))
        .map(|rd| rd.filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".txt").map(String::from)).collect())
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

fn collection(name: &str) -> Vec<Rom> {
    std::fs::read_to_string(format!("{SD}/Collections/{name}.txt")).unwrap_or_default().lines().filter_map(|l| rom_from_path(l.trim(), None)).collect()
}

/// NextUI's own system paks and paks Saran already does itself: not shown in Apps (the paks stay on
/// the SD card, so NextUI still has them if the Brick is started the old way).
const HIDDEN: [&str; 17] = [
    "Settings", "Battery", "Clock", "Input", "LedControl", "Bootlogo", "Game Tracker", // NextUI settings → Saran Settings
    "Updater",                                                                          // would install NextUI over Saran
    "Remove Loading", "Startup Speeder Upper", "Aesthetics", "Shaper", "Simple Mode",   // NextUI start-up and theme
    "Fontleroy",                                                                         // its fonts are in Saran
    "SSH Server", "NativeSSH",                                                           // Saran has SSH (Settings → Remote Login)
    "Pocket Controller",
];

/// Paks whose name is the same as a Saran app: shown under their own name instead.
fn display_name_of(pak: &str) -> String {
    match pak {
        "Files" => "NextCommander".into(),
        "Music Player" => "NextUI Music Player".into(),
        _ => pak.into(),
    }
}

/// Tool paks (except SaranPod's own and HIDDEN): (shown name, launch.sh).
fn apps() -> Vec<(String, String)> {
    let dir = format!("{SD}/Tools/tg5040");
    let mut v: Vec<(String, String)> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let f = e.file_name().to_string_lossy().into_owned();
                    let name = f.strip_suffix(".pak")?.to_string();
                    if name.starts_with("SaranPod") || HIDDEN.contains(&name.as_str()) || !e.path().join("launch.sh").exists() {
                        return None;
                    }
                    Some((display_name_of(&name), e.path().join("launch.sh").to_string_lossy().into_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|a| a.0.to_lowercase());
    v
}

// ---------------------------------------------------------------- App Library (iOS style)

/// App Library categories: Tool paks are sorted into these by name; the rest go in "Other".
const CATS: [(&str, &[&str]); 7] = [
    ("Games", &["Brick Controller", "PortMaster", "RetroArch", "PPSSPP", "Gen1Recomp", "Netplay", "Moonlight"]),
    ("Music & Media", &[
        "ClassicPod", "NextUI Music Player", "Navidrome", "Plex Music", "UIPod", "Trimpod Classic", "Rockbox", "Mono", "SideB",
        "Boombrick", "Audiobookshelf", "Storiies", "Ambience", "Musicdisk", "Media Player", "Kino", "Tuner", "WiliWili",
        "Gallery", "Screenshots", "Immich Sync", "Kodi",
    ]),
    ("Reading", &["SDLReader", "RetroRead", "WeRead", "NextFeed", "RepeatNow"]),
    ("Create", &["LGPT", "ChooChooTracker", "ThorTracker", "Twill Studio", "Grampus", "BRIXEQ", "EUCLIDTRACK", "Dronage Terminal", "Dronage Zero"]),
    ("Utilities", &[
        "NextCommander", "Speed", "Swap", "MeshClient", "Nimbus", "8bit-Numera", "Paws", "NothingClock", "Fireplace", "BMO",
        "RaceSlate", "YouTube Subs", "Auto Power Off", "DotClean", "LED'oh!",
    ]),
    ("Connect", &["Syncthing", "FTP Server", "HTTP Server", "HTTP Filebrowser", "Cloud Backups", "Tailscale", "Pak Store"]),
    ("Developer", &["Developer", "Remote Terminal", "Terminal", "Report", "Screenshot Monitor"]),
];

type AppEntry = (String, String); // (name, launch.sh) — or (console name, "sys:<Roms folder>")

/// Short console names for the Games grid.
fn console_name(folder: &str) -> String {
    match tag(folder).as_deref() {
        Some("GB") => "Game Boy".into(),
        Some("GBC") => "Game Boy Color".into(),
        Some("GBA") => "Game Boy Advance".into(),
        Some("FC") => "NES".into(),
        Some("SFC") => "SNES".into(),
        Some("MD") => "Mega Drive".into(),
        Some("PS") => "PlayStation".into(),
        _ => folder.split(" (").next().unwrap_or(folder).to_string(),
    }
}

/// Apps the user hid from the App Library (their launch.sh, one per line).
fn hidden_apps() -> Vec<String> {
    std::fs::read_to_string(format!("{DATA}/hidden-apps")).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(String::from).collect()
}

pub fn set_hidden_apps(v: &[String]) {
    let _ = std::fs::write(format!("{DATA}/hidden-apps"), v.join("\n"));
}

/// Delete an app for good: its folder on the SD card, and its copy on internal storage
/// when the SD folder is a bind mount of it (apps moved to /mnt/UDISK/Apps).
fn delete_app(launch: &str) -> bool {
    let Some(dir) = std::path::Path::new(launch).parent() else { return false };
    let Some(pak) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { return false };
    if !pak.ends_with(".pak") || !dir.starts_with(format!("{SD}/Tools")) {
        return false; // only app folders, never anything else
    }
    let mounted = std::process::Command::new("mountpoint").arg("-q").arg(dir).status().map(|s| s.success()).unwrap_or(false);
    if mounted {
        let _ = std::process::Command::new("umount").arg(dir).status();
    }
    let internal = format!("/mnt/UDISK/Apps/{pak}");
    let _ = std::fs::remove_dir_all(&internal);
    std::fs::remove_dir_all(dir).is_ok() || !dir.exists()
}

fn library() -> Vec<(String, Vec<AppEntry>)> {
    let hidden = hidden_apps();
    let all: Vec<AppEntry> = apps().into_iter().filter(|a| !hidden.contains(&a.1)).collect();
    let mut out: Vec<(String, Vec<AppEntry>)> = CATS.iter().map(|(c, _)| (c.to_string(), vec![])).collect();
    // Games: the consoles first (from Roms/), then game-related apps
    out[0].1.extend(systems().into_iter().map(|(f, _)| (console_name(&f), format!("sys:{f}"))));
    let mut other = vec![];
    for a in all {
        match CATS.iter().position(|(_, names)| names.contains(&a.0.as_str())) {
            Some(i) => out[i].1.push(a),
            None => other.push(a),
        }
    }
    out.push(("Other".into(), other));
    out.retain(|c| !c.1.is_empty());
    out
}

struct Lib {
    cats: Vec<(String, Vec<AppEntry>)>,
    sel: usize,
    open: Option<(usize, usize)>, // (category, app)
    menu: Option<(usize, bool)>,  // the app menu (X): highlighted option, delete asked once
}

/// The app menu's options for an app.
fn app_menu(pinned: bool) -> [&'static str; 3] {
    [if pinned { "Unpin from dock" } else { "Pin to dock" }, "Hide", "Delete"]
}

const LIB_COLS: usize = 4;
const GRID_COLS: usize = 5;

// ---------------------------------------------------------------- screens

#[derive(Clone, PartialEq)]
#[allow(dead_code)] // Recent, Collections, Games: the game screens, kept for later
enum Act {
    Recent,
    Collections,
    Games,
    Apps,
    Music,
    Settings,
    Restart,
    PowerOff,
    NextUI,
    Files,
    Control,
    Power,
}

#[derive(Clone)]
enum Item {
    Rom(Rom),
    System(String),
    Collection(String),
    #[allow(dead_code)] // the old list Settings (now settings.rs)
    Setting(&'static str),
    /// SaranPod Settings / Power rows (see sys_row)
    Sys(&'static str),
    /// Files: (path, name, folder?, size in bytes)
    File(String, String, bool, u64),
}

struct Screen {
    title: String,
    crumb: String,
    items: Vec<Item>,
    st: ListState,
    folder: Option<String>, // wallpaper folder (system screens)
    side_art: bool,         // games: big console art on the right
}

#[derive(PartialEq, Clone, Copy)]
enum Zone {
    Menu,
    Music,
    Dock,
    Pin, // a widget pinned to Home (pin_sel)
}

// (title, fallback glyph, action, Cuscon icon in res/icons/ui)
const MENU: [(&str, &str, Act, &str); 6] = [
    ("Music", "note", Act::Music, "music"),
    ("Files", "book", Act::Files, "files"),
    ("Control Centre", "sliders", Act::Control, "control"),
    ("Apps", "apps", Act::Apps, "apps"),
    ("Settings", "gear", Act::Settings, "settings"),
    ("Power", "bolt", Act::Power, "power"),
];

/// Dock: SaranPod's own apps, like the iPhone. (label, action, icon kind, icon name)
const DOCK: [(&str, Act, &str, &str); 4] = [
    ("Music", Act::Music, "ui", "music"),
    ("Files", Act::Files, "app", "Files"),
    ("Settings", Act::Settings, "app", "Settings"),
    ("Apps", Act::Apps, "ui", "apps"),
];

/// Apps that can be pinned to the dock, after Saran's own.
const MAX_PINS: usize = 3;

/// Saran's own apps in the dock: none. Home's menu already has Music, Files, Apps and
/// Settings, so the dock holds only what the menu doesn't: pinned and recent apps.
fn dock_apps() -> Vec<usize> {
    vec![]
}

/// Most apps the dock shows: pins first, then the most recent others.
const DOCK_MAX: usize = 5;

impl Cfg {
    /// The dock's apps (launch.sh): pinned ones, then recently opened ones that still exist.
    fn dock_list(&self) -> Vec<String> {
        // Tiles style has no dock (the user's choice); List style keeps it
        if self.tiles {
            return vec![];
        }
        let mut v: Vec<String> = self.pins.clone();
        for r in &self.recents {
            if v.len() >= DOCK_MAX {
                break;
            }
            if !v.contains(r) && std::path::Path::new(r).exists() {
                v.push(r.clone());
            }
        }
        v
    }
}

/// Files: a folder's entries, folders first, hidden ones skipped.
fn list_dir(path: &str) -> Vec<Item> {
    let mut v: Vec<Item> = std::fs::read_dir(path)
        .map(|r| {
            r.flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let p = e.path().to_string_lossy().into_owned();
                    let m = std::fs::metadata(&p).ok();
                    let dir = m.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                    Item::File(p, name, dir, m.map(|m| m.len()).unwrap_or(0))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|i| match i {
        Item::File(_, n, d, _) => (!*d, n.to_lowercase()),
        _ => (true, String::new()),
    });
    v.truncate(3000);
    v
}

fn human_size(b: u64) -> String {
    let f = b as f64;
    if f >= 1e9 {
        format!("{:.1} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else if f >= 1e3 {
        format!("{:.0} KB", f / 1e3)
    } else {
        format!("{b} bytes")
    }
}

/// Run a saranpod-sysd command in the background (Wi-Fi / Bluetooth can take seconds).
fn sysd(args: &[&str]) {
    let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-sysd")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Cuscon icon bundled in the pak (res/icons/<kind>/<name>.png), if present.
fn cus(app: &mut App, kind: &str, name: &str) -> Option<Pixmap> {
    app.theme.file(&format!("res/icons/{kind}/{name}.png"), 144)
}

/// Names in the full Cuscon pack (res/cuscon/index.txt), loaded once.
fn cuscon_index() -> &'static Vec<String> {
    static IDX: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDX.get_or_init(|| std::fs::read_to_string("res/cuscon/index.txt").unwrap_or_default().lines().map(String::from).collect())
}

/// The hand-picked icon list (res/app-icons.txt, "App name = icon"), loaded once.
/// Keyed by the pak folder name, lower-cased, so a reinstalled app gets the same icon.
fn icon_list() -> &'static std::collections::HashMap<String, String> {
    static L: std::sync::OnceLock<std::collections::HashMap<String, String>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        std::fs::read_to_string("res/app-icons.txt")
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect()
    })
}

/// The listed icon's file: a Cuscon name, or a .png path.
fn listed_icon(name: &str) -> Option<String> {
    let v = icon_list().get(&name.to_lowercase())?;
    Some(if v.ends_with(".png") { v.clone() } else { format!("res/cuscon/{v}.png") })
}

/// Find a Cuscon icon for an app name: "Moonlight" → moonlight, "Pak Store" → pak_store, …
/// `fuzzy` also tries word matches, which can be wrong, so they come last.
fn cuscon_match(name: &str, fuzzy: bool) -> Option<String> {
    let idx = cuscon_index();
    let norm: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let words: Vec<&str> = norm.split('_').filter(|w| !w.is_empty()).collect();
    let joined = words.join("_");
    let compact: String = words.concat();
    if let Some(n) = idx.iter().find(|n| **n == joined || n.replace('_', "") == compact) {
        return Some(n.clone());
    }
    if !fuzzy {
        return None;
    }
    // every word of the name appears in the icon name (shortest wins)
    let long: Vec<&&str> = words.iter().filter(|w| w.len() >= 3).collect();
    if !long.is_empty() {
        if let Some(n) = idx.iter().filter(|n| long.iter().all(|w| n.contains(**w))).min_by_key(|n| n.len()) {
            return Some(n.clone());
        }
        // an icon named exactly after the main word ("Remote Terminal" → terminal)
        if let Some(n) = long.iter().rev().find_map(|w| idx.iter().find(|n| n.as_str() == **w)) {
            return Some(n.clone());
        }
    }
    None
}

/// Music apps that can be the default (pak folder names); shown when installed.
pub const MUSIC_APPS: [&str; 14] = [
    "Saran Music", "Boombrick", "ClassicPod", "UIPod", "SideB", "Mono", "Trimpod Classic", "Rockbox",
    "Music Player", "Navidrome", "Plex Music", "Storiies", "Musicdisk", "Audiobookshelf",
];

/// The chosen default music app's pak name, or None for Saran Music.
pub fn default_music_app() -> Option<String> {
    let a = std::fs::read_to_string(format!("{DATA}/music-app")).ok()?.trim().to_string();
    (!a.is_empty() && a != "Saran Music").then_some(a)
}

pub fn set_default_music_app(a: &str) {
    let _ = std::fs::create_dir_all(DATA);
    let _ = std::fs::write(format!("{DATA}/music-app"), a);
}

/// launch.sh of an installed pak, by folder name.
pub fn pak_launch(name: &str) -> Option<String> {
    let p = format!("{SD}/Tools/tg5040/{name}.pak/launch.sh");
    std::path::Path::new(&p).exists().then_some(p)
}

/// The pak folder name ("Files") from its launch.sh path, for icons: the shown name can differ.
fn pak_name(launch: &str) -> String {
    let dir = std::path::Path::new(launch).parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    dir.strip_suffix(".pak").map(String::from).unwrap_or(dir)
}

/// App icon: res/icons/app/<name>.png, then res/app-icons.txt, then an exact Cuscon name,
/// then the pak's own icon, then a Cuscon word match.
fn app_icon(app: &mut App, name: &str) -> Option<Pixmap> {
    let pack = |app: &mut App, fuzzy: bool| cuscon_match(name, fuzzy).and_then(|n| app.theme.file(&format!("res/cuscon/{n}.png"), 144));
    cus(app, "app", name)
        .or_else(|| listed_icon(name).and_then(|f| app.theme.file(&f, 144)))
        .or_else(|| pack(app, false))
        .or_else(|| app.theme.icon(&format!("{SD}/Tools/tg5040"), name))
        .or_else(|| pack(app, true))
        .or_else(|| app.theme.file("res/cuscon/app_launcher.png", 144))
}

struct App {
    sys: saranpod_ui::sys::Sys,
    theme: Theme,
    cfg: Cfg,
    stack: Vec<Screen>,
    lib: Option<Lib>,
    set: Option<settings::SetUi>, // Settings open
    font_reload: bool,              // the font was changed in Settings
    widgets: Option<usize>, // Widgets page open: selected widget (0..NW) or setting (NW..)
    wscroll: usize,         // first widget row shown on the Widgets page
    stats: Stats,
    zone: Zone,
    menu_sel: usize,
    dock_sel: usize,
    pin_sel: usize,
    apps: apps::Apps,
    dock: Vec<usize>,
    music: State,
    music_app: String,  // the app the now playing comes from ("Saran Music", "Boombrick")
    music_saran: bool,  // it is Saran Music (queue, lyrics, stars)
    art_path: String,
    art: Option<Pixmap>,
    art_bg: Option<Pixmap>, // blurred cover, fills the music widget
    cc: Option<usize>, // Control Centre open: selected tile (see cc_items)
    cc_confirm: Option<(usize, Instant)>, // restart / power off need a second press
    power_confirm: Option<(&'static str, Instant)>, // same, in the Power screen
    sleep_req: bool,
    now: bool,          // the theme's own Now Playing screen
    np_style: usize,    // Now Playing style (shared with SaranPod Music)
    npui: saranpod_ui::nowplaying::NpUi,
    widget_style: usize, // Home music widget style
    toast: Option<(String, Instant)>,
    quit: bool,
}

impl App {
    fn push(&mut self, title: &str, crumb: &str, items: Vec<Item>, folder: Option<String>, side_art: bool) {
        self.stack.push(Screen { title: title.into(), crumb: crumb.into(), items, st: ListState::new(), folder, side_art });
    }

    fn toast(&mut self, s: &str) {
        self.toast = Some((s.into(), Instant::now()));
    }

    fn launch(&mut self, cmd: String) {
        // pause music so the app/game gets the sound device
        if self.music.playing {
            ipc::send("pause");
        }
        let _ = std::fs::write("/tmp/next", cmd);
        self.quit = true;
    }

    fn launch_pak(&mut self, launch_sh: &str) {
        self.cfg.recents.retain(|r| r != launch_sh);
        self.cfg.recents.insert(0, launch_sh.to_string());
        self.cfg.recents.truncate(8);
        self.cfg.save();
        // through saranpod-paks: the pak's menus and messages are drawn in Saran's style
        let sh = format!("'{}'", launch_sh.replace('\'', "'\\''"));
        let run = if std::path::Path::new(PAKS).exists() { format!("{PAKS} run ") } else { String::new() };
        // a music or video app: first stop music apps left playing in the background
        // (Boombrick, UIPod…), or two songs play at once
        let media = CATS[1].1.contains(&display_name_of(&pak_name(launch_sh)).as_str());
        let stop = if media && !run.is_empty() { format!("{PAKS} stop-background; ") } else { String::new() };
        self.launch(format!("{stop}{run}{sh}"));
    }

    fn launch_rom(&mut self, r: &Rom) {
        match emulator(&r.system) {
            Some(emu) => {
                add_recent(r);
                self.launch(format!("'{emu}' '{}'", r.path.replace('\'', "'\\''")));
            }
            None => self.toast(&format!("No emulator for {}", r.system)),
        }
    }

    fn open_music(&mut self, now: bool) {
        // the default music app (Settings → Sound), if it isn't Saran Music
        if let Some(launch) = default_music_app().and_then(|a| pak_launch(&a)) {
            return self.launch_pak(&launch);
        }
        let exe = format!("{MUSIC_PAK}/launch.sh");
        if !std::path::Path::new(&exe).exists() {
            return self.toast("SaranPod Music isn't installed");
        }
        // the music app runs as its own pak; we come back here when it exits
        let _ = std::fs::write("/tmp/next", format!("'{exe}'{}", if now { " --now" } else { "" }));
        self.quit = true;
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Recent => {
                let items = recents().into_iter().map(Item::Rom).collect();
                self.push("Recently Played", "‹ Home", items, None, false);
            }
            Act::Collections => {
                let items = collections().into_iter().map(Item::Collection).collect();
                self.push("Collections", "‹ Home", items, None, false);
            }
            Act::Games => {
                let items = systems().into_iter().map(|(s, _)| Item::System(s)).collect();
                self.push("Games", "‹ Home", items, Some(format!("{SD}/Roms")), true);
            }
            Act::Apps => self.lib = Some(Lib { cats: library(), sel: 0, open: None, menu: None }),
            Act::Music => self.open_music(false),
            Act::Settings => self.set = Some(settings::SetUi::default()),
            Act::Files => {
                let items = vec![
                    Item::File("/mnt/UDISK".into(), "Internal storage".into(), true, 0),
                    Item::File("/mnt/SDCARD".into(), "SD card".into(), true, 0),
                    Item::File("/usr/saranpod".into(), "SaranPod system".into(), true, 0),
                ];
                self.push("Files", "‹ Home", items, None, false);
            }
            Act::Control => self.cc = Some(0),
            Act::Power => {
                let items = vec![Item::Sys("screenoff"), Item::Sys("restart"), Item::Sys("poweroff")];
                self.push("Power", "‹ Home", items, None, false);
            }
            Act::Restart | Act::PowerOff => {
                ipc::send("quit");
                let _ = std::fs::write(if a == Act::Restart { "/tmp/reboot" } else { "/tmp/poweroff" }, "");
                self.quit = true;
            }
            Act::NextUI => {
                let _ = std::fs::write("/tmp/saranpod_games", "");
                self.quit = true;
            }
        }
    }

    /// A light button: LED_ACTIONS[act].
    fn led_button(&mut self, act: usize) {
        let close = |a: &mut App| {
            a.cc = None;
            a.widgets = None;
            a.apps.open = None;
            a.lib = None;
            a.stack.clear();
            a.now = false;
            a.set = None;
        };
        match act {
            0 => {
                close(self);
                self.set = Some(settings::SetUi::at("System"));
            }
            1 => {
                close(self);
                if self.music.song.is_some() {
                    self.np_style = saranpod_ui::nowplaying::load().0;
                    self.now = true;
                } else {
                    self.open_music(false);
                }
            }
            2 => self.cc = if self.cc.is_some() { None } else { Some(0) },
            3 => {
                media::send("toggle");
            }
            4 => {
                close(self);
                self.zone = Zone::Menu;
            }
            _ => {}
        }
    }

    fn activate_dock(&mut self) {
        if let Some(launch) = self.dock_sel.checked_sub(self.dock.len()).and_then(|k| self.cfg.dock_list().get(k).cloned()) {
            self.launch_pak(&launch);
            return;
        }
        let Some(&i) = self.dock.get(self.dock_sel) else { return };
        if i == 0 {
            self.open_music(false);
        } else {
            self.act(DOCK[i].1.clone());
        }
    }

    fn activate(&mut self) {
        let Some(s) = self.stack.last() else { return };
        let Some(it) = s.items.get(s.st.sel).cloned() else { return };
        match it {
            Item::Rom(r) => self.launch_rom(&r),
            Item::System(sys) => {
                let items: Vec<Item> = roms(&sys).into_iter().map(Item::Rom).collect();
                let title = sys.split(" (").next().unwrap_or(&sys).to_string();
                self.push(&title, "‹ Games", items, Some(format!("{SD}/Roms/{sys}")), false);
            }
            Item::Collection(c) => {
                let items = collection(&c).into_iter().map(Item::Rom).collect();
                self.push(&c, "‹ Collections", items, None, false);
            }
            Item::File(path, name, dir, size) => {
                if dir {
                    let crumb = format!("‹ {}", s.title);
                    self.push(&name, &crumb, list_dir(&path), None, false);
                } else {
                    self.toast(&format!("{name} · {}", human_size(size)));
                }
            }
            Item::Sys(k) => match k {
                "wifi" | "bluetooth" => {
                    let st = saranpod_hw::load();
                    let on = if k == "wifi" { !st.wifi } else { !st.bluetooth };
                    sysd(&[if k == "wifi" { "wifi" } else { "bt" }, if on { "on" } else { "off" }]);
                    saranpod_hw::update(|x| if k == "wifi" { x.wifi = on } else { x.bluetooth = on });
                    self.toast(&format!("{} turning {}", if k == "wifi" { "Wi-Fi" } else { "Bluetooth" }, if on { "on" } else { "off" }));
                }
                "screenoff" => self.sleep_req = true,
                "restart" | "poweroff" => {
                    let again = matches!(&self.power_confirm, Some((c, t)) if *c == k && t.elapsed() < Duration::from_secs(3));
                    if again {
                        self.act(if k == "restart" { Act::Restart } else { Act::PowerOff });
                    } else {
                        self.power_confirm = Some((k, Instant::now()));
                        self.toast(if k == "restart" { "Press A again to restart" } else { "Press A again to power off" });
                    }
                }
                _ => self.toast("Use ◀ ▶ to change"),
            },
            Item::Setting(k) => match k {
                "accent" => {
                    self.cfg.follow_theme = !self.cfg.follow_theme;
                    self.cfg.save();
                    self.theme = Theme::load(self.cfg.follow_theme);
                }
                "wallpaper" => {
                    self.cfg.wallpaper = !self.cfg.wallpaper;
                    self.cfg.save();
                }
                "nextui" => self.act(Act::NextUI),
                _ => {}
            },
        }
    }
}

// ---------------------------------------------------------------- drawing

fn wallpaper(app: &mut App, folder: Option<&str>) -> Option<Pixmap> {
    if !app.cfg.wallpaper {
        return None;
    }
    match folder {
        Some(f) => app.theme.wallpaper(Some(f)).or_else(|| app.theme.wallpaper(None)),
        None => app.theme.wallpaper(None),
    }
}

/// How Home writes the date (Settings > Home Screen > Date format).
pub const DATE_FORMATS: [&str; 5] = ["Saturday, 12 December", "Sat 12 Dec", "12 December 2026", "12/12/2026", "2026-12-12"];

/// Today's date, written the way Settings says.
fn fmt_date(style: usize) -> String {
    let (wd, d, mo) = saranpod_ui::date();
    let (day, month) = (DAYS[wd as usize % 7], MONTHS[mo as usize % 12]);
    let y = saranpod_ui::year();
    match style {
        1 => format!("{} {d} {}", &day[..3], &month[..3]),
        2 => format!("{d} {month} {y}"),
        3 => format!("{d:02}/{:02}/{y}", mo + 1),
        4 => format!("{y}-{:02}-{d:02}", mo + 1),
        _ => format!("{day}, {d} {month}"),
    }
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// App icon (Cuscon / theme / letter tile) of size `s` with its top-left at (x, y).
fn draw_app_icon(g: &mut Gfx, app: &mut App, kind: &str, name: &str, x: f32, y: f32, s: f32) {
    if kind == "ui" && name == "music" {
        g.music_app_icon(x + s * 0.04, y + s * 0.04, s * 0.92);
        return;
    }
    if kind == "sys" {
        // console art from the NextUI theme, fitted (it isn't square)
        if let Some(img) = app.theme.icon(&format!("{SD}/Roms"), name) {
            let k = (s / img.width() as f32).min(s / img.height() as f32);
            let (iw, ih) = (img.width() as f32 * k, img.height() as f32 * k);
            g.image(&img, x + (s - iw) / 2.0, y + (s - ih) / 2.0, iw, ih, 0.0, 1.0);
            return;
        }
    }
    let img = match kind {
        "ui" => cus(app, "ui", name),
        "sys" => cus(app, "sys", &tag(name).unwrap_or_default()),
        _ => app_icon(app, name),
    };
    match img {
        Some(img) => g.image(&img, x, y, s, s, 0.0, 1.0),
        None => {
            g.pill(x, y, s, s, s * 0.24, 0xff3a3a40);
            let l: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            g.text(F::Bold, s * 0.46, &l, x + s / 2.0, y + s * 0.66, 0xffffffff, Align::Center);
        }
    }
}

/// The home screen: menu widget, music widget, battery + calendar widgets, and an
/// iPhone style dock of apps along the bottom.
/// "NOW PLAYING", or "BOOMBRICK · PLAYING" when another app is the one playing.
fn np_label(playing: bool, app: &str, saran: bool) -> String {
    let st = if playing { "PLAYING" } else { "PAUSED" };
    if saran || app.is_empty() {
        if playing { "NOW PLAYING".into() } else { "PAUSED".into() }
    } else {
        format!("{} · {st}", app.to_uppercase())
    }
}

fn draw_home(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    let wp = wallpaper(app, None);
    if let Some(a) = app.art.clone().filter(|_| wp.is_none() && !gfx::noir()) {
        g.blit(&gfx::backdrop(&a));
    } else {
        wd::backdrop(g, wp.as_ref(), accent, 0x40000000);
    }
    // no song: the music card is a big clock, so the small one in the status bar goes
    wd::status_bar(g, &app.sys, 48.0, W as f32 - 48.0, app.music.song.is_some());
    let _ = accent;

    // ---- menu: a title card and the list, or tiles and an actions card
    let (mx, my, mw, mh) = (32.0f32, 76.0f32, 404.0f32, home_h(app));
    let rects = menu_rects(app.cfg.tiles, mh);
    let date = fmt_date(app.cfg.datefmt);
    if !app.cfg.tiles {
        g.glass(mx, my, mw, 116.0, 36.0);
        // shrink a long title (or large text) to fit before cutting it
        let mut ts = 44.0;
        while ts > 30.0 && g.fonts.width(F::Bold, ts, &app.cfg.title) > mw - 60.0 {
            ts -= 2.0;
        }
        let title = g.fit(F::Bold, ts, &app.cfg.title, mw - 60.0);
        g.glass_text(F::Bold, ts, &title, mx + mw / 2.0, my + 62.0, 0xffffffff, Align::Center);
        g.text(F::Med, 23.0, &date, mx + mw / 2.0, my + 94.0, 0x99ffffff, Align::Center);
        g.glass(mx, my + 132.0, mw, mh - 132.0, 36.0);
        for (i, (t, glyph, _, icon)) in MENU.iter().enumerate() {
            let (rx, ry, rw, rh) = rects[i];
            let on = app.zone == Zone::Menu && app.menu_sel == i;
            if on {
                g.pill(rx, ry + 3.0, rw, rh - 6.0, (rh - 6.0) / 2.0, 0x33ffffff);
            }
            menu_icon(g, app, icon, glyph, rx + 16.0, ry + rh / 2.0 - 24.0, 48.0, accent);
            g.text(F::Semi, 29.0, t, rx + 84.0, ry + rh / 2.0 + 10.0, 0xffffffff, Align::Left);
            if on {
                g.chevron(rx + rw - 28.0, ry + rh / 2.0, 0xffffffff);
            }
        }
    } else {
        let gh = tiles_h(mh);
        g.glass(mx, my, mw, gh, 40.0);
        g.glass(mx, my + gh + 16.0, mw, mh - gh - 16.0, 40.0);
        for (i, (t, glyph, _, icon)) in MENU.iter().enumerate() {
            let (rx, ry, rw, rh) = rects[i];
            let on = app.zone == Zone::Menu && app.menu_sel == i;
            let power = i == 5;
            let r = saranpod_ui::gfx::card_radius(rw, rh, if power || rh < 100.0 { rh / 2.0 } else { 36.0 });
            g.pill(rx, ry, rw, rh, r, if on { 0x40ffffff } else { 0x14ffffff });
            if on {
                g.focus_card(rx, ry, rw, rh, r);
            }
            if rh > 100.0 {
                // a tile: big icon, name under it
                // icon and name as one block, centred in the tile
                let iy = ry + (rh - 116.0) / 2.0;
                menu_icon(g, app, icon, glyph, rx + rw / 2.0 - 38.0, iy, 76.0, accent);
                g.text(F::Semi, 26.0, t, rx + rw / 2.0, iy + 120.0, 0xffffffff, Align::Center);
            } else if power {
                // Power: a round button
                g.glyph("power", rx + rw / 2.0, ry + rh / 2.0, 34.0, 0xffffffff);
            } else {
                menu_icon(g, app, icon, glyph, rx + 14.0, ry + rh / 2.0 - 22.0, 44.0, accent);
                g.text(F::Semi, 26.0, t, rx + 70.0, ry + rh / 2.0 + 9.0, 0xffffffff, Align::Left);
            }
        }
    }

    // ---- music widget: fills the column when no widgets are pinned
    let pinned: Vec<String> = app.cfg.home.iter().take(2).cloned().collect();
    let (ux, uy) = (mx + mw + 20.0, my);
    let uw = W as f32 - 32.0 - ux;
    let uh = if pinned.is_empty() { mh } else { 320.0 };
    let xl = uh > 400.0;
    let card_focused = app.zone == Zone::Music;
    if card_focused {
        g.focus_card(ux, uy, uw, uh, 40.0);
    }
    // widget style: 0 Cover (blurred artwork), 1 Glass, 2 Minimal (no artwork, big type)
    let wstyle = app.widget_style;
    let noir = gfx::noir();
    match app.art_bg.clone().filter(|_| app.music.song.is_some() && wstyle == 0 && !noir) {
        Some(bg) => {
            g.shadow(ux, uy, uw, uh, 40.0, 2.0);
            g.image(&bg, ux, uy, uw, uh, 40.0, 1.0);
            g.pill(ux, uy, uw, uh, 40.0, 0x33000000);
        }
        None => g.glass(ux, uy, uw, uh, 40.0),
    }
    let st = app.music.clone();
    match st.song.clone() {
        Some(sg) => {
            let (tx, tw, ty, align, cs, ax, ay);
            if xl {
                cs = 250.0;
                ax = ux + (uw - cs) / 2.0;
                ay = uy + 34.0;
                tx = ux + uw / 2.0;
                tw = uw - 56.0;
                ty = ay + cs + 26.0;
                align = Align::Center;
            } else {
                cs = 176.0;
                ax = ux + 26.0;
                ay = uy + 26.0;
                tx = ax + cs + 22.0;
                tw = ux + uw - 24.0 - tx;
                ty = ay;
                align = Align::Left;
            }
            if wstyle == 2 {
                // Minimal: big type, no artwork
                let (mx2, mw2) = (ux + 30.0, uw - 60.0);
                let (ts, as_) = if xl { (50.0, 30.0) } else { (40.0, 26.0) };
                let top = uy + if xl { 120.0 } else { 40.0 };
                g.text(F::Semi, 18.0, &np_label(st.playing, &app.music_app, app.music_saran), mx2, top, accent, Align::Left);
                g.marquee(F::Bold, ts, &sg.title, mx2, top + ts + 14.0, mw2, 0xffffffff, Align::Left);
                let a = g.fit(F::Semi, as_, &sg.artist, mw2);
                g.text(F::Semi, as_, &a, mx2, top + ts + as_ + 26.0, 0xb3ffffff, Align::Left);
            } else {
            g.shadow(ax, ay, cs, cs, 20.0, 1.5);
            match app.art.clone() {
                Some(img) => g.image(&img, ax, ay, cs, cs, 20.0, 1.0),
                None => {
                    g.pill(ax, ay, cs, cs, 20.0, 0x33ffffff);
                    g.note(ax + cs / 2.0, ay + cs / 2.0, 70.0, 0x80ffffff);
                }
            }
            if !xl {
                g.text(F::Semi, 18.0, &np_label(st.playing, &app.music_app, app.music_saran), tx, ty + 22.0, accent, Align::Left);
            }
            g.marquee(F::Bold, 30.0, &sg.title, tx, ty + if xl { 24.0 } else { 68.0 }, tw, 0xffffffff, align);
            let a = g.fit(F::Semi, 24.0, &sg.artist, tw);
            g.text(F::Semi, 24.0, &a, tx, ty + if xl { 58.0 } else { 102.0 }, 0xb3ffffff, align);
            if !xl && !sg.album.is_empty() && sg.album != sg.title {
                let al = g.fit(F::Med, 21.0, &sg.album, tw);
                g.text(F::Med, 21.0, &al, tx, ty + 134.0, 0x80ffffff, Align::Left);
            }
            }
            let dur = st.duration.max(1.0);
            let (px, pw, py) = (ux + 26.0, uw - 52.0, uy + uh - if xl { 150.0 } else { 98.0 });
            // Noir: a hairline progress bar
            let bh = if noir { 4.0 } else { 7.0 };
            g.pill(px, py, pw, bh, bh / 2.0, if noir { 0x26ffffff } else { 0x33ffffff });
            g.pill(px, py, (pw * st.position.min(dur) / dur).max(bh), bh, bh / 2.0, if noir { 0xffffffff } else { 0xe6ffffff });
            g.text(F::Med, 19.0, &mmss(st.position), px, py + 30.0, 0x99ffffff, Align::Left);
            g.text(F::Med, 19.0, &format!("-{}", mmss(dur - st.position)), px + pw, py + 30.0, 0x99ffffff, Align::Right);
            let cy = uy + uh - if xl { 82.0 } else { 40.0 };
            let c = ux + uw / 2.0;
            if noir {
                // Noir: plain white controls, no buttons around them
                g.skip(c - 96.0, cy, 30.0, 0xffffffff, false);
                if st.playing {
                    g.pause(c, cy, 38.0, 0xffffffff);
                } else {
                    g.play(c + 4.0, cy, 42.0, 0xffffffff);
                }
                g.skip(c + 96.0, cy, 30.0, 0xffffffff, true);
            } else {
            // big cream play button + frosted round skip buttons
            g.circle(c - 100.0, cy, 28.0, 0x33ffffff);
            g.skip(c - 100.0, cy, 26.0, 0xffffffff, false);
            g.circle(c, cy, 36.0, 0xfff4efe6);
            if st.playing {
                g.pause(c, cy, 30.0, 0xff1c1c20);
            } else {
                g.play(c + 3.0, cy, 32.0, 0xff1c1c20);
            }
            g.circle(c + 100.0, cy, 28.0, 0x33ffffff);
            g.skip(c + 100.0, cy, 26.0, 0xffffffff, true);
            }
        }
        None => {
            // nothing to show: the card becomes a big clock
            let (cx, mid) = (ux + uw / 2.0, uy + uh / 2.0);
            let t = saranpod_ui::clock();
            let ap = saranpod_ui::ampm();
            let size = (uh * 0.34).min(uw * 0.3).min(170.0);
            let tw = g.fonts.width(F::Bold, size, &t) + if ap.is_empty() { 0.0 } else { 54.0 };
            g.glass_text(F::Bold, size, &t, cx - tw / 2.0, mid + size * 0.3, 0xffffffff, Align::Left);
            if !ap.is_empty() {
                g.text(F::Semi, 28.0, ap, cx + tw / 2.0, mid + size * 0.3, 0xb3ffffff, Align::Right);
            }
            let (wd_, d, mo) = saranpod_ui::date();
            g.text(F::Semi, 28.0, &fmt_date(app.cfg.datefmt), cx, mid + size * 0.3 + 56.0, 0xb3ffffff, Align::Center);
        }
    }

    // what A does on the card, shown while it is selected
    if card_focused && app.music.song.is_some() {
        let t = "Now Playing";
        let tw = g.fonts.width(F::Semi, 18.0, t);
        let (bw, bh) = (tw + 66.0, 34.0);
        let (bx, by) = (ux + uw - bw - 16.0, uy + 16.0);
        g.pill(bx, by, bw, bh, bh / 2.0, 0xe6ffffff);
        g.circle(bx + 18.0, by + bh / 2.0, 11.0, 0xff1c1c1e);
        g.text(F::Bold, 14.0, "A", bx + 18.0, by + bh / 2.0 + 5.0, 0xffffffff, Align::Center);
        g.text(F::Semi, 18.0, t, bx + 36.0, by + bh / 2.0 + 6.0, 0xff1c1c1e, Align::Left);
        g.text(F::Bold, 18.0, "›", bx + bw - 14.0, by + bh / 2.0 + 6.0, 0xff1c1c1e, Align::Center);
    }

    // ---- pinned widgets (chosen on the Widgets page); none pinned = no boxes
    if !pinned.is_empty() {
        let sy = uy + uh + 20.0;
        let sh = my + mh - sy;
        let n = pinned.len() as f32;
        let sw = (uw - 20.0 * (n - 1.0)) / n;
        for (k, w) in pinned.iter().enumerate() {
            let wx = ux + k as f32 * (sw + 20.0);
            if app.zone == Zone::Pin && app.pin_sel == k {
                g.focus_card(wx, sy, sw, sh, wradius(sw, sh));
            }
            draw_widget(g, app, w, wx, sy, sw, sh);
        }
    }
    page_dots(g, 1);

    // ---- dock: Music as a round glass button, the other apps in a pill beside it
    let docked = app.cfg.dock_list();
    let (round, pill, icons) = dock_layout(&app.dock, docked.len());
    if let Some((x, y, w, h)) = round {
        g.glass(x, y, w, h, w / 2.0);
    }
    let (px, py, pw, ph) = pill;
    if pw > 0.0 {
        g.glass(px, py, pw, ph, ph / 2.0);
    }
    let isz = 84.0f32;
    let pins = docked;
    for (k, &(x, y, _, _)) in icons.iter().enumerate() {
        if app.zone == Zone::Dock && app.dock_sel == k {
            g.pill(x - 8.0, y - 8.0, isz + 16.0, isz + 16.0, if round.is_some() && k == 0 { (isz + 16.0) / 2.0 } else { 28.0 }, 0x40ffffff);
        }
        match app.dock.get(k) {
            Some(&i) => {
                let (_, _, kind, icon) = DOCK[i];
                draw_app_icon(g, app, kind, icon, x, y, isz);
            }
            None => {
                if let Some(p) = pins.get(k - app.dock.len()) {
                    draw_app_icon(g, app, "app", &pak_name(p), x, y, isz);
                }
            }
        }
    }
    if app.zone == Zone::Dock {
        if let Some(&(x, y, _, _)) = icons.get(app.dock_sel) {
            let label = match app.dock.get(app.dock_sel) {
                Some(&i) => DOCK[i].0.to_string(),
                None => pins.get(app.dock_sel - app.dock.len()).map(|p| pak_name(p)).unwrap_or_default(),
            };
            let label = label.as_str();
            let cx = x + isz / 2.0;
            let w = g.fonts.width(F::Semi, 21.0, label) + 30.0;
            g.pill(cx - w / 2.0, y - 18.0 - 48.0, w, 38.0, 19.0, 0xe6202024);
            g.text(F::Semi, 21.0, label, cx, y - 18.0 - 22.0, 0xffffffff, Align::Center);
        }
    }
}

/// A menu entry's icon: the Music app's own, else the Cuscon icon, else a glyph.
fn menu_icon(g: &mut Gfx, app: &mut App, icon: &str, glyph: &str, x: f32, y: f32, sz: f32, accent: u32) {
    if icon == "music" {
        draw_app_icon(g, app, "ui", "music", x, y, sz);
    } else {
        match cus(app, "ui", icon) {
            Some(img) => g.image(&img, x, y, sz, sz, 0.0, 1.0),
            None => g.glyph(glyph, x + sz / 2.0, y + sz / 2.0, sz * 0.6, accent),
        }
    }
}

/// Where each MENU entry sits on Home, for drawing and for moving between them.
/// List: rows in the card under the title card. Tiles: Music, Files, Apps, Settings as
/// a 2×2 grid; Control Centre (a pill) and Power (round) in the card below.
/// Height of Home's two columns: down to the dock, or to the bottom edge when there is none.
fn home_h(app: &App) -> f32 {
    if app.cfg.dock_list().is_empty() { H as f32 - 76.0 - 32.0 } else { 536.0 }
}

/// Tiles style: height of the tiles card for columns `mh` tall (the actions card is under it).
fn tiles_h(mh: f32) -> f32 {
    mh - 132.0
}

fn menu_rects(tiles: bool, mh: f32) -> [Rect4; 6] {
    let (mx, my, mw) = (32.0f32, 76.0f32, 404.0f32);
    if !tiles {
        let rh = ((mh - 132.0 - 22.0) / 6.0).floor();
        let y0 = my + 132.0 + 11.0;
        std::array::from_fn(|i| (mx + 12.0, y0 + i as f32 * rh, mw - 24.0, rh))
    } else {
        let (t, gap) = (176.0, 20.0);
        let gh = tiles_h(mh);
        let th = (gh - 32.0 - gap) / 2.0; // taller tiles when there is room
        let tile = |c: f32, r: f32| (mx + 16.0 + c * (t + gap), my + 16.0 + r * (th + gap), t, th);
        let ay = my + gh + 16.0 + 20.0;
        // Music, Files, Control Centre, Apps, Settings, Power
        [tile(0.0, 0.0), tile(1.0, 0.0), (mx + 20.0, ay, 264.0, 76.0), tile(0.0, 1.0), tile(1.0, 1.0), (mx + mw - 20.0 - 76.0, ay, 76.0, 76.0)]
    }
}

/// The dock: (round Music button, pill, each icon's square): Saran's apps in DOCK order
/// of `dock`, then `pins` pinned apps.
fn dock_layout(dock: &[usize], pins: usize) -> (Option<Rect4>, Rect4, Vec<Rect4>) {
    let (isz, gap, dy, dh) = (84.0f32, 26.0f32, 628.0f32, 120.0f32);
    let music_first = dock.first() == Some(&0);
    let rest = dock.len() - music_first as usize + pins;
    let pw = if rest == 0 { 0.0 } else { rest as f32 * isz + (rest as f32 - 1.0) * gap + 48.0 };
    let total = pw + if music_first { dh + if rest > 0 { 20.0 } else { 0.0 } } else { 0.0 };
    let x0 = W as f32 / 2.0 - total / 2.0;
    let iy = dy + (dh - isz) / 2.0;
    let mut icons = vec![];
    let round = music_first.then(|| {
        icons.push((x0 + (dh - isz) / 2.0, iy, isz, isz));
        (x0, dy, dh, dh)
    });
    let px = x0 + if music_first { dh + 20.0 } else { 0.0 };
    for k in 0..rest {
        icons.push((px + 24.0 + k as f32 * (isz + gap), iy, isz, isz));
    }
    (round, (px, dy, pw, dh), icons)
}

fn item_row(app: &mut App, it: &Item) -> wd::Row {
    match it {
        Item::Rom(r) => {
            let icon = match app.theme.icon(&format!("{SD}/Roms"), &r.system) {
                Some(img) => Icon::Image(img, 10.0),
                None => Icon::Placeholder("games", 10.0),
            };
            let sys = r.system.split(" (").next().unwrap_or(&r.system).to_string();
            wd::Row::new(icon, r.name.clone()).sub(sys)
        }
        Item::System(s) => {
            let icon = match app.theme.icon(&format!("{SD}/Roms"), s) {
                Some(img) => Icon::Image(img, 10.0),
                None => Icon::Glyph("games"),
            };
            let n = std::fs::read_dir(format!("{SD}/Roms/{s}")).map(|r| r.filter_map(|x| x.ok()).filter(|x| !x.file_name().to_string_lossy().starts_with('.')).count()).unwrap_or(0);
            let title = s.split(" (").next().unwrap_or(s).to_string();
            wd::Row::new(icon, title).sub(if n == 0 { "No games yet".into() } else { format!("{n} game{}", if n == 1 { "" } else { "s" }) }).chevron(true)
        }
        Item::Collection(c) => wd::Row::new(Icon::Glyph("playlist"), c.clone()).chevron(true),
        Item::Sys(k) => sys_row(app, k),
        Item::File(_, name, dir, size) => {
            if *dir {
                wd::Row::new(Icon::Glyph("book"), name.clone()).sub("Folder").chevron(true)
            } else {
                wd::Row::new(Icon::Glyph("memo"), name.clone()).sub(human_size(*size))
            }
        }
        Item::Setting(k) => match *k {
            "accent" => wd::Row::new(Icon::Glyph("palette"), "Accent colour").sub(if app.cfg.follow_theme { "From your NextUI theme" } else { "SaranPod red" }),
            "wallpaper" => wd::Row::new(Icon::Glyph("photo"), "Theme wallpaper").sub(if app.cfg.wallpaper { "On" } else { "Off — SaranPod glass" }),
            "nextui" => wd::Row::new(Icon::Glyph("games"), "Open NextUI menu").sub("Its settings, game switcher and tools").chevron(true),
            _ => {
                let (b, c) = app.sys.battery();
                let ip = if app.stats.ip.is_empty() { "no Wi-Fi".to_string() } else { app.stats.ip.clone() };
                wd::Row::new(Icon::Glyph("info"), "Saran").sub(format!("TrimUI Brick · battery {b}%{} · {ip}", if c { " charging" } else { "" }))
            }
        },
    }
}

/// A Settings / Power row: name and current value.
fn sys_row(app: &mut App, k: &str) -> wd::Row {
    let st = saranpod_hw::load();
    let lvl = |v: i32, max: i32| format!("{v} of {max}  ·  ◀ ▶ to change");
    let onoff = |on: bool| if on { "On  ·  A to turn off" } else { "Off  ·  A to turn on" };
    match k {
        "brightness" => wd::Row::new(Icon::Glyph("sun"), "Brightness").sub(lvl(st.brightness, saranpod_hw::BRIGHTNESS_MAX)),
        "volume" => wd::Row::new(Icon::Glyph("speaker"), "Volume").sub(lvl(st.volume(), saranpod_hw::VOLUME_MAX)),
        "warmth" => wd::Row::new(Icon::Glyph("palette"), "Screen warmth").sub(format!(
            "{}  ·  ◀ ▶ to change",
            match st.colortemp {
                20 => "Neutral".to_string(),
                t if t < 20 => format!("Cooler {}", 20 - t),
                t => format!("Warmer {}", t - 20),
            }
        )),
        "wifi" => wd::Row::new(Icon::Glyph("wifi"), "Wi-Fi").sub(if st.wifi && !app.stats.ip.is_empty() { format!("On  ·  {}", app.stats.ip) } else { onoff(st.wifi).to_string() }),
        "bluetooth" => wd::Row::new(Icon::Glyph("bluetooth"), "Bluetooth").sub(onoff(st.bluetooth)),
        "screenoff" => wd::Row::new(Icon::Glyph("moon"), "Screen off").sub("Music keeps playing · power button wakes"),
        "restart" => wd::Row::new(Icon::Glyph("restart"), "Restart"),
        _ => wd::Row::new(Icon::Glyph("bolt"), "Power off"),
    }
}

impl App {
    /// ◀ ▶ on an adjustable Settings row. Returns true if it was one.
    fn adjust(&mut self, dx: i32) -> bool {
        let Some(Item::Sys(k)) = self.stack.last().and_then(|s| s.items.get(s.st.sel)).cloned() else { return false };
        match k {
            "brightness" => self.sys.set_brightness(self.sys.brightness() + dx),
            "volume" => self.sys.set_volume(self.sys.volume() + dx),
            "warmth" => {
                saranpod_hw::update(|s| s.colortemp = (s.colortemp + dx).clamp(0, saranpod_hw::COLORTEMP_MAX));
            }
            _ => return false,
        }
        true
    }
}

fn draw_screen(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    let (title, crumb, folder, side_art, n) = {
        let s = app.stack.last().unwrap();
        (s.title.clone(), s.crumb.clone(), s.folder.clone(), s.side_art, s.items.len())
    };
    let wp = wallpaper(app, folder.as_deref());
    wd::backdrop(g, wp.as_ref(), accent, 0x59000000);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    wd::header(g, &title, &crumb, true, accent, None, if n > 0 { Some(n) } else { None });
    let items = app.stack.last().unwrap().items.clone();
    let rows: Vec<wd::Row> = items.iter().map(|it| item_row(app, it)).collect();
    let mut card = wd::card_rect();
    if side_art {
        card.2 = 560.0;
        // big console art for the selected system, like NextUI themes
        let sel = app.stack.last().unwrap().st.sel;
        if let Some(Item::System(s)) = items.get(sel) {
            if let Some(img) = app.theme.icon(&format!("{SD}/Roms"), s) {
                let (ax, ay, aw, ah) = (card.0 + card.2 + 24.0, card.1, W as f32 - 32.0 - (card.0 + card.2 + 24.0), card.3);
                let k = (aw / img.width() as f32).min(ah / img.height() as f32);
                let (iw, ih) = (img.width() as f32 * k, img.height() as f32 * k);
                g.image(&img, ax + (aw - iw) / 2.0, ay + (ah - ih) / 2.0, iw, ih, 0.0, 1.0);
            }
        }
    }
    let empty = match title.as_str() {
        "Recently Played" => "Nothing played yet",
        "Collections" => "No collections yet",
        _ => "Nothing here yet",
    };
    let st = &mut app.stack.last_mut().unwrap().st;
    wd::list(g, accent, &rows, st, card, empty);
    wd::hints(g, &[("MENU", "Home"), ("SELECT", "Control")], &[("B", "Back"), ("A", "Open")]);
}

/// App Library: category folders (2×2 icon previews), or the icon grid of one category.
fn draw_library(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    let wp = wallpaper(app, None);
    wd::backdrop(g, wp.as_ref(), accent, 0x66000000);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    let lib = app.lib.as_ref().unwrap();
    let cats = lib.cats.clone();
    let (sel, open) = (lib.sel, lib.open);
    let total: usize = cats.iter().map(|c| c.1.len()).sum();
    match open {
        None => {
            // iOS: a glass "search" bar that says App Library
            let _ = total;
            page_dots(g, 2);
            let (bx, bw) = (180.0f32, W as f32 - 360.0);
            g.glass(bx, 74.0, bw, 62.0, 31.0);
            let tw = g.fonts.width(F::Semi, 28.0, "App Library");
            g.glyph("search", W as f32 / 2.0 - tw / 2.0 - 26.0, 105.0, 30.0, 0xffffffff);
            g.text(F::Semi, 28.0, "App Library", W as f32 / 2.0 - tw / 2.0 + 4.0, 115.0, 0xffffffff, Align::Left);
            let (tw, gap, rowh) = (210.0f32, 40.0f32, 270.0f32);
            let x0 = (W as f32 - (LIB_COLS as f32 * tw + (LIB_COLS as f32 - 1.0) * gap)) / 2.0;
            let first_row = (sel / LIB_COLS).saturating_sub(1);
            for (i, (name, list)) in cats.iter().enumerate() {
                let (r, c) = (i / LIB_COLS, i % LIB_COLS);
                if r < first_row || r > first_row + 1 {
                    continue;
                }
                let x = x0 + c as f32 * (tw + gap);
                let y = 182.0 + (r - first_row) as f32 * rowh;
                let on = i == sel;
                if on {
                    g.focus_card(x, y, tw, tw, 40.0);
                }
                g.glass(x, y, tw, tw, 40.0);
                // iOS folder: 3 big icons, and the 4th corner holds a mini 2×2 of the rest
                let (isz, pad) = (78.0f32, 18.0f32);
                let step = tw - 2.0 * pad - isz;
                let big = if list.len() > 4 { 3 } else { list.len() };
                let slot = |k: usize| (x + pad + (k % 2) as f32 * step, y + pad + (k / 2) as f32 * step);
                let draw_one = |g: &mut Gfx, app: &mut App, e: &AppEntry, ix: f32, iy: f32, sz: f32| match e.1.strip_prefix("sys:") {
                    Some(f) => draw_app_icon(g, app, "sys", f, ix, iy, sz),
                    None => draw_app_icon(g, app, "app", &pak_name(&e.1), ix, iy, sz),
                };
                for k in 0..big {
                    let (ix, iy) = slot(k);
                    draw_one(g, app, &list[k], ix, iy, isz);
                }
                if list.len() > 4 {
                    let (ix, iy) = slot(3);
                    let m = (isz - 8.0) / 2.0;
                    for (j, e) in list.iter().skip(3).take(4).enumerate() {
                        draw_one(g, app, e, ix + (j % 2) as f32 * (m + 8.0), iy + (j / 2) as f32 * (m + 8.0), m);
                    }
                }
                let label = g.fit(F::Semi, 24.0, name, tw + 30.0);
                g.text(F::Semi, 24.0, &label, x + tw / 2.0, y + tw + 34.0, if on { 0xffffffff } else { 0xccffffff }, Align::Center);
            }
            wd::hints(g, &[("MENU", "Home")], &[("B", "Back"), ("A", "Open")]);
        }
        Some((ci, ai)) => {
            let (name, list) = &cats[ci];
            wd::header(g, name, "‹ App Library", true, accent, None, Some(list.len()));
            let cw = (W as f32 - 64.0) / GRID_COLS as f32;
            let (isz, rowh) = (112.0f32, 178.0f32);
            let first_row = (ai / GRID_COLS).saturating_sub(2);
            for (i, (an, cmd)) in list.iter().enumerate() {
                let (r, c) = (i / GRID_COLS, i % GRID_COLS);
                if r < first_row || r > first_row + 2 {
                    continue;
                }
                let cx = 32.0 + c as f32 * cw + cw / 2.0;
                let y = 180.0 + (r - first_row) as f32 * rowh;
                if i == ai {
                    g.pill(cx - cw / 2.0 + 8.0, y - 10.0, cw - 16.0, rowh - 6.0, 30.0, 0x33ffffff);
                }
                match cmd.strip_prefix("sys:") {
                    Some(f) => draw_app_icon(g, app, "sys", f, cx - isz / 2.0, y, isz),
                    None => draw_app_icon(g, app, "app", &pak_name(cmd), cx - isz / 2.0, y, isz),
                }
                let l = g.fit(F::Semi, 22.0, an, cw - 20.0);
                g.text(F::Semi, 22.0, &l, cx, y + isz + 34.0, 0xffffffff, Align::Center);
            }
            // Y pins the highlighted app to the dock; X opens its menu (consoles have neither)
            match list.get(ai).filter(|(_, c)| !c.starts_with("sys:")) {
                Some((an, c)) => {
                    let pinned = app.cfg.pins.contains(c);
                    let y = if pinned { "Unpin" } else { "Pin to dock" };
                    match app.lib.as_ref().and_then(|l| l.menu) {
                        Some((opt, asked)) => {
                            // the app menu: a small card in the middle
                            g.rect(0.0, 0.0, W as f32, H as f32, 0x99000000);
                            let opts = app_menu(pinned);
                            let (mw, rh) = (440.0f32, 64.0f32);
                            let mh = 84.0 + rh * opts.len() as f32 + 16.0;
                            let (mx, my) = (W as f32 / 2.0 - mw / 2.0, H as f32 / 2.0 - mh / 2.0);
                            g.glass(mx, my, mw, mh, 32.0);
                            g.pill(mx, my, mw, mh, 32.0, 0xd9101012);
                            let t = g.fit(F::Bold, 28.0, an, mw - 60.0);
                            g.text(F::Bold, 28.0, &t, mx + 30.0, my + 54.0, 0xffffffff, Align::Left);
                            for (i, o) in opts.iter().enumerate() {
                                let y = my + 84.0 + i as f32 * rh;
                                if i == opt {
                                    g.pill(mx + 12.0, y + 4.0, mw - 24.0, rh - 8.0, 16.0, 0x33ffffff);
                                }
                                let (label, col) = match i {
                                    2 if asked => ("Press A again to delete", 0xffff453a),
                                    2 => (*o, 0xffff453a),
                                    _ => (*o, 0xffffffff),
                                };
                                g.text(F::Semi, 25.0, label, mx + 32.0, y + rh / 2.0 + 9.0, col, Align::Left);
                            }
                            wd::hints(g, &[], &[("B", "Close"), ("A", "Choose")]);
                        }
                        None => wd::hints(g, &[("MENU", "Home"), ("Y", y), ("X", "Options")], &[("B", "Back"), ("A", "Open")]),
                    }
                }
                None => wd::hints(g, &[("MENU", "Home")], &[("B", "Back"), ("A", "Open")]),
            }
        }
    }
}

/// Page dots used to sit in the middle of the status bar; the headphones pill has that place now.
fn page_dots(_g: &mut Gfx, _cur: usize) {}

fn gb(v: f64) -> String {
    if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// (hour, minute, second) at UTC offset `off` seconds; None = local time.
fn time_at(off: Option<i64>) -> (i32, i32, i32, i64) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let local_off = tm.tm_gmtoff;
        if let Some(o) = off {
            let t2 = t + o as libc::time_t;
            libc::gmtime_r(&t2, &mut tm);
        }
        (tm.tm_hour, tm.tm_min, tm.tm_sec, local_off)
    }
}

/// City code of the device's time zone (Australia/Brisbane → BRI).
fn local_city() -> String {
    std::fs::read_link("/tmp/localtime")
        .or_else(|_| std::fs::read_link("/etc/localtime"))
        .ok()
        .and_then(|p| p.file_name().map(|f| f.to_string_lossy().replace('_', " ")))
        .map(|c| c.chars().take(3).collect::<String>().to_uppercase())
        .unwrap_or_else(|| "HOME".into())
}

/// iOS 27 clock widget: white face, ring of second ticks, huge black digits.
fn clock_face(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, city: &str, off: Option<i64>, clock12: bool) {
    g.shadow(x, y, w, h, wradius(w, h), 1.5);
    g.pill(x, y, w, h, wradius(w, h), 0xfff7f7f5);
    let (hh, mm, ss, local_off) = time_at(off);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (a, b) = (w / 2.0 - 12.0, h / 2.0 - 12.0);
    for k in 0..60 {
        let th = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * k as f32 / 60.0;
        let (c, s) = (th.cos(), th.sin());
        // point on a squircle, so the ring follows the rounded corners
        let n = 4.0f32;
        let r = 1.0 / ((c.abs() / a).powf(n) + (s.abs() / b).powf(n)).powf(1.0 / n);
        let len = if k % 5 == 0 { 15.0 } else { 11.0 };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(cx + c * r, cy + s * r);
        pb.line_to(cx + c * (r - len), cy + s * (r - len));
        let col = if k <= ss as usize { 0xff1c1c1e } else { 0x40000000 };
        if let Some(path) = pb.finish() {
            g.px.stroke_path(&path, &gfx::paint(col), &tiny_skia::Stroke { width: 2.6, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
    }
    let h12 = if clock12 { (hh + 11) % 12 + 1 } else { hh };
    let t = format!("{h12}:{mm:02}");
    let size = (h * 0.38).min(w * 0.3);
    g.text(F::Semi, 19.0, city, cx, y + h * 0.3, 0xff8e8e93, Align::Center);
    g.text(F::Bold, size, &t, cx, cy + size * 0.36, 0xff000000, Align::Center);
    if let Some(o) = off {
        let d = (o - local_off) / 60;
        let sign = if d < 0 { "-" } else { "+" };
        g.text(F::Semi, 18.0, &format!("{sign}{}:{:02}", d.abs() / 60, d.abs() % 60), cx, y + h * 0.84, 0xff8e8e93, Align::Center);
    }
}

/// Corner radius for a widget of this size (squircle-ish, like iOS / macOS widgets).
fn wradius(w: f32, h: f32) -> f32 {
    (w.min(h) * 0.17).clamp(28.0, 46.0)
}

/// Analog clock on a white squircle (like the macOS / iOS clock widget).
fn analog_face(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let rr = wradius(w, h);
    g.shadow(x, y, w, h, rr, 1.5);
    g.pill(x, y, w, h, rr, 0xfff7f7f5);
    let (hh, mm, ss, _) = time_at(None);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let r = h.min(w) / 2.0 - 18.0;
    for k in 1..=12 {
        let th = -FRAC_PI_2 + TAU * k as f32 / 12.0;
        let fs = r * 0.2;
        g.text(F::Semi, fs, &k.to_string(), cx + th.cos() * r * 0.82, cy + th.sin() * r * 0.82 + fs * 0.36, 0xff1c1c1e, Align::Center);
    }
    for k in 0..60 {
        if k % 5 == 0 {
            continue;
        }
        let th = -FRAC_PI_2 + TAU * k as f32 / 60.0;
        g.circle(cx + th.cos() * r * 0.98, cy + th.sin() * r * 0.98, 1.3, 0x66000000);
    }
    let hand = |g: &mut Gfx, frac: f32, len: f32, width: f32, col: u32, tail: f32| {
        let th = -FRAC_PI_2 + TAU * frac;
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(cx - th.cos() * tail, cy - th.sin() * tail);
        pb.line_to(cx + th.cos() * len, cy + th.sin() * len);
        if let Some(path) = pb.finish() {
            g.px.stroke_path(&path, &gfx::paint(col), &tiny_skia::Stroke { width, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
    };
    let (h_, m_, s_) = (hh as f32, mm as f32, ss as f32);
    hand(g, ((h_ % 12.0) + m_ / 60.0) / 12.0, r * 0.5, 7.0, 0xff1c1c1e, 0.0);
    hand(g, (m_ + s_ / 60.0) / 60.0, r * 0.78, 5.0, 0xff1c1c1e, 0.0);
    hand(g, s_ / 60.0, r * 0.86, 2.2, 0xffff9500, r * 0.16);
    g.circle(cx, cy, 6.0, 0xffff9500);
    g.circle(cx, cy, 2.5, 0xfff7f7f5);
}

/// Month grid calendar (macOS widget style): red month, weekday initials, today in a white disc.
fn month_grid(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
    let (tm, now): (libc::tm, i64) = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm, t as i64)
    };
    let _ = now;
    let today = tm.tm_mday;
    let first_wd = ((tm.tm_wday - (today - 1) % 7) + 7) % 7;
    let year = tm.tm_year + 1900;
    let mon = tm.tm_mon;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let ndays = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][mon as usize];
    let pad = 22.0;
    let (gx, gw) = (x + pad, w - 2.0 * pad);
    let cell = gw / 7.0;
    g.text(F::Bold, 20.0, &MONTHS[mon as usize].to_uppercase(), gx + 2.0, y + 38.0, if gfx::noir() { 0xffffffff } else { 0xffff3b30 }, Align::Left);
    let rows = ((first_wd + ndays + 6) / 7) as f32;
    let gy = y + 64.0;
    let rh = (y + h - 16.0 - (gy + 22.0)) / rows;
    for (k, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        g.text(F::Bold, 14.0, d, gx + cell * (k as f32 + 0.5), gy + 6.0, 0x80ffffff, Align::Center);
    }
    let fs = (rh * 0.55).min(18.0);
    for day in 1..=ndays {
        let i = first_wd + day - 1;
        let (r, c) = ((i / 7) as f32, (i % 7) as f32);
        let (cx, cy) = (gx + cell * (c + 0.5), gy + 22.0 + rh * (r + 0.5));
        if day == today {
            g.circle(cx, cy, (rh * 0.5).min(cell * 0.5) - 1.0, 0xffffffff);
            g.text(F::Bold, fs, &day.to_string(), cx, cy + fs * 0.36, 0xff1c1c1e, Align::Center);
        } else {
            let col = if c == 0.0 || c == 6.0 { 0x8cffffff } else { 0xffffffff };
            g.text(F::Semi, fs, &day.to_string(), cx, cy + fs * 0.36, col, Align::Center);
        }
    }
}

/// One widget, drawn to fit the rect (used on Home and on the Widgets page).
fn draw_widget(g: &mut Gfx, app: &mut App, kind: &str, x: f32, y: f32, w: f32, h: f32) {
    let accent = app.theme.accent;
    let rr = wradius(w, h);
    let noir = gfx::noir();
    // Noir keeps colour only for warnings: everything else is white
    let c = |col: u32| if noir { 0xffffffff } else { col };
    if apps::is_app(kind) {
        g.glass(x, y, w, h, rr);
        app.apps.tile(g, kind, x, y, w, h);
        return;
    }
    if kind == "clock" && noir {
        noir_clock(g, x, y, w, h, rr);
        return;
    }
    if kind == "clock" || kind == "world" {
        let (city, off) = if kind == "clock" { (local_city(), None) } else { ("CHE".to_string(), Some(5 * 3600 + 1800)) };
        clock_face(g, x, y, w, h, &city, off, app.cfg.clock12);
        return;
    }
    if kind == "analog" {
        analog_face(g, x, y, w, h);
        return;
    }
    g.glass(x, y, w, h, rr);
    let cx = x + w / 2.0;
    let st = app.stats.clone();
    match kind {
        "battery" => {
            let (pct, chg) = app.sys.battery();
            let (bcy, br) = (y + h * 0.44, (h * 0.3).min(w * 0.3));
            g.arc(cx, bcy, br, 0.0, std::f32::consts::TAU, 12.0, 0x33ffffff);
            let col = if pct <= 20 && !chg { 0xffff3b30 } else { c(0xff34c759) };
            g.arc(cx, bcy, br, -std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * pct.min(100) as f32 / 100.0, 12.0, col);
            g.text(F::Bold, 34.0, &format!("{pct}%"), cx, bcy + 12.0, 0xffffffff, Align::Center);
            g.text(F::Med, 20.0, if chg { "Charging" } else { "Battery" }, cx, y + h - 18.0, 0x99ffffff, Align::Center);
        }
        "calendar" if h >= 200.0 && w >= 200.0 => {
            if w > h * 1.6 {
                // medium: big date on the left, the month on the right
                let (wd_, d, _) = saranpod_ui::date();
                let lw = w * 0.38;
                g.text(F::Bold, 20.0, &DAYS[wd_ as usize % 7].to_uppercase(), x + 26.0, y + 44.0, c(0xffff3b30), Align::Left);
                g.text(F::Bold, h * 0.42, &d.to_string(), x + 22.0, y + h * 0.62, 0xffffffff, Align::Left);
                month_grid(g, x + lw - 10.0, y, w - lw + 10.0, h);
            } else {
                month_grid(g, x, y, w, h);
            }
        }
        "glass" => {
            // big Liquid Glass time, like the laptop's glass-text clock
            let t = saranpod_ui::clock();
            let size = (h * 0.42).min(w * 0.32);
            g.glass_text(F::Bold, size, &t, cx, y + h * 0.5 + size * 0.36, 0xffffffff, Align::Center);
            let (wd_, d, mo) = saranpod_ui::date();
            let date = if w < 300.0 {
                format!("{} {} {}", &DAYS[wd_ as usize % 7][..3], d, &MONTHS[mo as usize % 12][..3])
            } else {
                format!("{}, {} {}", DAYS[wd_ as usize % 7], d, MONTHS[mo as usize % 12])
            };
            g.text(F::Semi, 20.0, &date, cx, y + h - 26.0, 0xb3ffffff, Align::Center);
        }
        "calendar" => {
            let (wd_, d, mo) = saranpod_ui::date();
            g.text(F::Semi, 22.0, &DAYS[wd_ as usize % 7].to_uppercase(), cx, y + 44.0, accent, Align::Center);
            g.glass_text(F::Bold, h * 0.5, &d.to_string(), cx, y + h * 0.74, 0xffffffff, Align::Center);
            g.text(F::Med, 20.0, MONTHS[mo as usize % 12], cx, y + h - 18.0, 0x99ffffff, Align::Center);
        }
        "clock" => {
            let t = saranpod_ui::clock();
            let ap = saranpod_ui::ampm();
            let size = (h * 0.36).min(w * 0.26);
            let tw = g.fonts.width(F::Bold, size, &t) + if ap.is_empty() { 0.0 } else { 44.0 };
            g.text(F::Bold, size, &t, cx - tw / 2.0, y + h * 0.56, 0xffffffff, Align::Left);
            if !ap.is_empty() {
                g.text(F::Semi, 20.0, ap, cx + tw / 2.0, y + h * 0.56, 0xb3ffffff, Align::Right);
            }
            let (wd_, d, mo) = saranpod_ui::date();
            g.text(F::Med, 21.0, &format!("{} {} {}", &DAYS[wd_ as usize % 7][..3], d, &MONTHS[mo as usize % 12][..3]), cx, y + h - 22.0, 0x99ffffff, Align::Center);
        }
        "status" => {
            // everything at a glance: a row each for battery, Wi-Fi, sound and storage
            let (pct, chg) = app.sys.battery();
            let (_, name) = app.sys.audio_out();
            let wifi = app.sys.wifi();
            let free = if st.sd_total > 0.0 { format!("{} GB free", gb(st.sd_free)) } else { "No SD card".into() };
            let rows: [(&str, String, String, u32); 4] = [
                ("bolt", "Battery".into(), if chg { format!("{pct}% · charging") } else { format!("{pct}%") }, if pct <= 20 && !chg { 0xffff3b30 } else { c(0xff34c759) }),
                ("wifi", "Wi-Fi".into(), if wifi { if st.ip.is_empty() { "Connected".into() } else { st.ip.clone() } } else { "Off".into() }, if wifi { c(0xff0a84ff) } else { 0x33ffffff }),
                (app.sys.audio_icon(), "Sound".into(), name.clone(), c(0xff5e5ce6)),
                ("server", "Storage".into(), free, c(0xffff9f0a)),
            ];
            let n = if h < 260.0 { 2 } else { 4 };
            let rh = (h - 28.0) / n as f32;
            for (i, (icon, label, val, col)) in rows.iter().take(n).enumerate() {
                let ry = y + 14.0 + rh * i as f32;
                let r = (rh * 0.3).min(22.0);
                let icx = x + 24.0 + r;
                g.circle(icx, ry + rh / 2.0, r, *col);
                g.glyph(icon, icx, ry + rh / 2.0, r * 1.1, if noir && *col != 0x33ffffff { 0xff000000 } else { 0xffffffff });
                let tx = icx + r + 16.0;
                g.text(F::Med, 18.0, label, tx, ry + rh / 2.0 - 4.0, 0x99ffffff, Align::Left);
                let v = g.fit(F::Semi, 21.0, val, x + w - 20.0 - tx);
                g.text(F::Semi, 21.0, &v, tx, ry + rh / 2.0 + 20.0, 0xffffffff, Align::Left);
            }
        }
        "storage" => {
            g.text(F::Semi, 22.0, "Storage", x + 24.0, y + 40.0, 0xffffffff, Align::Left);
            let (bx, bw) = (x + 24.0, w - 48.0);
            // one row per storage: name, "free of total", used bar
            let row = |g: &mut Gfx, yy: f32, label: &str, free: f64, total: f64, c: u32| {
                g.text(F::Med, 19.0, label, bx, yy, 0xb3ffffff, Align::Left);
                let val = if total > 0.0 { format!("{} GB free of {}", gb(free), gb(total)) } else { "Not found".into() };
                g.text(F::Semi, 19.0, &val, bx + bw, yy, 0xffffffff, Align::Right);
                let used = if total > 0.0 { (1.0 - free / total) as f32 } else { 0.0 };
                g.pill(bx, yy + 10.0, bw, 7.0, 3.5, 0x33ffffff);
                g.pill(bx, yy + 10.0, (bw * used.clamp(0.0, 1.0)).max(7.0), 7.0, 3.5, if used > 0.9 { 0xffff9f0a } else { c });
            };
            row(g, y + h * 0.42, "Internal", st.int_free, st.int_total, c(0xff0a84ff));
            row(g, y + h * 0.68, "SD card", st.sd_free, st.sd_total, c(0xff30d158));
        }
        "wifi" => {
            let on = app.sys.wifi();
            let r = (h * 0.17).min(36.0);
            let cy = y + h * 0.36;
            g.circle(cx, cy, r, if on { c(0xff0a84ff) } else { 0x33ffffff });
            g.glyph("wifi", cx, cy, r * 0.95, if on && noir { 0xff000000 } else { 0xffffffff });
            g.text(F::Semi, 23.0, if on { "Connected" } else { "Not connected" }, cx, y + h * 0.72, 0xffffffff, Align::Center);
            let ip = if on && !st.ip.is_empty() { st.ip.clone() } else { "Wi-Fi".into() };
            g.text(F::Med, 18.0, &ip, cx, y + h - 18.0, 0x99ffffff, Align::Center);
        }
        _ => {
            // system
            g.text(F::Semi, 22.0, "System", x + 24.0, y + 40.0, 0xffffffff, Align::Left);
            let (bx, bw) = (x + 24.0, w - 48.0);
            let row = |g: &mut Gfx, yy: f32, label: &str, val: String, frac: f32, c: u32| {
                g.text(F::Med, 19.0, label, bx, yy, 0xb3ffffff, Align::Left);
                g.text(F::Semi, 19.0, &val, bx + bw, yy, 0xffffffff, Align::Right);
                g.pill(bx, yy + 10.0, bw, 7.0, 3.5, 0x33ffffff);
                g.pill(bx, yy + 10.0, (bw * frac.clamp(0.0, 1.0)).max(7.0), 7.0, 3.5, c);
            };
            row(g, y + h * 0.42, "Memory", format!("{:.0}%", st.mem_pct), st.mem_pct / 100.0, c(0xff30d158));
            row(g, y + h * 0.68, "Temperature", format!("{:.0}°C", st.temp), st.temp / 90.0, if st.temp > 70.0 { 0xffff9f0a } else { c(0xff64d2ff) });
            let (hh, mm) = (st.uptime / 3600, st.uptime / 60 % 60);
            g.text(F::Med, 18.0, &format!("Up {hh}h {mm}m"), bx, y + h - 16.0, 0x80ffffff, Align::Left);
        }
    }
}

/// Noir clock: a black card with minute ticks around its edge, like a watch bezel, and a
/// big light time in the middle.
fn noir_clock(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, rr: f32) {
    g.glass(x, y, w, h, rr);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    // ticks on a rounded square (a superellipse), pointing at the centre
    let (a, b) = (w / 2.0 - 14.0, h / 2.0 - 14.0);
    let n = 4.0f32;
    for i in 0..60 {
        let t = i as f32 / 60.0 * std::f32::consts::TAU;
        let (cs, sn) = (t.cos(), t.sin());
        let r = ((cs / a).abs().powf(n) + (sn / b).abs().powf(n)).powf(-1.0 / n);
        let major = i % 5 == 0;
        let len = if major { 12.0 } else { 7.0 };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(cx + cs * r, cy + sn * r);
        pb.line_to(cx + cs * (r - len), cy + sn * (r - len));
        if let Some(p) = pb.finish() {
            let st = tiny_skia::Stroke { width: if major { 2.5 } else { 1.5 }, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
            g.px.stroke_path(&p, &gfx::paint(if major { 0xe6ffffff } else { 0x73ffffff }), &st, tiny_skia::Transform::identity(), None);
        }
    }
    let t = saranpod_ui::clock();
    let size = ((h - 60.0) * 0.62).min((w - 60.0) * 0.36);
    g.text(F::Med, size, &t, cx, cy + size * 0.36, 0xffffffff, Align::Center);
}

/// Widgets page: every widget (A puts it on / takes it off the Home screen).
/// Its settings live in Settings → Home Screen.
fn draw_widgets_page(g: &mut Gfx, app: &mut App, sel: usize) {
    let accent = app.theme.accent;
    let wp = wallpaper(app, None);
    wd::backdrop(g, wp.as_ref(), accent, 0x66000000);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    page_dots(g, 0);
    // square cells, 4 a row, two rows on screen; the page scrolls a row at a time
    let slots = wslots(app.cfg.clocks);
    let rows = slots.last().map(|s| s.1 + 1).unwrap_or(1);
    if let Some(cur) = slots.iter().find(|s| s.0 == sel) {
        let r = cur.1;
        if r < app.wscroll {
            app.wscroll = r;
        } else if r > app.wscroll + 1 {
            app.wscroll = r - 1;
        }
    }
    app.wscroll = app.wscroll.min(rows.saturating_sub(2));
    let (m, gap) = (28.0f32, 22.0f32);
    let cell = (W as f32 - 2.0 * m - gap * (WCOLS as f32 - 1.0)) / WCOLS as f32;
    let top = 76.0 + (628.0 - 76.0 - (2.0 * cell + gap)) / 2.0;
    for &(i, r, c, span) in &slots {
        if r < app.wscroll || r > app.wscroll + 1 {
            continue;
        }
        let key = WIDGETS[i].0;
        let x = m + c as f32 * (cell + gap);
        let y = top + (r - app.wscroll) as f32 * (cell + gap);
        let cw = cell * span as f32 + gap * (span as f32 - 1.0);
        if sel == i {
            g.focus_card(x, y, cw, cell, wradius(cw, cell));
        }
        draw_widget(g, app, key, x, y, cw, cell);
        if app.cfg.home.iter().any(|h| h == key) {
            // small green check badge on the corner, like iOS selection
            let (bx, by) = (x + cw - 10.0, y + 10.0);
            g.circle(bx, by, 17.0, 0xff1c1c20);
            g.circle(bx, by, 14.0, 0xff34c759);
            g.text(F::Bold, 17.0, "✓", bx, by + 6.0, 0xffffffff, Align::Center);
        }
    }
    // scroll position: small dots on the right edge (only when there is more to see)
    if rows > 2 {
        for r in 0..rows - 1 {
            let on = r == app.wscroll;
            g.pill(W as f32 - 13.0, top + cell - 20.0 + r as f32 * 26.0, 6.0, if on { 20.0 } else { 6.0 }, 3.0, if on { 0xe6ffffff } else { 0x59ffffff });
        }
    }
    let add = if sel < NW && app.cfg.home.iter().any(|h| h == WIDGETS[sel].0) { "Remove from Home" } else { "Add to Home" };
    if sel < NW && apps::is_app(WIDGETS[sel].0) {
        wd::hints(g, &[("Y", add)], &[("B", "Back"), ("A", "Open")]);
    } else {
        wd::hints(g, &[("▶", "Home")], &[("B", "Back"), ("A", add)]);
    }
}

// ---------------------------------------------------------------- Control Centre (iOS 27)

const CC_U: f32 = 120.0;
const CC_GAP: f32 = 24.0;

/// Control Centre tiles: (id, x, y, w, h) on a 6-column grid of 120 px units.
fn cc_items() -> Vec<(&'static str, f32, f32, f32, f32)> {
    let x0 = (W as f32 - (6.0 * CC_U + 5.0 * CC_GAP)) / 2.0;
    let y0 = 150.0;
    let col = |c: f32| x0 + c * (CC_U + CC_GAP);
    let big = 2.0 * CC_U + CC_GAP;
    let y1 = y0 + big + CC_GAP;
    vec![
        ("conn", col(0.0), y0, big, big),
        ("media", col(2.0), y0, big, big),
        ("bright", col(4.0), y0, CC_U, big),
        ("vol", col(5.0), y0, CC_U, big),
        ("audio", col(0.0), y1, big, CC_U),
        ("restart", col(2.0), y1, CC_U, CC_U),
        ("power", col(3.0), y1, CC_U, CC_U),
        ("sleep", col(4.0), y1, CC_U, CC_U),
        ("settings", col(5.0), y1, CC_U, CC_U),
    ]
}

/// Move focus to the nearest tile in a direction.
fn cc_move(sel: usize, dx: i32, dy: i32) -> Option<usize> {
    let r: Vec<Rect4> = cc_items().iter().map(|&(_, x, y, w, h)| (x, y, w, h)).collect();
    geo_move(&r, sel, dx, dy)
}

type Rect4 = (f32, f32, f32, f32);

/// Free D-pad movement: from rect `sel`, jump to the nearest rect in the pressed direction.
/// Rects that overlap along the other axis win (straight line first), then the closest.
fn geo_move(rects: &[Rect4], sel: usize, dx: i32, dy: i32) -> Option<usize> {
    let &(x, y, w, h) = rects.get(sel)?;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    rects
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != sel)
        .filter_map(|(i, &(x2, y2, w2, h2))| {
            let (ex, ey) = (x2 + w2 / 2.0 - cx, y2 + h2 / 2.0 - cy);
            // gap between the edges along the direction of travel
            let (main, gap, overlap, side) = if dx != 0 {
                let gap = if dx > 0 { x2 - (x + w) } else { x - (x2 + w2) };
                (ex * dx as f32, gap, (y2 < y + h && y2 + h2 > y), ey.abs())
            } else {
                let gap = if dy > 0 { y2 - (y + h) } else { y - (y2 + h2) };
                (ey * dy as f32, gap, (x2 < x + w && x2 + w2 > x), ex.abs())
            };
            (main > 4.0 && gap > -10.0).then_some((i, gap.max(0.0) + side * if overlap { 0.5 } else { 2.5 } + if overlap { 0.0 } else { 400.0 }))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Everything you can select on Home, in screen space: menu rows, the music card, dock icons.
fn home_targets(app: &App) -> Vec<(Zone, usize, Rect4)> {
    let (mx, my, mw, mh) = (32.0f32, 76.0f32, 404.0f32, home_h(app));
    let mut t: Vec<(Zone, usize, Rect4)> = menu_rects(app.cfg.tiles, mh).iter().enumerate().map(|(i, &r)| (Zone::Menu, i, r)).collect();
    let (ux, uy) = (mx + mw + 20.0, my);
    let uh = if app.cfg.home.is_empty() { mh } else { 320.0 };
    let uw = W as f32 - 32.0 - ux;
    t.push((Zone::Music, 0, (ux, uy, uw, uh)));
    let pinned: Vec<&String> = app.cfg.home.iter().take(2).collect();
    if !pinned.is_empty() {
        let sy = uy + uh + 20.0;
        let sh = my + mh - sy;
        let n = pinned.len() as f32;
        let sw = (uw - 20.0 * (n - 1.0)) / n;
        for k in 0..pinned.len() {
            t.push((Zone::Pin, k, (ux + k as f32 * (sw + 20.0), sy, sw, sh)));
        }
    }
    for (k, r) in dock_layout(&app.dock, app.cfg.dock_list().len()).2.into_iter().enumerate() {
        t.push((Zone::Dock, k, r));
    }
    t
}

/// Widgets page targets in page space (unscrolled): the widget tiles.
fn widget_targets(clocks: bool) -> Vec<(usize, Rect4)> {
    let slots = wslots(clocks);
    let (m, gap) = (28.0f32, 22.0f32);
    let cell = (W as f32 - 2.0 * m - gap * (WCOLS as f32 - 1.0)) / WCOLS as f32;
    slots
        .iter()
        .map(|&(i, r, c, span)| (i, (m + c as f32 * (cell + gap), r as f32 * (cell + gap), cell * span as f32 + gap * (span as f32 - 1.0), cell)))
        .collect()
}

fn draw_cc(g: &mut Gfx, app: &mut App, sel: usize) {
    // frosted: blur whatever is behind, like iOS
    let noir = gfx::noir();
    if noir {
        // Noir: the screen behind fades nearly to black
        g.rect(0.0, 0.0, W as f32, H as f32, 0xfa000000);
    } else {
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x33000000);
    }
    let blue = if noir { 0xffffffff } else { 0xff0a84ff };
    // a round switch: Noir draws on as solid white (dark icon), off as dark with a rim
    let switch = |g: &mut Gfx, cx: f32, cy: f32, r: f32, on: bool, off_fill: u32| -> u32 {
        if noir {
            g.circle(cx, cy, r, if on { 0xffffffff } else { 0x1fffffff });
            if !on {
                g.ring(cx, cy, r - 0.75, 1.5, 0x33ffffff);
            }
            if on { 0xff000000 } else { 0xffffffff }
        } else {
            g.circle(cx, cy, r, if on { 0xff0a84ff } else { off_fill });
            0xffffffff
        }
    };
    let items = cc_items();
    let x0 = items[0].1;
    let x1 = items[3].1 + items[3].3;

    // header: Wi-Fi name on the left; audio + battery on the right (iOS 27)
    let wifi = app.sys.wifi();
    let st = app.stats.clone();
    g.wifi(x0 + 16.0, 100.0, wifi, 0xffffffff);
    let ssid = if wifi && !st.ssid.is_empty() { st.ssid.clone() } else { "Not connected".into() };
    g.text(F::Semi, 26.0, &ssid, x0 + 46.0, 110.0, 0xffffffff, Align::Left);
    let (pct, chg) = app.sys.battery();
    g.battery(x1 - 56.0, 100.0, pct, chg, 0xffffffff);
    let (rk, rn) = app.sys.audio_out();
    if rk == "headphones" || rk == "bluetooth" {
        g.glyph(app.sys.audio_icon(), x1 - 92.0, 100.0, 26.0, 0xffffffff);
    }

    for (i, &(id, x, y, w, h)) in items.iter().enumerate() {
        let on = i == sel;
        let round = matches!(id, "restart" | "power" | "sleep" | "settings");
        let r = if round { w / 2.0 } else if id == "audio" || id == "bright" || id == "vol" { w.min(h) / 2.0 } else { 44.0 };
        if on {
            g.focus_card(x, y, w, h, r);
        }
        match id {
            "bright" | "vol" => {
                // tall iOS slider, fills from the bottom
                let v = if id == "vol" { app.sys.volume() as f32 / 20.0 } else { app.sys.brightness() as f32 / 10.0 };
                g.pill(x, y, w, h, r, if noir { 0x1fffffff } else { 0x40ffffff });
                if let Some(p) = gfx::rrect(x, y, w, h, r) {
                    let mut mask = tiny_skia::Mask::new(W, H).unwrap();
                    mask.fill_path(&p, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
                    let fh = h * v.clamp(0.0, 1.0);
                    if let Some(rc) = tiny_skia::Rect::from_xywh(x, y + h - fh, w, fh.max(1.0)) {
                        g.px.fill_rect(rc, &gfx::paint(0xf2ffffff), tiny_skia::Transform::identity(), Some(&mask));
                    }
                }
                let ic = if noir { (if id == "vol" { "speaker" } else { "sun" }, 0xff000000) } else if id == "vol" { ("speaker", blue) } else { ("sun", 0xffffb800) };
                g.glyph(ic.0, x + w / 2.0, y + h - 52.0, 40.0, if v > 0.2 { ic.1 } else { 0xffffffff });
                if on {
                    g.text(F::Bold, 22.0, &format!("{}%", (v * 100.0).round()), x + w / 2.0, y + 40.0, if v > 0.85 { 0xff1c1c1e } else { 0xffffffff }, Align::Center);
                }
            }
            "conn" => {
                g.glass(x, y, w, h, r);
                let c1 = (x + w * 0.29, y + h * 0.33);
                let c2 = (x + w * 0.71, y + h * 0.33);
                let fg = switch(g, c1.0, c1.1, 50.0, wifi, 0x40ffffff);
                g.glyph("wifi", c1.0, c1.1 - 4.0, 46.0, fg);
                let fg = switch(g, c2.0, c2.1, 50.0, st.bt_on, 0x40ffffff);
                g.glyph("bluetooth", c2.0, c2.1, 44.0, fg);
                let sw = g.fit(F::Semi, 21.0, if wifi { &ssid } else { "Wi-Fi Off" }, w * 0.44);
                g.text(F::Semi, 21.0, "Wi-Fi", c1.0, y + h * 0.7, 0xffffffff, Align::Center);
                g.text(F::Med, 17.0, &sw, c1.0, y + h * 0.7 + 26.0, 0xb3ffffff, Align::Center);
                g.text(F::Semi, 21.0, "Bluetooth", c2.0, y + h * 0.7, 0xffffffff, Align::Center);
                g.text(F::Med, 17.0, if st.bt_on { "On" } else { "Off" }, c2.0, y + h * 0.7 + 26.0, 0xb3ffffff, Align::Center);
            }
            "media" => {
                g.glass(x, y, w, h, r);
                let ms = app.music.clone();
                let (ax, ay, asz) = (x + 24.0, y + 24.0, 96.0);
                match app.art.clone().filter(|_| ms.song.is_some()) {
                    Some(img) => g.image(&img, ax, ay, asz, asz, 16.0, 1.0),
                    None => g.pill(ax, ay, asz, asz, 16.0, 0x33ffffff),
                }
                g.circle(x + w - 52.0, y + 52.0, 28.0, 0x33ffffff);
                g.glyph(app.sys.audio_icon(), x + w - 52.0, y + 52.0, 28.0, if rk == "speaker" { 0xffffffff } else { blue });
                let (t, a) = match &ms.song {
                    Some(sg) => (sg.title.clone(), sg.artist.clone()),
                    None => ("Not Playing".into(), String::new()),
                };
                let t = g.fit(F::Semi, 22.0, &t, w - 48.0);
                g.text(F::Semi, 22.0, &t, x + 24.0, y + 158.0, 0xffffffff, Align::Left);
                let a = g.fit(F::Med, 18.0, &a, w - 48.0);
                g.text(F::Med, 18.0, &a, x + 24.0, y + 184.0, 0xb3ffffff, Align::Left);
                let cy = y + h - 38.0;
                let c = x + w / 2.0;
                g.skip(c - 70.0, cy, 26.0, 0xb3ffffff, false);
                if ms.playing {
                    g.pause(c, cy, 30.0, 0xffffffff);
                } else {
                    g.play(c + 3.0, cy, 32.0, 0xffffffff);
                }
                g.skip(c + 70.0, cy, 26.0, 0xb3ffffff, true);
            }
            "audio" => {
                g.glass(x, y, w, h, r);
                g.circle(x + h / 2.0, y + h / 2.0, 42.0, 0xf2ffffff);
                g.glyph(app.sys.audio_icon(), x + h / 2.0, y + h / 2.0, 40.0, if rk == "speaker" || noir { 0xff1c1c1e } else { 0xffff375f });
                let n = g.fit(F::Semi, 22.0, &rn, w - h - 20.0);
                g.text(F::Semi, 22.0, &n, x + h + 6.0, y + h / 2.0 - 2.0, 0xffffffff, Align::Left);
                g.text(F::Med, 17.0, "Audio output", x + h + 6.0, y + h / 2.0 + 24.0, 0xb3ffffff, Align::Left);
            }
            _ => {
                let confirm = app.cc_confirm.map(|(i, t)| i == sel && t.elapsed().as_secs() < 3).unwrap_or(false) && on;
                if confirm || !noir {
                    g.circle(x + w / 2.0, y + h / 2.0, w / 2.0, if confirm { 0xffff453a } else { 0x40ffffff });
                } else {
                    switch(g, x + w / 2.0, y + h / 2.0, w / 2.0, false, 0);
                }
                let gl = match id {
                    "restart" => "restart",
                    "power" => "power",
                    "sleep" => "moon",
                    _ => "gear",
                };
                g.glyph(gl, x + w / 2.0, y + h / 2.0, 46.0, 0xffffffff);
                let label = match id {
                    "restart" => "Restart",
                    "power" => "Power Off",
                    "sleep" => "Screen Off",
                    _ => "Settings",
                };
                g.text(F::Med, 17.0, label, x + w / 2.0, y + h + 26.0, 0xccffffff, Align::Center);
            }
        }
    }
    let id = items[sel].0;
    let left: &[(&str, &str)] = if matches!(id, "bright" | "vol") { &[("↕", "Adjust"), ("↔", "Move")] } else { &[("D-PAD", "Move")] };
    let a = match id {
        "bright" | "vol" => None,
        "restart" | "power" => Some("Press twice"),
        "media" => Some("Play / Pause"),
        _ => Some("Open"),
    };
    match a {
        Some(a) => wd::hints(g, left, &[("B", "Close"), ("A", a)]),
        None => wd::hints(g, left, &[("B", "Close")]),
    }
}

// ---------------------------------------------------------------- main

/// Test hook: button presses written to /tmp/saranpod_cmd (one per line: a b x y l1 r1
/// start select menu up down left right) are fed in as if pressed. /tmp is RAM only.
const TEST_PAD: u32 = 0x7e57;

fn test_input() -> Vec<Event> {
    use sdl2::joystick::HatState;
    let Ok(t) = std::fs::read_to_string("/tmp/saranpod_cmd") else { return vec![] };
    let _ = std::fs::remove_file("/tmp/saranpod_cmd");
    // which = TEST_PAD marks these as test presses: they can never answer Claude's questions
    let btn = |b: u8| Event::JoyButtonDown { timestamp: 0, which: TEST_PAD, button_idx: b };
    let hat = |h: HatState| Event::JoyHatMotion { timestamp: 0, which: 0, hat_idx: 0, state: h };
    t.split_whitespace()
        .filter_map(|w| {
            Some(match w {
                "a" => btn(B_A),
                "b" => btn(B_B),
                "x" => btn(B_X),
                "y" => btn(B_Y),
                "l1" => btn(B_L1),
                "r1" => btn(B_R1),
                "start" => btn(B_START),
                "select" => btn(B_SELECT),
                "menu" => btn(B_MENU),
                "led1" => btn(B_LED1),
                "led2" => btn(B_LED2),
                "up" => hat(HatState::Up),
                "down" => hat(HatState::Down),
                "left" => hat(HatState::Left),
                "right" => hat(HatState::Right),
                "power" => Event::KeyDown { timestamp: 0, window_id: 0, keycode: None, scancode: Some(sdl2::keyboard::Scancode::Power), keymod: sdl2::keyboard::Mod::NOMOD, repeat: false },
                _ => return None,
            })
        })
        // a test press is a tap: release the d-pad straight away, or the list keeps repeating
        .flat_map(|e| {
            let tap = matches!(e, Event::JoyHatMotion { .. });
            std::iter::once(e).chain(tap.then(|| hat(HatState::Centered)))
        })
        .collect()
}

fn main() {
    saranpod_ui::init_log("SaranPod");
    log("SaranPod theme starting");
    let sys = saranpod_ui::sys::Sys::new();
    let cfg = Cfg::load();
    let theme = Theme::load(cfg.follow_theme);
    saranpod_ui::set_12h(cfg.clock12);

    let sdl = sdl2::init().expect("sdl");
    let video = sdl.video().expect("video");
    let joy = sdl.joystick().expect("joystick");
    let _sticks: Vec<_> = (0..joy.num_joysticks().unwrap_or(0)).filter_map(|i| joy.open(i).ok()).collect();
    let win = video.window("SaranPod", W, H).fullscreen_desktop().build().expect("window");
    let mut canvas = win.into_canvas().accelerated().present_vsync().build().expect("canvas");
    log(&format!("renderer: {}", canvas.info().name));
    let tc = canvas.texture_creator();
    let mut tex = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).expect("texture");
    let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "res/fonts".into());
    let mut g = Gfx::new(gfx::Fonts::load(&font_dir));

    // remember where we were (restored after an app / game / Music returns)
    let resume = std::fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
    // a light button's "led" line is used once
    if resume.contains("led=") {
        let _ = std::fs::write("/tmp/saranpod_resume", resume.lines().filter(|l| !l.starts_with("led=")).map(|l| format!("{l}\n")).collect::<String>());
    }
    let mut app = App {
        sys,
        theme,
        cfg,
        stack: vec![],
        lib: None,
        set: None,
        font_reload: false,
        widgets: None,
        stats: Stats::read(),
        zone: Zone::Menu,
        menu_sel: 0,
        dock_sel: 0,
        pin_sel: 0,
        apps: apps::Apps::new(),
        dock: dock_apps(),
        music: State::default(),
        music_app: String::new(),
        music_saran: true,
        art_path: String::new(),
        art: None,
        art_bg: None,
        cc: None,
        cc_confirm: None,
        power_confirm: None,
        sleep_req: false,
        wscroll: 0,
        now: false,
        np_style: saranpod_ui::nowplaying::load().0,
        npui: saranpod_ui::nowplaying::NpUi::new(),
        widget_style: saranpod_ui::nowplaying::load().1,
        toast: None,
        quit: false,
    };
    for l in resume.lines() {
        match l.split_once('=') {
            Some(("zone", "music")) => app.zone = Zone::Music,
            Some(("zone", "pin")) => app.zone = Zone::Pin,
            Some(("app", v)) => app.apps.open(v),
            Some(("zone", "dock")) if !app.cfg.dock_list().is_empty() => app.zone = Zone::Dock,
            Some(("menu", v)) => app.menu_sel = v.parse().unwrap_or(0).min(MENU.len() - 1),
            Some(("dock", v)) => app.dock_sel = v.parse().unwrap_or(0).min(app.cfg.dock_list().len().saturating_sub(1)),
            Some(("page", "widgets")) => app.widgets = Some(wslots(app.cfg.clocks)[0].0),
            Some(("wsel", v)) => app.widgets = v.parse().ok(),
            Some(("cc", "1")) => app.cc = Some(0),
            // a light button pressed in an app (sysd closed it): open what it asks for
            Some(("led", v)) => match v.parse::<usize>().unwrap_or(9) {
                0 => app.set = Some(settings::SetUi::at("System")),
                1 => app.zone = Zone::Music,
                2 => app.cc = Some(0),
                4 => app.zone = Zone::Menu,
                _ => {}
            },
            Some(("lib", v)) => {
                // came back from an app opened in the App Library: return there
                let mut it = v.split(',').map(|x| x.parse::<usize>().ok());
                let (cat, a) = (it.next().flatten(), it.next().flatten());
                app.act(Act::Apps);
                if let (Some(lib), Some(cat)) = (app.lib.as_mut(), cat) {
                    if cat < lib.cats.len() {
                        lib.sel = cat;
                        if let Some(a) = a.filter(|&a| a < lib.cats[cat].1.len()) {
                            lib.open = Some((cat, a));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut events = sdl.event_pump().unwrap();
    let mut screen_on = true;
    let mut held: Option<(i32, Instant, Instant)> = None;
    let mut last_draw = Instant::now() - Duration::from_secs(10);
    let mut island = saranpod_ui::island::Island::default();
    let mut last_poll = Instant::now() - Duration::from_secs(10);
    let mut last_stats = Instant::now();
    let mut dirty = true;
    'run: loop {
        let mut moves: Vec<i32> = vec![];
        let first = events.wait_event_timeout(if screen_on { 16 } else { 250 });
        let mut evs: Vec<Event> = first.into_iter().collect();
        evs.extend(events.poll_iter());
        evs.extend(test_input());
        for e in evs {
            dirty = true;
            match e {
                Event::Quit { .. } => break 'run,
                Event::KeyDown { scancode: Some(Scancode::Power), repeat: false, .. } => {
                    screen_on = !screen_on;
                    app.sys.backlight(screen_on);
                }
                Event::JoyButtonDown { button_idx, which, .. } if screen_on => {
                    // a question from Claude comes first, on any screen (real buttons only)
                    if app.apps.watcher.as_ref().and_then(|w| w.alert()).is_some() {
                        if which != TEST_PAD {
                            app.apps.watcher.as_mut().map(|w| w.button(button_idx));
                        }
                        continue;
                    }
                    // the light buttons work on every screen of Saran
                    if button_idx == B_LED1 || button_idx == B_LED2 {
                        let act = app.cfg.led[(button_idx - B_LED1) as usize];
                        app.led_button(act);
                        continue;
                    }
                    // an open pop-up app takes every button
                    if app.apps.open.is_some() {
                        // test presses can't allow/deny in the Claude app either
                        let answering = app.apps.open == Some("claude") && (button_idx == B_A || button_idx == B_X);
                        if !(which == TEST_PAD && answering) {
                            app.apps.button(button_idx);
                        }
                        continue;
                    }
                    // Control Centre overlay
                    if let Some(sel) = app.cc {
                        let id = cc_items()[sel].0;
                        match button_idx {
                            B_B | B_SELECT | B_MENU => app.cc = None,
                            B_L1 => {
                                media::send("prev");
                            }
                            B_R1 => {
                                media::send("next");
                            }
                            B_START => {
                                media::send("toggle");
                            }
                            B_A => match id {
                                "media" => {
                                    if app.music.song.is_some() {
                                        media::send("toggle");
                                    } else {
                                        app.cc = None;
                                        app.act(Act::Music);
                                    }
                                }
                                "conn" | "settings" => {
                                    app.cc = None;
                                    app.act(Act::Settings);
                                }
                                "sleep" => app.sleep_req = true,
                                "restart" | "power" => {
                                    let armed = app.cc_confirm.map(|(i, t)| i == sel && t.elapsed().as_secs() < 3).unwrap_or(false);
                                    if armed {
                                        app.act(if id == "restart" { Act::Restart } else { Act::PowerOff });
                                    } else {
                                        app.cc_confirm = Some((sel, Instant::now()));
                                        app.toast(if id == "restart" { "Press A again to restart" } else { "Press A again to power off" });
                                    }
                                }
                                _ => {}
                            },
                            _ => {}
                        }
                        continue;
                    }
                    // Now Playing
                    if app.now {
                        use saranpod_ui::nowplaying::Out;
                        let st = app.music.clone();
                        match app.npui.button(button_idx, &app.sys, &st) {
                            Out::Back => {
                                app.npui.reset();
                                app.now = false;
                            }
                            Out::Route => app.cc = Some(0), // Control Centre: volume, output, Bluetooth
                            Out::NextStyle => {
                                app.np_style = (app.np_style + 1) % saranpod_ui::nowplaying::STYLES.len();
                                saranpod_ui::nowplaying::save(app.np_style, app.widget_style);
                                let n = saranpod_ui::nowplaying::STYLES[app.np_style];
                                app.toast(&format!("Style: {n}"));
                            }
                            Out::Used => {}
                        }
                        continue;
                    }
                    if app.set.is_some() {
                        settings::button(&mut app, button_idx);
                        continue;
                    }
                    // Widgets page
                    if let Some(sel) = app.widgets {
                        match button_idx {
                            B_A if sel < NW && apps::is_app(WIDGETS[sel].0) => app.apps.open(WIDGETS[sel].0),
                            B_A | B_Y if sel < NW => {
                                let key = WIDGETS[sel].0.to_string();
                                if let Some(p) = app.cfg.home.iter().position(|h| *h == key) {
                                    app.cfg.home.remove(p);
                                } else {
                                    app.cfg.home.push(key);
                                    if app.cfg.home.len() > 2 {
                                        app.cfg.home.remove(0);
                                    }
                                }
                                app.cfg.save();
                            }
                            B_B | B_MENU => app.widgets = None,
                            B_SELECT => app.cc = Some(0),
                            B_START => {
                                media::send("toggle");
                            }
                            _ => {}
                        }
                        continue;
                    }
                    // App Library (unless a game list opened from it is showing)
                    if let Some(lib) = app.lib.as_mut().filter(|_| app.stack.is_empty()) {
                        // the app menu, while it is open
                        if let (Some((opt, asked)), Some((c, a))) = (lib.menu, lib.open) {
                            let Some((name, cmd)) = lib.cats[c].1.get(a).cloned() else {
                                lib.menu = None;
                                continue;
                            };
                            match button_idx {
                                B_A => match opt {
                                    0 => {
                                        if let Some(k) = app.cfg.pins.iter().position(|p| *p == cmd) {
                                            app.cfg.pins.remove(k);
                                            app.toast(&format!("{name} unpinned"));
                                        } else if app.cfg.pins.len() >= MAX_PINS {
                                            app.toast(&format!("The dock holds {MAX_PINS} apps: unpin one first"));
                                        } else {
                                            app.cfg.pins.push(cmd.clone());
                                            app.toast(&format!("{name} pinned to the dock"));
                                        }
                                        app.cfg.save();
                                        app.dock_sel = 0;
                                        if let Some(l) = app.lib.as_mut() {
                                            l.menu = None;
                                        }
                                    }
                                    1 => {
                                        let mut h = hidden_apps();
                                        h.push(cmd.clone());
                                        set_hidden_apps(&h);
                                        app.cfg.pins.retain(|p| *p != cmd);
                                        app.cfg.save();
                                        if let Some(l) = app.lib.as_mut() {
                                            l.menu = None;
                                            l.cats = library();
                                            l.open = None;
                                        }
                                        app.toast(&format!("{name} hidden · Settings › Home Screen shows it again"));
                                    }
                                    _ if !asked => lib.menu = Some((2, true)),
                                    _ => {
                                        let ok = delete_app(&cmd);
                                        app.cfg.pins.retain(|p| *p != cmd);
                                        app.cfg.save();
                                        if let Some(l) = app.lib.as_mut() {
                                            l.menu = None;
                                            l.cats = library();
                                            l.open = None;
                                        }
                                        app.toast(&if ok { format!("{name} deleted") } else { format!("Couldn't delete {name}") });
                                    }
                                },
                                B_B | B_X => lib.menu = None,
                                _ => {}
                            }
                            continue;
                        }
                        if button_idx == B_X {
                            let ok = lib.open.and_then(|(c, a)| lib.cats[c].1.get(a)).is_some_and(|(_, c)| !c.starts_with("sys:"));
                            if ok {
                                lib.menu = Some((0, false));
                            }
                            continue;
                        }
                        match button_idx {
                            B_A => match lib.open {
                                None => {
                                    if !lib.cats.is_empty() {
                                        lib.open = Some((lib.sel, 0));
                                    }
                                }
                                Some((c, a)) => {
                                    if let Some((name, cmd)) = lib.cats[c].1.get(a).cloned() {
                                        match cmd.strip_prefix("sys:") {
                                            Some(f) => {
                                                let items: Vec<Item> = roms(f).into_iter().map(Item::Rom).collect();
                                                let folder = format!("{SD}/Roms/{f}");
                                                app.push(&name, "‹ Games", items, Some(folder), false);
                                            }
                                            None => app.launch_pak(&cmd),
                                        }
                                    }
                                }
                            },
                            B_B => {
                                if lib.open.is_some() {
                                    lib.open = None;
                                } else {
                                    app.lib = None;
                                }
                            }
                            B_Y => {
                                // pin or unpin the highlighted app in the dock
                                let cmd = lib.open.and_then(|(c, a)| lib.cats[c].1.get(a).cloned()).filter(|(_, c)| !c.starts_with("sys:"));
                                if let Some((name, cmd)) = cmd {
                                    if let Some(k) = app.cfg.pins.iter().position(|p| *p == cmd) {
                                        app.cfg.pins.remove(k);
                                        app.toast(&format!("{name} unpinned"));
                                    } else if app.cfg.pins.len() >= MAX_PINS {
                                        app.toast(&format!("The dock holds {MAX_PINS} apps: unpin one first"));
                                    } else {
                                        app.cfg.pins.push(cmd);
                                        app.toast(&format!("{name} pinned to the dock"));
                                    }
                                    app.cfg.save();
                                    app.dock_sel = 0;
                                }
                            }
                            B_MENU => {
                                app.lib = None;
                                app.zone = Zone::Menu;
                            }
                            B_SELECT => app.cc = Some(0),
                            B_START => {
                                media::send("toggle");
                            }
                            _ => {}
                        }
                        continue;
                    }
                    let home = app.stack.is_empty();
                    match button_idx {
                        B_A => {
                            if home {
                                match app.zone {
                                    Zone::Menu => app.act(MENU[app.menu_sel].2.clone()),
                                    Zone::Music => {
                                        if let Some(launch) = (!app.music_saran && app.music.song.is_some()).then(|| pak_launch(&app.music_app)).flatten() {
                                            app.launch_pak(&launch);
                                        } else if app.music.song.is_some() {
                                            app.np_style = saranpod_ui::nowplaying::load().0;
                                            app.now = true;
                                        } else {
                                            app.act(Act::Music);
                                        }
                                    }
                                    Zone::Dock => app.activate_dock(),
                                    Zone::Pin => {
                                        if let Some(key) = app.cfg.home.get(app.pin_sel).cloned() {
                                            if apps::is_app(&key) {
                                                app.apps.open(&key);
                                            } else if let Some(i) = WIDGETS.iter().position(|w| w.0 == key) {
                                                app.widgets = Some(i); // show it on the Widgets page
                                            }
                                        }
                                    }
                                }
                            } else {
                                app.activate();
                            }
                        }
                        B_B => {
                            app.stack.pop();
                        }
                        B_START => {
                            media::send("toggle");
                        }
                        B_SELECT => app.cc = Some(0),
                        B_L1 => {
                            media::send("prev");
                        }
                        B_R1 => {
                            media::send("next");
                        }
                        B_Y | B_X => {
                            if home && app.zone == Zone::Music && app.music.song.is_some() {
                                app.np_style = saranpod_ui::nowplaying::load().0;
                                app.now = true;
                            }
                        }
                        B_MENU => {
                            app.stack.clear();
                            app.lib = None;
                            app.zone = Zone::Menu;
                        }
                        _ => {}
                    }
                }
                Event::JoyHatMotion { state, .. } if screen_on => {
                    use sdl2::joystick::HatState::*;
                    let dy = match state {
                        Up => -1,
                        Down => 1,
                        _ => 0,
                    };
                    let dx = match state {
                        Left => -1,
                        Right => 1,
                        _ => 0,
                    };
                    held = None;
                    if app.apps.watcher.as_ref().and_then(|w| w.alert()).is_some() {
                        continue;
                    }
                    if app.apps.open.is_some() {
                        app.apps.hat(dx, dy);
                        continue;
                    }
                    if let Some(sel) = app.cc {
                        let id = cc_items()[sel].0;
                        if dy != 0 && id == "vol" {
                            app.sys.set_volume(app.sys.volume() - dy * 2);
                        } else if dy != 0 && id == "bright" {
                            app.sys.set_brightness(app.sys.brightness() - dy);
                        } else if let Some(n) = cc_move(sel, dx, dy) {
                            app.cc = Some(n);
                        } else if dy > 0 {
                            app.cc = None; // pushed back up, like iOS
                        }
                        continue;
                    }
                    if app.now {
                        let st = app.music.clone();
                        app.npui.hat(dx, dy, &app.sys, &st);
                        continue;
                    }
                    if app.set.is_some() {
                        settings::hat(&mut app, dx, dy);
                        continue;
                    }
                    if let Some(sel) = app.widgets {
                        let t = widget_targets(app.cfg.clocks);
                        let rects: Vec<Rect4> = t.iter().map(|x| x.1).collect();
                        let cur = t.iter().position(|x| x.0 == sel).unwrap_or(0);
                        let ns = match geo_move(&rects, cur, dx, dy) {
                            Some(k) => t[k].0,
                            None if dx > 0 => {
                                app.widgets = None; // nothing further right → Home
                                continue;
                            }
                            None => sel,
                        };
                        app.widgets = Some(ns);
                        continue;
                    }
                    if let Some(lib) = app.lib.as_mut().filter(|_| app.stack.is_empty()) {
                        if let Some((opt, _)) = lib.menu {
                            lib.menu = Some(((opt as i32 + dy).clamp(0, 2) as usize, false));
                            continue;
                        }
                        if lib.open.is_none() && dx < 0 && lib.sel % LIB_COLS == 0 {
                            app.lib = None; // ← Home
                            app.zone = Zone::Music;
                            continue;
                        }
                        match lib.open {
                            None => {
                                let n = lib.cats.len() as i32;
                                let s = lib.sel as i32 + dx + dy * LIB_COLS as i32;
                                if s >= 0 && s < n {
                                    lib.sel = s as usize;
                                }
                            }
                            Some((c, a)) => {
                                let n = lib.cats[c].1.len() as i32;
                                let s = a as i32 + dx + dy * GRID_COLS as i32;
                                if s >= 0 && s < n {
                                    lib.open = Some((c, s as usize));
                                }
                            }
                        }
                        continue;
                    }
                    if app.stack.is_empty() {
                        // free movement across Home; off an edge goes to the next page
                        let t = home_targets(&app);
                        let rects: Vec<Rect4> = t.iter().map(|x| x.2).collect();
                        let cur_sel = match app.zone {
                            Zone::Menu => app.menu_sel,
                            Zone::Music => 0,
                            Zone::Dock => app.dock_sel,
                            Zone::Pin => app.pin_sel,
                        };
                        let cur = t.iter().position(|x| x.0 == app.zone && x.1 == cur_sel).unwrap_or(0);
                        match geo_move(&rects, cur, dx, dy) {
                            Some(k) => {
                                let (z, i, _) = t[k];
                                app.zone = z;
                                match z {
                                    Zone::Menu => app.menu_sel = i,
                                    Zone::Dock => app.dock_sel = i,
                                    Zone::Pin => app.pin_sel = i,
                                    Zone::Music => {}
                                }
                            }
                            None if dx < 0 => app.widgets = Some(wslots(app.cfg.clocks)[0].0), // ← Widgets page
                            None if dx > 0 => app.act(Act::Apps),                                  // → App Library
                            None if dy < 0 => app.cc = Some(0),                                    // pull down Control Centre
                            None => {}
                        }
                    } else {
                        held = if dy != 0 { Some((dy, Instant::now(), Instant::now())) } else { None };
                        if dy != 0 {
                            moves.push(dy);
                        }
                        if dx != 0 && !app.adjust(dx) {
                            moves.push(dx * ROWS as i32);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((dy, since, lastr)) = held {
            if since.elapsed() > Duration::from_millis(350) && lastr.elapsed() > Duration::from_millis(70) {
                moves.push(dy);
                held = Some((dy, since, Instant::now()));
                dirty = true;
            }
        }
        if let Some(s) = app.stack.last_mut() {
            let n = s.items.len();
            for d in moves {
                s.st.step(n, d);
            }
        }
        if app.quit {
            break;
        }
        if app.font_reload {
            app.font_reload = false;
            g.fonts = gfx::Fonts::load(&font_dir);
        }
        if app.sleep_req {
            app.sleep_req = false;
            app.cc = None;
            screen_on = false;
            app.sys.backlight(false);
        }

        // music service (if it's running)
        if last_poll.elapsed() > Duration::from_millis(400) {
            last_poll = Instant::now();
            // the system's now playing: Saran Music or any other player (media service)
            let now = media::now();
            app.music_app = now.app;
            app.music_saran = now.saran;
            let ns = now.state;
            if ns.song != app.music.song || ns.playing != app.music.playing {
                dirty = true;
            }
            if ns.art != app.art_path {
                app.art_path = ns.art.clone();
                app.art = std::fs::read(&ns.art).ok().and_then(|b| gfx::decode(&b, 600));
                app.art_bg = app.art.as_ref().map(gfx::backdrop);
                dirty = true;
            }
            app.music = ns;
        }
        app.apps.now_playing = app.music.song.as_ref().map(|s| format!("{} — {}", s.title, s.artist));
        if app.apps.poll() {
            dirty = true;
        }
        let wake = app.apps.watcher.as_mut().map(|w| std::mem::take(&mut w.wake)).unwrap_or(false);
        if wake {
            // Claude is asking something: wake the screen so it can be answered
            if !screen_on {
                screen_on = true;
                app.sys.backlight(true);
            }
        }
        if last_stats.elapsed() > Duration::from_secs(5) {
            last_stats = Instant::now();
            app.stats = Stats::read();
            dirty |= app.widgets.is_some();
        }

        if !screen_on {
            continue;
        }
        let island_live = island.poll();
        let animating = app.lib.is_none() && app.stack.last().map(|s| s.st.animating(s.items.len())).unwrap_or(false);
        let toast_live = (app.now && app.npui.busy()) || app.toast.as_ref().map(|t| t.1.elapsed() < Duration::from_millis(1800)).unwrap_or(false);
        if !toast_live {
            app.toast = None;
        }
        let clock_visible = app.cc.is_none() && app.lib.is_none() && app.stack.is_empty() && (app.widgets.is_some() || app.cfg.home.iter().any(|w| matches!(w.as_str(), "clock" | "world" | "analog" | "glass")));
        let period = if app.music.playing { 500 } else if clock_visible { 1000 } else { 10_000 };
        if Gfx::shot_pending() {
            dirty = true;
        }
        // a scrolling title: about 30 frames a second
        let marquee = Gfx::marquee_live() && last_draw.elapsed() > Duration::from_millis(33);
        if !(dirty || animating || toast_live || marquee || island_live || last_draw.elapsed() > Duration::from_millis(period)) {
            continue;
        }
        Gfx::marquee_reset();
        dirty = false;
        last_draw = Instant::now();
        if app.now {
            let st = app.music.clone();
            let badge = match &st.song {
                _ if st.buffering => "Buffering…".to_string(),
                Some(s) if matches!(s.suffix.as_str(), "flac" | "alac" | "wav") => "Lossless".to_string(),
                Some(s) => s.suffix.to_uppercase(),
                None => String::new(),
            };
            let np = saranpod_ui::nowplaying::Np { st: &st, art: app.art.as_ref(), bg: app.art_bg.as_ref(), accent: app.theme.accent, badge };
            app.npui.draw(&mut g, &app.sys, app.np_style, &np);
            if st.song.is_none() {
                app.now = false;
            }
        } else if app.set.is_some() {
            settings::draw(&mut g, &mut app);
        } else if let Some(sel) = app.widgets {
            draw_widgets_page(&mut g, &mut app, sel);
        } else if app.lib.is_some() && app.stack.is_empty() {
            draw_library(&mut g, &mut app);
        } else if app.stack.is_empty() {
            draw_home(&mut g, &mut app);
        } else {
            draw_screen(&mut g, &mut app);
        }
        if let Some(sel) = app.cc {
            draw_cc(&mut g, &mut app, sel);
        }
        if app.apps.open.is_some() {
            let accent = app.theme.accent;
            app.apps.draw(&mut g, accent);
        }
        if let Some(w) = app.apps.watcher.as_ref() {
            w.draw_alert(&mut g);
        }
        if let Some((s, _)) = app.toast.clone() {
            wd::toast(&mut g, &s);
        }
        island.draw(&mut g);
        g.maybe_shot();
        tex.update(None, g.px.data(), (W * 4) as usize).ok();
        canvas.copy(&tex, None, None).ok();
        canvas.present();
    }
    let z = match app.zone {
        Zone::Menu => "menu",
        Zone::Music => "music",
        Zone::Dock => "dock",
        Zone::Pin => "pin",
    };
    let lib = match &app.lib {
        Some(l) => match l.open {
            Some((c, a)) => format!("lib={c},{a}\n"),
            None => format!("lib={},\n", l.sel),
        },
        None => String::new(),
    };
    let _ = std::fs::write("/tmp/saranpod_resume", format!("zone={z}\nmenu={}\ndock={}\n{lib}", app.menu_sel, app.dock_sel));
    app.sys.backlight(true);
    log("SaranPod theme exit");
}

