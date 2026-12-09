// SaranPod for NextUI (TrimUI Brick): an iOS 27 style Navidrome player.
mod api;
mod gfx;
mod player;
mod sys;

use api::{Entry, Kind, Server, Song};
use gfx::{Align, F, Gfx, H, RED, W};
use player::{Cmd, Player, Sink};
use sdl2::event::Event;
use sdl2::keyboard::Scancode;
use sdl2::pixels::PixelFormatEnum;
use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const LOG: &str = "/mnt/SDCARD/.userdata/tg5040/logs/SaranPod.txt";

pub fn log(msg: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(LOG) {
        let _ = writeln!(f, "{msg}");
    }
    eprintln!("{msg}");
}

// ---- buttons (NextUI tg5040 joystick map)
const B_B: u8 = 0;
const B_A: u8 = 1;
const B_Y: u8 = 2;
const B_X: u8 = 3;
const B_L1: u8 = 4;
const B_R1: u8 = 5;
const B_SELECT: u8 = 6;
const B_START: u8 = 7;
const B_MENU: u8 = 8;

#[derive(Clone)]
enum Row {
    Menu(&'static str, &'static str, &'static str), // title, action, glyph
    Play,
    Shuffle,
    E(Entry),
    App(String, String), // name, launch.sh path
}

#[derive(Clone)]
enum Load {
    Playlists,
    Artists,
    Albums,
    Recent,
    Starred,
    Artist(String),
    Album(String),
    Playlist(String),
}

struct Page {
    title: String,
    cover: String,
    rows: Vec<Row>,
    sel: usize,
    scroll: f32,
    loading: bool,
    error: Option<String>,
    collection: bool, // album / playlist: big cover on the left, Play + Shuffle
    serial: u64,
}

impl Page {
    fn songs(&self) -> Vec<Song> {
        self.rows.iter().filter_map(|r| if let Row::E(Entry { kind: Kind::Song(s), .. }) = r { Some(s.clone()) } else { None }).collect()
    }
    fn pair(&self) -> bool {
        self.collection && matches!(self.rows.first(), Some(Row::Play))
    }
    fn target(&self) -> f32 {
        let pair = self.pair();
        let vr = if pair { self.sel.saturating_sub(1) } else { self.sel } as f32;
        let vrows = if pair { self.rows.len().saturating_sub(1) } else { self.rows.len() } as f32;
        (vr - (ROWS / 2) as f32).clamp(0.0, (vrows - ROWS as f32).max(0.0))
    }
}

enum Msg {
    Loaded(u64, Result<Vec<Entry>, String>),
    Cover(String, Option<Pixmap>),
    PlayNow(Result<Vec<Entry>, String>),
}

struct App {
    srv: Server,
    player: Player,
    sys: sys::Sys,
    stack: Vec<Page>,
    now: bool, // Now Playing screen shown
    covers: HashMap<String, Pixmap>,
    asked: HashSet<String>,
    cover_tx: Sender<(String, u32)>,
    tx: Sender<Msg>,
    art: Option<Pixmap>,
    art_key: String,
    backdrop: Option<Pixmap>,
    serial: u64,
    toast: Option<(String, Instant)>,
    quit: bool,
}

const ROWS: usize = 7;

fn page(title: &str, rows: Vec<Row>) -> Page {
    Page { title: title.into(), cover: String::new(), rows, sel: 0, scroll: -1.0, loading: false, error: None, collection: false, serial: 0 }
}

/// SaranPod's own home (when it is the Brick's home screen).
fn home_page() -> Page {
    let m = |t, a, g| Row::Menu(t, a, g);
    page(
        "SaranPod",
        vec![
            m("Music", "music", "note"),
            m("Now Playing", "now", "now"),
            m("Apps", "apps", "apps"),
            m("Games", "games", "games"),
            m("Restart", "reboot", "restart"),
            m("Power Off", "poweroff", "power"),
        ],
    )
}

/// Every NextUI tool pak on the card, by its pak.json name.
fn apps_page() -> Page {
    let dir = "/mnt/SDCARD/Tools/tg5040";
    let mut apps: Vec<(String, String)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    let file = p.file_name()?.to_str()?.to_string();
                    let name = file.strip_suffix(".pak")?.to_string();
                    if name == "SaranPod" || !p.join("launch.sh").exists() {
                        return None;
                    }
                    Some((name, p.join("launch.sh").to_string_lossy().into_owned()))
                })
                .collect()
        })
        .unwrap_or_default();
    apps.sort_by_key(|a| a.0.to_lowercase());
    page("Apps", apps.into_iter().map(|(n, p)| Row::App(n, p)).collect())
}

impl App {
    fn home() -> Page {
        let m = |t, a, g| Row::Menu(t, a, g);
        Page {
            title: "Music".into(),
            cover: String::new(),
            rows: vec![
                m("Playlists", "playlists", "playlist"),
                m("Artists", "artists", "artist"),
                m("Albums", "albums", "album"),
                m("Recently Added", "recent", "recent"),
                m("Favourites", "starred", "heart"),
                m("Shuffle All", "shuffle", "shuffle"),
            ],
            sel: 0,
            scroll: -1.0,
            loading: false,
            error: None,
            collection: false,
            serial: 0,
        }
    }

    fn open(&mut self, title: String, cover: String, what: Load, collection: bool) {
        self.serial += 1;
        let serial = self.serial;
        self.stack.push(Page { title, cover, rows: vec![], sel: 0, scroll: -1.0, loading: true, error: None, collection, serial });
        let srv = self.srv.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = match what {
                Load::Playlists => srv.playlists(),
                Load::Artists => srv.artists(),
                Load::Albums => srv.album_list("alphabeticalByName", 500),
                Load::Recent => srv.album_list("newest", 100),
                Load::Starred => srv.starred(),
                Load::Artist(id) => srv.artist_albums(&id),
                Load::Album(id) => srv.album(&id),
                Load::Playlist(id) => srv.playlist(&id),
            };
            let _ = tx.send(Msg::Loaded(serial, r));
        });
    }

    fn cover(&mut self, id: &str, size: u32) -> Option<Pixmap> {
        if id.is_empty() {
            return None;
        }
        let key = format!("{id}@{size}");
        if !self.covers.contains_key(&key) && self.asked.insert(key.clone()) {
            let _ = self.cover_tx.send((id.to_string(), size));
        }
        self.covers.get(&key).cloned()
    }

    fn activate(&mut self) {
        let Some(p) = self.stack.last() else { return };
        let Some(row) = p.rows.get(p.sel).cloned() else { return };
        match row {
            Row::Menu(t, a, _) => match a {
                "playlists" => self.open(t.into(), String::new(), Load::Playlists, false),
                "artists" => self.open(t.into(), String::new(), Load::Artists, false),
                "albums" => self.open(t.into(), String::new(), Load::Albums, false),
                "recent" => self.open(t.into(), String::new(), Load::Recent, false),
                "starred" => self.open(t.into(), String::new(), Load::Starred, true),
                "music" => self.stack.push(App::home()),
                "now" => self.now = self.player.current().is_some(),
                "apps" => self.stack.push(apps_page()),
                "games" => {
                    let _ = std::fs::write("/tmp/saranpod_games", "");
                    self.quit = true;
                }
                "poweroff" | "reboot" => {
                    let _ = std::fs::write(format!("/tmp/{a}"), "");
                    self.quit = true;
                }
                "shuffle" => {
                    self.toast("Shuffling your library…");
                    let srv = self.srv.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(Msg::PlayNow(srv.random(100)));
                    });
                }
                _ => {}
            },
            Row::Play | Row::Shuffle => {
                let mut songs = p.songs();
                if matches!(row, Row::Shuffle) {
                    shuffle(&mut songs);
                }
                if !songs.is_empty() {
                    self.player.send(Cmd::Play(songs, 0));
                    self.now = true;
                }
            }
            Row::App(_, path) => {
                let _ = std::fs::write("/tmp/next", format!("'{path}'"));
                self.quit = true;
            }
            Row::E(e) => match e.kind {
                Kind::Playlist => self.open(e.title, e.cover, Load::Playlist(e.id), true),
                Kind::Artist => self.open(e.title, e.cover, Load::Artist(e.id), false),
                Kind::Album => self.open(e.title, e.cover, Load::Album(e.id), true),
                Kind::Song(_) => {
                    let songs = p.songs();
                    let idx = p.rows[..p.sel].iter().filter(|r| matches!(r, Row::E(Entry { kind: Kind::Song(_), .. }))).count();
                    self.player.send(Cmd::Play(songs, idx));
                    self.now = true;
                }
            },
        }
    }

    fn toast(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now()));
    }

    fn star_current(&mut self) {
        let Some(sg) = self.player.current() else { return };
        let on = !sg.starred;
        {
            let mut st = self.player.sh.status.lock().unwrap();
            let i = st.index;
            if let Some(s) = st.queue.get_mut(i) {
                s.starred = on;
            }
        }
        let srv = self.srv.clone();
        let id = sg.id.clone();
        std::thread::spawn(move || srv.star(&id, on));
        self.toast(if on { "Added to Favourites" } else { "Removed from Favourites" });
    }
}

fn shuffle<T>(v: &mut [T]) {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64 | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

fn clock() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

fn mmss(t: f32) -> String {
    let t = t.max(0.0) as u32;
    format!("{}:{:02}", t / 60, t % 60)
}

// ---------------------------------------------------------------- drawing

fn draw_status(g: &mut Gfx, app: &App) {
    g.text(F::Semi, 24.0, &clock(), 48.0, 52.0, 0xffffffff, Align::Left);
    let (pct, chg) = app.sys.battery();
    g.battery(W as f32 - 48.0 - 44.0, 44.0, pct, chg, 0xffffffff);
    let ps = format!("{pct}%");
    g.text(F::Semi, 19.0, &ps, W as f32 - 48.0 - 52.0, 51.0, 0xffffffff, Align::Right);
    let pw = g.fonts.width(F::Semi, 19.0, &ps);
    g.wifi(W as f32 - 48.0 - 52.0 - pw - 26.0, 44.0, app.sys.wifi(), 0xffffffff);
}

fn backdrop(g: &mut Gfx, app: &App) {
    match &app.backdrop {
        Some(b) => g.blit(b),
        None => {
            g.fill(0xff101014);
            for i in 0..12 {
                g.circle(820.0, 120.0, 520.0 - i as f32 * 36.0, 0x06fa2d48);
            }
        }
    }
}

fn draw_list(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    draw_status(g, app);
    let depth = app.stack.len();
    let back = if depth > 1 { Some(format!("‹ {}", app.stack[depth - 2].title)) } else { None };
    let (title, cover_id, collection, count) = {
        let p = app.stack.last().unwrap();
        (p.title.clone(), p.cover.clone(), p.collection, p.songs().len())
    };
    let fg = 0xffffffffu32;
    let dim = 0x99ffffffu32;
    let (top, row_h) = if collection { (92.0f32, 78.0f32) } else { (172.0, 68.0) };
    let card;
    if collection {
        let (lx, lw, cs) = (32.0f32, 330.0f32, 290.0f32);
        let (cx, cy) = (lx + (lw - cs) / 2.0, 84.0);
        g.shadow(cx, cy, cs, cs, 18.0, 1.6);
        match app.cover(&cover_id, 600) {
            Some(img) => g.image(&img, cx, cy, cs, cs, 18.0, 1.0),
            None => {
                g.pill(cx, cy, cs, cs, 18.0, 0x26ffffff);
                g.glyph(if title == "Favourites" { "heart" } else { "note" }, cx + cs / 2.0, cy + cs / 2.0, 90.0, dim);
            }
        }
        let tx = lx + lw / 2.0;
        let t = g.fit(F::Bold, 28.0, &title, lw);
        g.text(F::Bold, 28.0, &t, tx, cy + cs + 46.0, fg, Align::Center);
        if let Some(b) = &back {
            let b = g.fit(F::Semi, 22.0, b, lw);
            g.text(F::Semi, 22.0, &b, tx, cy + cs + 80.0, RED, Align::Center);
        }
        g.text(F::Med, 19.0, &format!("{count} song{}", if count == 1 { "" } else { "s" }), tx, cy + cs + 110.0, dim, Align::Center);
        card = (lx + lw + 20.0, top - 8.0, W as f32 - 32.0 - (lx + lw + 20.0), ROWS as f32 * row_h + 16.0);
    } else {
        let mut hx = 48.0;
        if depth > 1 {
            if let Some(img) = app.cover(&cover_id, 600) {
                g.image(&img, hx, 72.0, 86.0, 86.0, 14.0, 1.0);
                hx += 106.0;
            }
        }
        let t = g.fit(F::Bold, 46.0, &title, W as f32 - 48.0 - hx);
        g.text(F::Bold, 46.0, &t, hx, 124.0, fg, Align::Left);
        let crumb = back.clone().unwrap_or_else(|| "Navidrome library".into());
        let w = g.text(if back.is_some() { F::Semi } else { F::Med }, 21.0, &crumb, hx, 156.0, if back.is_some() { RED } else { dim }, Align::Left);
        let n = app.stack.last().unwrap().rows.len();
        if depth > 1 && n > 0 {
            g.text(F::Med, 21.0, &format!("   ·   {n} item{}", if n == 1 { "" } else { "s" }), hx + w, 156.0, dim, Align::Left);
        }
        card = (32.0, top - 8.0, W as f32 - 64.0, ROWS as f32 * row_h + 16.0);
    }
    let (cx0, cy0, cw, ch) = card;
    g.glass(cx0, cy0, cw, ch, 40.0);

    let (loading, error, nrows, pair) = {
        let p = app.stack.last().unwrap();
        (p.loading, p.error.clone(), p.rows.len(), p.pair())
    };
    if nrows == 0 {
        let m = error.unwrap_or_else(|| if loading { "Loading…".into() } else { "Nothing here".into() });
        let m = g.fit(F::Semi, 28.0, &m, cw - 80.0);
        g.text(F::Semi, 28.0, &m, cx0 + cw / 2.0, cy0 + ch / 2.0 + 10.0, dim, Align::Center);
        draw_mini(g, app);
        return;
    }
    let vrows = if pair { nrows - 1 } else { nrows };
    {
        let p = app.stack.last_mut().unwrap();
        let target = p.target();
        if p.scroll < 0.0 || (p.scroll - target).abs() <= 0.01 {
            p.scroll = target;
        } else {
            p.scroll += (target - p.scroll) * 0.35;
        }
    }
    let (scroll, sel) = {
        let p = app.stack.last().unwrap();
        (p.scroll, p.sel)
    };
    let text_x = cx0 + 92.0;
    let text_w = cx0 + cw - 70.0 - text_x;
    let first = scroll.floor().max(0.0) as usize;
    let last = (first + ROWS).min(vrows.saturating_sub(1));
    let current_id = app.player.current().map(|c| c.id).unwrap_or_default();
    for vr in first..=last {
        let y = top + (vr as f32 - scroll) * row_h;
        if y < cy0 - row_h * 0.5 || y + row_h > cy0 + ch + row_h * 0.5 {
            continue;
        }
        let cyr = y + row_h / 2.0;
        if pair && vr == 0 {
            let gap = 12.0;
            let bw = (cw - 24.0 - gap) / 2.0;
            for k in 0..2 {
                let bx = cx0 + 12.0 + k as f32 * (bw + gap);
                let on = sel == k;
                g.pill(bx, y + 6.0, bw, row_h - 12.0, (row_h - 12.0) / 2.0, if on { RED } else { 0x24ffffff });
                let c = if on { 0xffffffff } else { RED };
                let word = if k == 0 { "Play" } else { "Shuffle" };
                let tw = g.fonts.width(F::Bold, 27.0, word);
                let gx = bx + bw / 2.0 - (tw + 40.0) / 2.0;
                if k == 0 {
                    g.play(gx + 12.0, cyr, 24.0, c);
                } else {
                    g.glyph("shuffle", gx + 12.0, cyr, 28.0, c);
                }
                g.text(F::Bold, 27.0, word, gx + 40.0, cyr + 10.0, c, Align::Left);
            }
            continue;
        }
        let i = if pair { vr + 1 } else { vr };
        let row = app.stack.last().unwrap().rows[i].clone();
        let is_sel = i == sel;
        if is_sel {
            g.pill(cx0 + 12.0, y + 4.0, cw - 24.0, row_h - 8.0, (row_h - 8.0) / 2.0, 0x2effffff);
        }
        let ix = cx0 + 50.0;
        let (title, sub, dir) = match &row {
            Row::Menu(t, a, glyph) => {
                g.glyph(glyph, ix, cyr, 30.0, RED);
                (t.to_string(), String::new(), !matches!(*a, "shuffle" | "poweroff" | "reboot" | "now"))
            }
            Row::App(name, _) => {
                g.pill(ix - 24.0, cyr - 24.0, 48.0, 48.0, 14.0, 0x26ffffff);
                let ch: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                g.text(F::Bold, 24.0, &ch, ix, cyr + 9.0, fg, Align::Center);
                (name.clone(), String::new(), false)
            }
            Row::E(e) => {
                let cz = (29.0f32).min(row_h / 2.0 - 6.0);
                let round = if matches!(e.kind, Kind::Artist) { cz } else { 10.0 };
                let playing_now = matches!(&e.kind, Kind::Song(s) if s.id == current_id);
                if playing_now {
                    g.glyph("now", ix, cyr, 26.0, RED);
                } else if let Some(img) = app.cover(&e.cover, 96) {
                    g.image(&img, ix - cz, cyr - cz, cz * 2.0, cz * 2.0, round, 1.0);
                } else {
                    g.pill(ix - cz, cyr - cz, cz * 2.0, cz * 2.0, round, 0x26ffffff);
                    g.glyph(if matches!(e.kind, Kind::Artist) { "artist" } else { "note" }, ix, cyr, 26.0, dim);
                }
                if matches!(&e.kind, Kind::Song(s) if s.starred) {
                    g.heart(cx0 + cw - 46.0, cyr, 20.0, RED);
                }
                (e.title.clone(), e.sub.clone(), !matches!(e.kind, Kind::Song(_)))
            }
            _ => (String::new(), String::new(), false),
        };
        if sub.is_empty() {
            let t = g.fit(F::Semi, 29.0, &title, text_w);
            g.text(F::Semi, 29.0, &t, text_x, cyr + 10.0, fg, Align::Left);
        } else {
            let t = g.fit(F::Semi, 26.0, &title, text_w);
            g.text(F::Semi, 26.0, &t, text_x, cyr - 2.0, fg, Align::Left);
            let s = g.fit(F::Med, 21.0, &sub, text_w);
            g.text(F::Med, 21.0, &s, text_x, cyr + 25.0, dim, Align::Left);
        }
        if dir {
            g.chevron(cx0 + cw - 46.0, cyr, if is_sel { fg } else { dim });
        }
        if !is_sel && i + 1 != sel && i + 1 < nrows {
            g.rect(text_x, y + row_h - 1.0, cx0 + cw - 40.0 - text_x, 1.0, 0x1fffffff);
        }
    }
    if vrows > ROWS {
        let tr = ch - 48.0;
        let th = (tr * ROWS as f32 / vrows as f32).max(40.0);
        let ty = cy0 + 24.0 + (tr - th) * (scroll / (vrows - ROWS) as f32);
        g.pill(cx0 + cw - 14.0, ty, 5.0, th, 3.0, 0x66ffffff);
    }
    draw_mini(g, app);
}

/// iOS 27 Music floating capsule player.
fn draw_mini(g: &mut Gfx, app: &mut App) {
    let Some(sg) = app.player.current() else { return };
    let (bw, bh) = (560.0f32, 72.0f32);
    let (x, y) = (W as f32 / 2.0 - bw / 2.0, H as f32 - 32.0 - bh + 8.0);
    g.glass(x, y, bw, bh, bh / 2.0);
    let (ax, ay, asz) = (x + 12.0, y + 10.0, bh - 20.0);
    match app.art.clone() {
        Some(img) => g.image(&img, ax, ay, asz, asz, 10.0, 1.0),
        None => g.pill(ax, ay, asz, asz, 10.0, 0x26ffffff),
    }
    let tx = ax + asz + 14.0;
    let tw = x + bw - 170.0 - tx;
    let t = g.fit(F::Semi, 21.0, &sg.title, tw);
    g.text(F::Semi, 21.0, &t, tx, y + 32.0, 0xffffffff, Align::Left);
    let a = g.fit(F::Med, 17.0, &sg.artist, tw);
    g.text(F::Med, 17.0, &a, tx, y + 56.0, 0x99ffffff, Align::Left);
    let cy = y + bh / 2.0;
    g.skip(x + bw - 146.0, cy, 26.0, 0xffffffff, false);
    if app.player.playing() {
        g.pause(x + bw - 92.0, cy, 30.0, 0xffffffff);
    } else {
        g.play(x + bw - 88.0, cy, 30.0, 0xffffffff);
    }
    g.skip(x + bw - 40.0, cy, 26.0, 0xffffffff, true);
}

/// iOS 27 Now Playing: big art on the left, details on the right.
fn draw_now(g: &mut Gfx, app: &mut App) {
    backdrop(g, app);
    draw_status(g, app);
    let st = app.player.sh.status.lock().unwrap().clone();
    let Some(sg) = st.queue.get(st.index).cloned() else {
        g.text(F::Semi, 30.0, "Nothing playing", W as f32 / 2.0, H as f32 / 2.0, 0x99ffffff, Align::Center);
        return;
    };
    let (m, art) = (48.0f32, 456.0f32);
    let size = art * if app.player.playing() { 1.0 } else { 0.9 };
    let (acx, acy) = (m + art / 2.0, 392.0);
    let (ax, ay) = (acx - size / 2.0, acy - size / 2.0);
    g.shadow(ax, ay, size, size, 30.0, 3.0);
    match app.art.clone() {
        Some(img) => g.image(&img, ax, ay, size, size, 30.0, 1.0),
        None => {
            g.pill(ax, ay, size, size, 30.0, 0xff2c2c30);
            g.note(acx, acy, 130.0, 0x66ffffff);
        }
    }
    let x = m + art + 56.0;
    let w = W as f32 - m - x;
    let t = g.fit(F::Bold, 36.0, &sg.title, w - 40.0);
    g.text(F::Bold, 36.0, &t, x, 236.0, 0xffffffff, Align::Left);
    if sg.starred {
        g.heart(W as f32 - m - 14.0, 224.0, 26.0, RED);
    }
    let a = g.fit(F::Semi, 27.0, &sg.artist, w);
    g.text(F::Semi, 27.0, &a, x, 276.0, 0xb3ffffff, Align::Left);
    if !sg.album.is_empty() && sg.album != sg.artist && sg.album != sg.title {
        let al = g.fit(F::Med, 22.0, &sg.album, w);
        g.text(F::Med, 22.0, &al, x, 310.0, 0x80ffffff, Align::Left);
    }
    // progress (light fill shows how much is already in RAM)
    let dur = st.duration.max(1.0);
    let pos = app.player.position().min(dur);
    let py = 392.0;
    g.pill(x, py - 4.0, w, 8.0, 4.0, 0x33ffffff);
    g.pill(x, py - 4.0, w * st.loaded.clamp(0.0, 1.0), 8.0, 4.0, 0x26ffffff);
    g.pill(x, py - 4.0, (w * pos / dur).max(8.0), 8.0, 4.0, 0xe6ffffff);
    g.text(F::Med, 19.0, &mmss(pos), x, py + 34.0, 0x99ffffff, Align::Left);
    g.text(F::Med, 19.0, &format!("-{}", mmss(dur - pos)), x + w, py + 34.0, 0x99ffffff, Align::Right);
    let label = if let Some(e) = &st.error {
        g.fit(F::Semi, 16.0, e, w * 0.6)
    } else if st.buffering {
        "Buffering…".into()
    } else if !app.srv.quality.starts_with("mp3") && matches!(sg.suffix.as_str(), "flac" | "alac" | "wav") {
        "Lossless".into()
    } else {
        sg.suffix.to_uppercase()
    };
    let lc = if st.error.is_some() { RED } else { 0x99ffffff };
    let lw = g.fonts.width(F::Semi, 16.0, &label) + 20.0;
    g.pill(x + w / 2.0 - lw / 2.0, py + 16.0, lw, 26.0, 13.0, 0x1fffffff);
    g.text(F::Semi, 16.0, &label, x + w / 2.0, py + 35.0, lc, Align::Center);

    // transport
    let (ty, c) = (500.0, x + w / 2.0);
    g.skip(c - 120.0, ty, 46.0, 0xffffffff, false);
    if app.player.playing() {
        g.pause(c, ty, 56.0, 0xffffffff);
    } else {
        g.play(c + 4.0, ty, 58.0, 0xffffffff);
    }
    g.skip(c + 120.0, ty, 46.0, 0xffffffff, true);

    // volume (the Brick's volume buttons, or up/down here)
    let vy = 590.0;
    let (vl, vr) = (x + 40.0, x + w - 40.0);
    g.glyph("speaker", x + 12.0, vy, 26.0, 0x99ffffff);
    g.glyph("speaker", x + w - 12.0, vy, 30.0, 0xccffffff);
    let vol = app.sys.volume() as f32 / 20.0;
    g.pill(vl, vy - 3.5, vr - vl, 7.0, 3.5, 0x40ffffff);
    g.pill(vl, vy - 3.5, (vr - vl) * vol, 7.0, 3.5, 0xe6ffffff);

    if let Some(nx) = st.queue.get(st.index + 1) {
        let s = g.fit(F::Med, 19.0, &format!("Up next: {} — {}", nx.title, nx.artist), w);
        g.text(F::Med, 19.0, &s, x, 660.0, 0x80ffffff, Align::Left);
    }
    g.text(F::Med, 17.0, &format!("{} of {}", st.index + 1, st.queue.len()), acx, 698.0, 0x80ffffff, Align::Center);
}

fn draw_toast(g: &mut Gfx, app: &mut App) {
    let Some((s, t)) = &app.toast else { return };
    if t.elapsed() > Duration::from_millis(1800) {
        app.toast = None;
        return;
    }
    let s = s.clone();
    let w = g.fonts.width(F::Semi, 22.0, &s) + 48.0;
    g.glass(W as f32 / 2.0 - w / 2.0, 70.0, w, 52.0, 26.0);
    g.text(F::Semi, 22.0, &s, W as f32 / 2.0, 104.0, 0xffffffff, Align::Center);
}

// ---------------------------------------------------------------- main

fn main() {
    let _ = std::fs::create_dir_all("/mnt/SDCARD/.userdata/tg5040/logs");
    let _ = std::fs::write(LOG, "");
    log("SaranPod starting");
    let Some(srv) = Server::load() else {
        log("no navidrome.cfg found");
        return;
    };
    let sys = sys::Sys::new();
    sys.cpu(600_000, 1_200_000);

    let sdl = sdl2::init().expect("sdl");
    let video = sdl.video().expect("video");
    let audio = sdl.audio().expect("audio");
    let joy = sdl.joystick().expect("joystick");
    let _sticks: Vec<_> = (0..joy.num_joysticks().unwrap_or(0)).filter_map(|i| joy.open(i).ok()).collect();
    let win = video.window("SaranPod", W, H).fullscreen_desktop().build().expect("window");
    let mut canvas = win.into_canvas().accelerated().present_vsync().build().expect("canvas");
    let tc = canvas.texture_creator();
    let mut tex = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).expect("texture");

    let player = Player::new(srv.clone());
    let dev = audio
        .open_playback(None, &sdl2::audio::AudioSpecDesired { freq: Some(player::RATE as i32), channels: Some(2), samples: Some(2048) }, |_| Sink(player.sh.clone()))
        .expect("audio");
    dev.resume();

    let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "res/fonts".into());
    let mut g = Gfx::new(gfx::Fonts::load(&font_dir));

    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
    // two cover workers
    let (cover_tx, cover_rx) = channel::<(String, u32)>();
    let cover_rx = std::sync::Arc::new(std::sync::Mutex::new(cover_rx));
    for _ in 0..2 {
        let (srv, rx2, tx2) = (srv.clone(), cover_rx.clone(), tx.clone());
        std::thread::spawn(move || {
            loop {
                let job = rx2.lock().unwrap().recv();
                let Ok((id, size)) = job else { return };
                let px = srv.cover_bytes(&id, size).and_then(|b| gfx::decode(&b, size));
                if tx2.send(Msg::Cover(format!("{id}@{size}"), px)).is_err() {
                    return;
                }
            }
        });
    }

    let mut app = App {
        srv,
        player,
        sys,
        stack: vec![if std::env::var("SARANPOD_HOME").is_ok() { home_page() } else { App::home() }],
        now: false,
        covers: HashMap::new(),
        asked: HashSet::new(),
        cover_tx,
        tx,
        art: None,
        art_key: String::new(),
        backdrop: None,
        serial: 0,
        toast: None,
        quit: false,
    };
    let home_mode = std::env::var("SARANPOD_HOME").is_ok();

    let mut events = sdl.event_pump().unwrap();
    let mut screen_on = true;
    let mut held: Option<(i32, Instant, Instant)> = None; // dy, since, last repeat
    let mut last_draw = Instant::now() - Duration::from_secs(10);
    let mut dirty = true;
    'run: loop {
        // ---- input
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
                    log(&format!("screen {}", if screen_on { "on" } else { "off" }));
                }
                Event::JoyButtonDown { button_idx, .. } if screen_on => match button_idx {
                    B_A => {
                        if app.now {
                            app.player.toggle();
                        } else {
                            app.activate();
                        }
                    }
                    B_B => {
                        if app.now {
                            app.now = false;
                        } else if app.stack.len() > 1 {
                            app.stack.pop();
                        }
                    }
                    B_START => app.player.toggle(),
                    B_SELECT => app.now = !app.now && app.player.current().is_some(),
                    B_L1 => app.player.send(Cmd::Prev),
                    B_R1 => app.player.send(Cmd::Next),
                    B_Y => app.star_current(),
                    B_X => {
                        let mut st = app.player.sh.status.lock().unwrap();
                        let i = st.index + 1;
                        if i < st.queue.len() {
                            shuffle(&mut st.queue[i..]);
                        }
                        drop(st);
                        app.toast("Up Next shuffled");
                    }
                    B_MENU => {
                        if home_mode {
                            // Menu = go home, like the iPod's menu button held
                            app.now = false;
                            app.stack.truncate(1);
                        } else {
                            break 'run;
                        }
                    }
                    _ => {}
                },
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
                    if app.now {
                        if dx != 0 {
                            let p = app.player.position();
                            app.player.send(Cmd::Seek(p + dx as f32 * 10.0));
                        }
                        if dy != 0 {
                            app.sys.set_volume(app.sys.volume() - dy);
                        }
                        held = None;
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
        if !moves.is_empty() {
            if let Some(p) = app.stack.last_mut() {
                let n = p.rows.len() as i32;
                if n > 0 {
                    let pair = p.pair();
                    let mut s = p.sel as i32;
                    for d in moves {
                        if d.abs() == 1 {
                            // Play/Shuffle sit side by side: up/down skips the other one
                            let step = if pair && d == 1 && s <= 1 { 2 - s } else if pair && d == -1 && s == 2 { -2 } else { d };
                            s = (s + step).rem_euclid(n);
                        } else {
                            s = (s + d).clamp(0, n - 1);
                        }
                    }
                    p.sel = s as usize;
                }
            }
        }

        if app.quit {
            break 'run;
        }
        // ---- background results
        while let Ok(m) = rx.try_recv() {
            dirty = true;
            match m {
                Msg::Loaded(serial, r) => {
                    if let Some(p) = app.stack.iter_mut().find(|p| p.serial == serial) {
                        p.loading = false;
                        match r {
                            Ok(es) => {
                                if p.collection && es.iter().any(|e| matches!(e.kind, Kind::Song(_))) {
                                    p.rows.push(Row::Play);
                                    p.rows.push(Row::Shuffle);
                                }
                                p.rows.extend(es.into_iter().map(Row::E));
                            }
                            Err(e) => p.error = Some(e),
                        }
                    }
                }
                Msg::Cover(key, px) => {
                    if let Some(px) = px {
                        app.covers.insert(key, px);
                    }
                    if app.covers.len() > 400 {
                        // keep RAM bounded: drop thumbnails, keep big art
                        app.covers.retain(|k, _| k.ends_with("@600"));
                        app.asked.retain(|k| k.ends_with("@600"));
                    }
                }
                Msg::PlayNow(r) => match r {
                    Ok(es) => {
                        let songs: Vec<Song> = es.into_iter().filter_map(|e| if let Kind::Song(s) = e.kind { Some(s) } else { None }).collect();
                        if !songs.is_empty() {
                            app.player.send(Cmd::Play(songs, 0));
                            app.now = true;
                        }
                    }
                    Err(e) => app.toast(&e),
                },
            }
        }

        // ---- big art + backdrop follow the current track (old art stays until the new one arrives)
        if let Some(sg) = app.player.current() {
            if !sg.cover.is_empty() && app.art_key != sg.cover {
                if let Some(px) = app.cover(&sg.cover, 600) {
                    app.backdrop = Some(gfx::backdrop(&px));
                    app.art = Some(px);
                    app.art_key = sg.cover.clone();
                    dirty = true;
                }
            }
        }

        if !screen_on {
            continue;
        }
        let animating = app.stack.last().map(|p| p.scroll >= 0.0 && (p.scroll - p.target()).abs() > 0.01).unwrap_or(false) && !app.now;
        let period = if app.player.current().is_some() { 500 } else { 5000 };
        if !(dirty || animating || app.toast.is_some() || last_draw.elapsed() > Duration::from_millis(period)) {
            continue;
        }
        dirty = false;
        last_draw = Instant::now();
        if app.now {
            draw_now(&mut g, &mut app);
        } else {
            draw_list(&mut g, &mut app);
        }
        draw_toast(&mut g, &mut app);
        tex.update(None, g.px.data(), (W * 4) as usize).ok();
        canvas.copy(&tex, None, None).ok();
        canvas.present();
    }
    app.sys.backlight(true);
    app.player.sh.paused.store(true, Relaxed);
    log("SaranPod exit");
}
