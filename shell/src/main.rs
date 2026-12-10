// SaranPod theme for NextUI: the Brick's home screen (iPhone Duo / iOS 27 style).
// Games are launched through NextUI's own emulator paks; NextUI themes (Aesthetics /
// NextUI-Themes) provide console art and wallpapers. Music comes from SaranPod Music's
// background service, which keeps playing while you browse.
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::ipc::{self, State};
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

const DATA: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod";
const MUSIC_PAK: &str = "/mnt/SDCARD/Tools/tg5040/SaranPod Music.pak";
const RAIL_W: f32 = 98.0;

// ---------------------------------------------------------------- settings

#[derive(Clone)]
struct Cfg {
    follow_theme: bool, // use the NextUI theme's accent colour instead of SaranPod red
    wallpaper: bool,    // show the NextUI theme wallpaper on the home screen
}

impl Cfg {
    fn load() -> Cfg {
        let t = std::fs::read_to_string(format!("{DATA}/theme.cfg")).unwrap_or_default();
        let get = |k: &str, d: bool| t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim() == "1").unwrap_or(d);
        Cfg { follow_theme: get("follow_theme", false), wallpaper: get("wallpaper", true) }
    }
    fn save(&self) {
        let _ = std::fs::create_dir_all(DATA);
        let _ = std::fs::write(format!("{DATA}/theme.cfg"), format!("follow_theme={}\nwallpaper={}\n", self.follow_theme as u8, self.wallpaper as u8));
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

/// Tool paks (except SaranPod's own).
fn apps() -> Vec<(String, String)> {
    let dir = format!("{SD}/Tools/tg5040");
    let mut v: Vec<(String, String)> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let f = e.file_name().to_string_lossy().into_owned();
                    let name = f.strip_suffix(".pak")?.to_string();
                    if name.starts_with("SaranPod") || !e.path().join("launch.sh").exists() {
                        return None;
                    }
                    Some((name, e.path().join("launch.sh").to_string_lossy().into_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|a| a.0.to_lowercase());
    v
}

// ---------------------------------------------------------------- screens

#[derive(Clone, PartialEq)]
enum Act {
    Recent,
    Collections,
    Games,
    Apps,
    Music,
    NowPlaying,
    Control,
    Settings,
    Restart,
    PowerOff,
    NextUI,
}

#[derive(Clone)]
enum Item {
    Act(Act),
    Rom(Rom),
    System(String),
    Collection(String),
    App(String, String),
    Setting(&'static str),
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
}

// (title, fallback glyph, action, Cuscon icon in res/icons/ui)
const MENU: [(&str, &str, Act, &str); 8] = [
    ("Recently Played", "recent", Act::Recent, "recent"),
    ("Collections", "playlist", Act::Collections, "collections"),
    ("Games", "games", Act::Games, "games"),
    ("Apps", "apps", Act::Apps, "apps"),
    ("Music", "note", Act::Music, "music"),
    ("Settings", "gear", Act::Settings, "settings"),
    ("Restart", "restart", Act::Restart, "restart"),
    ("Power Off", "power", Act::PowerOff, "power"),
];
const DOCK: [(&str, &str, Act, &str); 4] = [
    ("Music", "note", Act::Music, "music"),
    ("Games", "games", Act::Games, "games"),
    ("Apps", "apps", Act::Apps, "apps"),
    ("Control Centre", "sliders", Act::Control, "control"),
];

/// Cuscon icon bundled in the pak (res/icons/<kind>/<name>.png), if present.
fn cus(app: &mut App, kind: &str, name: &str) -> Option<Pixmap> {
    app.theme.file(&format!("res/icons/{kind}/{name}.png"), 144)
}

struct App {
    sys: saranpod_ui::sys::Sys,
    theme: Theme,
    cfg: Cfg,
    stack: Vec<Screen>,
    zone: Zone,
    menu_sel: usize,
    dock_sel: usize,
    music: State,
    art_path: String,
    art: Option<Pixmap>,
    cc: Option<usize>, // Control Centre open, selected slider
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
            Act::Apps => {
                let items = apps().into_iter().map(|(n, p)| Item::App(n, p)).collect();
                self.push("Apps", "‹ Home", items, Some(format!("{SD}/Tools/tg5040")), false);
            }
            Act::Music => self.open_music(false),
            Act::NowPlaying => self.open_music(true),
            Act::Control => self.cc = Some(0),
            Act::Settings => {
                let items = vec![Item::Setting("accent"), Item::Setting("wallpaper"), Item::Setting("nextui"), Item::Setting("about")];
                self.push("Settings", "‹ Home", items, None, false);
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

    fn activate(&mut self) {
        let Some(s) = self.stack.last() else { return };
        let Some(it) = s.items.get(s.st.sel).cloned() else { return };
        match it {
            Item::Act(a) => self.act(a),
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
            Item::App(_, path) => self.launch(format!("'{path}'")),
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

/// The home screen: menu widget, XL music widget, battery + calendar widgets, and the
/// iPhone Duo style dock rail on the right.
fn draw_home(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    let wp = wallpaper(app, None);
    if let Some(a) = app.art.clone().filter(|_| wp.is_none()) {
        g.blit(&gfx::backdrop(&a));
    } else {
        wd::backdrop(g, wp.as_ref(), accent, 0x40000000);
    }

    // ---- rail
    let rx = W as f32 - RAIL_W - 16.0;
    g.glass(rx, 16.0, RAIL_W, H as f32 - 32.0, RAIL_W / 2.0);
    let cx = rx + RAIL_W / 2.0;
    g.text(F::Bold, 30.0, &saranpod_ui::clock(), cx, 76.0, 0xffffffff, Align::Center);
    let n = DOCK.len();
    let gap = 112.0;
    let y0 = H as f32 / 2.0 - gap * (n as f32 - 1.0) / 2.0;
    for (i, (_, glyph, _, icon)) in DOCK.iter().enumerate() {
        let y = y0 + i as f32 * gap;
        let on = app.zone == Zone::Dock && app.dock_sel == i;
        match cus(app, "ui", icon) {
            Some(img) => {
                if on {
                    g.circle(cx, y, 44.0, (accent & 0x00ffffff) | 0xcc000000);
                }
                let s = if on { 72.0 } else { 62.0 };
                g.image(&img, cx - s / 2.0, y - s / 2.0, s, s, 0.0, 1.0);
            }
            None => {
                g.circle(cx, y, 34.0, if on { accent } else { 0x26ffffff });
                g.glyph(glyph, cx, y, 32.0, if on { 0xffffffff } else { 0xe6ffffff });
            }
        }
    }
    if app.zone == Zone::Dock {
        // label chip to the left of the rail
        let (label, _, _, _) = DOCK[app.dock_sel];
        let y = y0 + app.dock_sel as f32 * gap;
        let w = g.fonts.width(F::Semi, 20.0, label) + 32.0;
        g.glass(rx - w - 12.0, y - 22.0, w, 44.0, 22.0);
        g.text(F::Semi, 20.0, label, rx - 12.0 - w / 2.0, y + 7.0, 0xffffffff, Align::Center);
    }
    let (pct, chg) = app.sys.battery();
    g.battery(cx - 22.0, H as f32 - 64.0, pct, chg, 0xffffffff);
    g.wifi(cx, H as f32 - 112.0, app.sys.wifi(), 0xffffffff);

    // ---- menu widget
    let (mx, my, mw, mh) = (32.0f32, 32.0f32, 380.0f32, H as f32 - 64.0);
    g.glass(mx, my, mw, mh, 40.0);
    g.text(F::Bold, 34.0, "SaranPod", mx + 30.0, my + 58.0, 0xffffffff, Align::Left);
    let (wd_, d, mo) = saranpod_ui::date();
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    g.text(F::Med, 19.0, &format!("{}, {} {}", DAYS[wd_ as usize % 7], d, MONTHS[mo as usize % 12]), mx + 30.0, my + 88.0, 0x99ffffff, Align::Left);
    let rh = 66.0;
    let ry0 = my + 112.0;
    for (i, (t, glyph, _, icon)) in MENU.iter().enumerate() {
        let y = ry0 + i as f32 * rh;
        let on = app.zone == Zone::Menu && app.menu_sel == i;
        if on {
            g.pill(mx + 12.0, y + 4.0, mw - 24.0, rh - 8.0, (rh - 8.0) / 2.0, 0x2effffff);
        }
        match cus(app, "ui", icon) {
            Some(img) => g.image(&img, mx + 30.0, y + rh / 2.0 - 22.0, 44.0, 44.0, 0.0, 1.0),
            None => g.glyph(glyph, mx + 52.0, y + rh / 2.0, 28.0, accent),
        }
        g.text(F::Semi, 26.0, t, mx + 90.0, y + rh / 2.0 + 9.0, 0xffffffff, Align::Left);
        if on {
            g.chevron(mx + mw - 40.0, y + rh / 2.0, 0xffffffff);
        }
    }

    // ---- XL music widget
    let (ux, uy) = (mx + mw + 20.0, 32.0f32);
    let uw = rx - 20.0 - ux;
    let uh = 430.0;
    let on = app.zone == Zone::Music;
    if on {
        g.pill(ux - 4.0, uy - 4.0, uw + 8.0, uh + 8.0, 44.0, (accent & 0x00ffffff) | 0xcc000000);
    }
    g.glass(ux, uy, uw, uh, 40.0);
    let st = app.music.clone();
    match st.song.clone() {
        Some(sg) => {
            let cs = 230.0;
            let (ax, ay) = (ux + (uw - cs) / 2.0, uy + 24.0);
            g.shadow(ax, ay, cs, cs, 22.0, 1.5);
            match app.art.clone() {
                Some(img) => g.image(&img, ax, ay, cs, cs, 22.0, 1.0),
                None => {
                    g.pill(ax, ay, cs, cs, 22.0, 0x33ffffff);
                    g.note(ax + cs / 2.0, ay + cs / 2.0, 80.0, 0x80ffffff);
                }
            }
            let t = g.fit(F::Bold, 26.0, &sg.title, uw - 48.0);
            g.text(F::Bold, 26.0, &t, ux + uw / 2.0, ay + cs + 40.0, 0xffffffff, Align::Center);
            let a = g.fit(F::Semi, 20.0, &sg.artist, uw - 48.0);
            g.text(F::Semi, 20.0, &a, ux + uw / 2.0, ay + cs + 68.0, 0xb3ffffff, Align::Center);
            let dur = st.duration.max(1.0);
            let (px, pw, py) = (ux + 32.0, uw - 64.0, ay + cs + 90.0);
            g.pill(px, py, pw, 6.0, 3.0, 0x33ffffff);
            g.pill(px, py, (pw * st.position.min(dur) / dur).max(6.0), 6.0, 3.0, 0xe6ffffff);
            g.text(F::Med, 15.0, &mmss(st.position), px, py + 24.0, 0x99ffffff, Align::Left);
            g.text(F::Med, 15.0, &format!("-{}", mmss(dur - st.position)), px + pw, py + 24.0, 0x99ffffff, Align::Right);
            let cy = py + 46.0;
            let c = ux + uw / 2.0;
            g.skip(c - 80.0, cy, 30.0, 0xffffffff, false);
            if st.playing {
                g.pause(c, cy, 36.0, 0xffffffff);
            } else {
                g.play(c + 3.0, cy, 38.0, 0xffffffff);
            }
            g.skip(c + 80.0, cy, 30.0, 0xffffffff, true);
        }
        None => {
            g.note(ux + uw / 2.0, uy + 150.0, 110.0, 0x66ffffff);
            g.text(F::Bold, 28.0, "Not Playing", ux + uw / 2.0, uy + 280.0, 0xffffffff, Align::Center);
            g.text(F::Med, 20.0, "Press A to open Music", ux + uw / 2.0, uy + 314.0, 0x99ffffff, Align::Center);
        }
    }

    // ---- small widgets: battery ring + calendar
    let sy = uy + uh + 20.0;
    let sh = H as f32 - 32.0 - sy;
    let sw = (uw - 20.0) / 2.0;
    g.glass(ux, sy, sw, sh, 36.0);
    let (bcx, bcy, br) = (ux + sw / 2.0, sy + sh / 2.0 - 12.0, 66.0);
    g.arc(bcx, bcy, br, 0.0, std::f32::consts::TAU, 12.0, 0x33ffffff);
    let col = if chg { 0xff34c759 } else if pct <= 20 { 0xffff3b30 } else { 0xff34c759 };
    g.arc(bcx, bcy, br, -std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * pct.min(100) as f32 / 100.0, 12.0, col);
    g.text(F::Bold, 34.0, &format!("{pct}%"), bcx, bcy + 12.0, 0xffffffff, Align::Center);
    g.text(F::Med, 17.0, if chg { "Charging" } else { "Brick" }, bcx, sy + sh - 22.0, 0x99ffffff, Align::Center);

    let kx = ux + sw + 20.0;
    g.glass(kx, sy, sw, sh, 36.0);
    g.text(F::Semi, 20.0, &DAYS[wd_ as usize % 7].to_uppercase(), kx + sw / 2.0, sy + 50.0, accent, Align::Center);
    g.text(F::Bold, 92.0, &d.to_string(), kx + sw / 2.0, sy + 150.0, 0xffffffff, Align::Center);
    g.text(F::Med, 18.0, MONTHS[mo as usize % 12], kx + sw / 2.0, sy + sh - 22.0, 0x99ffffff, Align::Center);
}

fn item_row(app: &mut App, it: &Item) -> wd::Row {
    match it {
        Item::Act(_) => wd::Row::new(Icon::None, ""),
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
        Item::App(n, _) => {
            let icon = match cus(app, "app", n).or_else(|| app.theme.icon(&format!("{SD}/Tools/tg5040"), n)) {
                Some(img) => Icon::Image(img, 0.0),
                None => Icon::Letter(n.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()),
            };
            wd::Row::new(icon, n.clone())
        }
        Item::Setting(k) => match *k {
            "accent" => wd::Row::new(Icon::Glyph("palette"), "Accent colour").sub(if app.cfg.follow_theme { "From your NextUI theme" } else { "SaranPod red" }),
            "wallpaper" => wd::Row::new(Icon::Glyph("photo"), "Theme wallpaper").sub(if app.cfg.wallpaper { "On" } else { "Off — SaranPod glass" }),
            "nextui" => wd::Row::new(Icon::Glyph("games"), "Open NextUI menu").sub("Its settings, game switcher and tools").chevron(true),
            _ => wd::Row::new(Icon::Glyph("info"), "SaranPod for NextUI").sub("Theme v0.2 · Music + theme share one design"),
        },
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

/// Control Centre: volume, brightness, Wi-Fi + battery status.
fn draw_cc(g: &mut Gfx, app: &mut App, sel: usize) {
    g.rect(0.0, 0.0, W as f32, H as f32, 0x80000000);
    let (x, y, w, h) = (W as f32 / 2.0 - 330.0, 96.0, 660.0, 560.0);
    g.glass(x, y, w, h, 44.0);
    g.text(F::Bold, 34.0, "Control Centre", x + 40.0, y + 64.0, 0xffffffff, Align::Left);
    let accent = app.theme.accent;
    let sliders = [("Volume", "speaker", app.sys.volume() as f32 / 20.0), ("Brightness", "sun", app.sys.brightness() as f32 / 10.0)];
    for (i, (label, glyph, v)) in sliders.iter().enumerate() {
        let sy = y + 110.0 + i as f32 * 130.0;
        let on = sel == i;
        g.pill(x + 30.0, sy, w - 60.0, 100.0, 50.0, if on { 0x40ffffff } else { 0x1fffffff });
        g.pill(x + 30.0, sy, ((w - 60.0) * v).max(100.0), 100.0, 50.0, if on { 0xf2ffffff } else { 0xccffffff });
        g.glyph(glyph, x + 80.0, sy + 50.0, 34.0, 0xff1c1c20);
        g.text(F::Semi, 24.0, label, x + 120.0, sy + 58.0, 0xff1c1c20, Align::Left);
        if on {
            g.text(F::Bold, 24.0, &format!("{}%", (v * 100.0).round()), x + w - 60.0, sy + 58.0, if *v > 0.8 { 0xff1c1c20 } else { 0xffffffff }, Align::Right);
        }
    }
    let ty = y + 380.0;
    let wifi = app.sys.wifi();
    let (pct, chg) = app.sys.battery();
    let tiles = [(if wifi { "Wi-Fi on" } else { "Wi-Fi off" }, "wifi", wifi), (if chg { "Charging" } else { "On battery" }, "bolt", chg)];
    for (i, (label, glyph, onv)) in tiles.iter().enumerate() {
        let tx = x + 30.0 + i as f32 * ((w - 80.0) / 2.0 + 20.0);
        let tw = (w - 80.0) / 2.0;
        g.pill(tx, ty, tw, 100.0, 50.0, 0x1fffffff);
        g.circle(tx + 54.0, ty + 50.0, 32.0, if *onv { accent } else { 0x33ffffff });
        g.glyph(glyph, tx + 54.0, ty + 50.0, 30.0, 0xffffffff);
        g.text(F::Semi, 22.0, label, tx + 100.0, ty + 44.0, 0xffffffff, Align::Left);
        let sub = if i == 0 { String::from("Change in NextUI menu") } else { format!("{pct}%") };
        g.text(F::Med, 17.0, &sub, tx + 100.0, ty + 70.0, 0x99ffffff, Align::Left);
    }
    wd::hints(g, &[("◀ ▶", "Adjust")], &[("B", "Close")]);
}

// ---------------------------------------------------------------- main

fn main() {
    saranpod_ui::init_log("SaranPod");
    log("SaranPod theme starting");
    let sys = saranpod_ui::sys::Sys::new();
    let cfg = Cfg::load();
    let theme = Theme::load(cfg.follow_theme);

    let sdl = sdl2::init().expect("sdl");
    let video = sdl.video().expect("video");
    let joy = sdl.joystick().expect("joystick");
    let _sticks: Vec<_> = (0..joy.num_joysticks().unwrap_or(0)).filter_map(|i| joy.open(i).ok()).collect();
    let win = video.window("SaranPod", W, H).fullscreen_desktop().build().expect("window");
    let mut canvas = win.into_canvas().accelerated().present_vsync().build().expect("canvas");
    let tc = canvas.texture_creator();
    let mut tex = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).expect("texture");
    let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "res/fonts".into());
    let mut g = Gfx::new(gfx::Fonts::load(&font_dir));

    // remember where we were (restored after an app / game / Music returns)
    let resume = std::fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
    let mut app = App {
        sys,
        theme,
        cfg,
        stack: vec![],
        zone: Zone::Menu,
        menu_sel: 0,
        dock_sel: 0,
        music: State::default(),
        art_path: String::new(),
        art: None,
        cc: None,
        toast: None,
        quit: false,
    };
    for l in resume.lines() {
        match l.split_once('=') {
            Some(("zone", "music")) => app.zone = Zone::Music,
            Some(("zone", "dock")) => app.zone = Zone::Dock,
            Some(("menu", v)) => app.menu_sel = v.parse().unwrap_or(0).min(MENU.len() - 1),
            Some(("dock", v)) => app.dock_sel = v.parse().unwrap_or(0).min(DOCK.len() - 1),
            _ => {}
        }
    }

    let mut events = sdl.event_pump().unwrap();
    let mut screen_on = true;
    let mut held: Option<(i32, Instant, Instant)> = None;
    let mut last_draw = Instant::now() - Duration::from_secs(10);
    let mut last_poll = Instant::now() - Duration::from_secs(10);
    let mut dirty = true;
    'run: loop {
        let mut moves: Vec<i32> = vec![];
        let first = events.wait_event_timeout(if screen_on { 16 } else { 250 });
        let mut evs: Vec<Event> = first.into_iter().collect();
        evs.extend(events.poll_iter());
        for e in evs {
            dirty = true;
            match e {
                Event::Quit { .. } => break 'run,
                Event::KeyDown { scancode: Some(Scancode::Power), repeat: false, .. } => {
                    screen_on = !screen_on;
                    app.sys.backlight(screen_on);
                }
                Event::JoyButtonDown { button_idx, .. } if screen_on => {
                    // Control Centre overlay
                    if let Some(sel) = app.cc {
                        match button_idx {
                            B_B | B_SELECT | B_MENU => app.cc = None,
                            _ => {}
                        }
                        let _ = sel;
                        continue;
                    }
                    let home = app.stack.is_empty();
                    match button_idx {
                        B_A => {
                            if home {
                                match app.zone {
                                    Zone::Menu => app.act(MENU[app.menu_sel].2.clone()),
                                    Zone::Music => {
                                        if app.music.song.is_some() {
                                            ipc::send("toggle");
                                        } else {
                                            app.act(Act::Music);
                                        }
                                    }
                                    Zone::Dock => app.act(DOCK[app.dock_sel].2.clone()),
                                }
                            } else {
                                app.activate();
                            }
                        }
                        B_B => {
                            app.stack.pop();
                        }
                        B_START => {
                            ipc::send("toggle");
                        }
                        B_SELECT => app.cc = Some(0),
                        B_L1 => {
                            ipc::send("prev");
                        }
                        B_R1 => {
                            ipc::send("next");
                        }
                        B_Y | B_X => {
                            if home && app.zone == Zone::Music && app.music.song.is_some() {
                                app.act(Act::NowPlaying);
                            }
                        }
                        B_MENU => {
                            app.stack.clear();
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
                    if let Some(sel) = app.cc {
                        if dy != 0 {
                            app.cc = Some((sel as i32 + dy).clamp(0, 1) as usize);
                        }
                        if dx != 0 {
                            if sel == 0 {
                                app.sys.set_volume(app.sys.volume() + dx * 2);
                            } else {
                                app.sys.set_brightness(app.sys.brightness() + dx);
                            }
                        }
                        held = None;
                        continue;
                    }
                    if app.stack.is_empty() {
                        held = None;
                        match app.zone {
                            Zone::Menu => {
                                if dy != 0 {
                                    app.menu_sel = (app.menu_sel as i32 + dy).rem_euclid(MENU.len() as i32) as usize;
                                }
                                if dx > 0 {
                                    app.zone = Zone::Music;
                                }
                            }
                            Zone::Music => {
                                if dx > 0 {
                                    app.zone = Zone::Dock;
                                }
                                if dx < 0 {
                                    app.zone = Zone::Menu;
                                }
                                if dy != 0 && app.music.song.is_some() {
                                    app.sys.set_volume(app.sys.volume() - dy);
                                }
                            }
                            Zone::Dock => {
                                if dy != 0 {
                                    app.dock_sel = (app.dock_sel as i32 + dy).rem_euclid(DOCK.len() as i32) as usize;
                                }
                                if dx < 0 {
                                    app.zone = Zone::Music;
                                }
                            }
                        }
                    } else {
                        held = if dy != 0 { Some((dy, Instant::now(), Instant::now())) } else { None };
                        if dy != 0 {
                            moves.push(dy);
                        }
                        if dx != 0 {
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

        // music service (if it's running)
        if last_poll.elapsed() > Duration::from_millis(400) {
            last_poll = Instant::now();
            let ns = ipc::state().unwrap_or_default();
            if ns.song != app.music.song || ns.playing != app.music.playing {
                dirty = true;
            }
            if ns.art != app.art_path {
                app.art_path = ns.art.clone();
                app.art = std::fs::read(&ns.art).ok().and_then(|b| gfx::decode(&b, 600));
                dirty = true;
            }
            app.music = ns;
        }

        if !screen_on {
            continue;
        }
        let animating = app.stack.last().map(|s| s.st.animating(s.items.len())).unwrap_or(false);
        let toast_live = app.toast.as_ref().map(|t| t.1.elapsed() < Duration::from_millis(1800)).unwrap_or(false);
        if !toast_live {
            app.toast = None;
        }
        let period = if app.music.playing { 500 } else { 10_000 };
        if Gfx::shot_pending() {
            dirty = true;
        }
        if !(dirty || animating || toast_live || last_draw.elapsed() > Duration::from_millis(period)) {
            continue;
        }
        dirty = false;
        last_draw = Instant::now();
        if app.stack.is_empty() {
            draw_home(&mut g, &mut app);
        } else {
            draw_screen(&mut g, &mut app);
        }
        if let Some(sel) = app.cc {
            draw_cc(&mut g, &mut app, sel);
        }
        if let Some((s, _)) = app.toast.clone() {
            wd::toast(&mut g, &s);
        }
        g.maybe_shot();
        tex.update(None, g.px.data(), (W * 4) as usize).ok();
        canvas.copy(&tex, None, None).ok();
        canvas.present();
    }
    let z = match app.zone {
        Zone::Menu => "menu",
        Zone::Music => "music",
        Zone::Dock => "dock",
    };
    let _ = std::fs::write("/tmp/saranpod_resume", format!("zone={z}\nmenu={}\ndock={}\n", app.menu_sel, app.dock_sel));
    app.sys.backlight(true);
    log("SaranPod theme exit");
}
