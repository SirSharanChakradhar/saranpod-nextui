// SaranPod Music for NextUI: an iOS 27 style Navidrome player.
// The app is a remote for the background music service (service.rs), so music keeps
// playing after you leave the app, and the SaranPod theme shows it on the home screen.
mod api;
mod player;
mod service;

use api::{Entry, Kind, Server, Song};
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::ipc::{self, State};
use saranpod_ui::widgets::{self as wd, Icon, ListState, ROWS};
use saranpod_ui::log;
use sdl2::event::Event;
use sdl2::keyboard::Scancode;
use sdl2::pixels::PixelFormatEnum;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

// NextUI tg5040 joystick buttons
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
}

enum Load {
    Playlists,
    Artists,
    Albums,
    Songs,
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
    st: ListState,
    loading: bool,
    error: Option<String>,
    collection: bool,
    serial: u64,
}

impl Page {
    fn songs(&self) -> Vec<Song> {
        self.rows.iter().filter_map(|r| if let Row::E(Entry { kind: Kind::Song(s), .. }) = r { Some(s.clone()) } else { None }).collect()
    }
}

enum Msg {
    Loaded(u64, Result<Vec<Entry>, String>),
    Cover(String, Option<Pixmap>),
    PlayNow(Result<Vec<Entry>, String>),
}

struct App {
    srv: Server,
    sys: saranpod_ui::sys::Sys,
    theme: saranpod_ui::theme::Theme,
    stack: Vec<Page>,
    now: bool,
    covers: HashMap<String, Pixmap>,
    asked: HashSet<String>,
    cover_tx: Sender<(String, u32)>,
    tx: Sender<Msg>,
    art: Option<Pixmap>,
    art_key: String,
    backdrop: Option<Pixmap>,
    serial: u64,
    toast: Option<(String, Instant)>,
    state: State,
    quit: bool,
    np_style: usize,
    npui: saranpod_ui::nowplaying::NpUi,
}

fn music_home() -> Page {
    let m = |t, a, g| Row::Menu(t, a, g);
    Page {
        title: "Music".into(),
        cover: String::new(),
        rows: vec![
            m("Playlists", "playlists", "playlist"),
            m("Artists", "artists", "artist"),
            m("Albums", "albums", "album"),
            m("Songs", "songs", "note"),
            m("Recently Added", "recent", "recent"),
            m("Favourites", "starred", "heart"),
            m("Shuffle All", "shuffle", "shuffle"),
        ],
        st: ListState::new(),
        loading: false,
        error: None,
        collection: false,
        serial: 0,
    }
}

impl App {
    fn open(&mut self, title: String, cover: String, what: Load, collection: bool) {
        self.serial += 1;
        let serial = self.serial;
        self.stack.push(Page { title, cover, rows: vec![], st: ListState::new(), loading: true, error: None, collection, serial });
        let (srv, tx) = (self.srv.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let r = match what {
                Load::Playlists => srv.playlists(),
                Load::Artists => srv.artists(),
                Load::Albums => srv.album_list("alphabeticalByName", 500),
                Load::Songs => srv.all_songs(),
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

    fn play(&mut self, songs: Vec<Song>, index: usize) {
        service::ensure_running();
        let songs: Vec<_> = songs.iter().map(|s| s.to_json()).collect();
        if ipc::request(&json!({"cmd": "play", "songs": songs, "index": index})).is_none() {
            self.toast("Music service didn't start");
        }
        self.np_style = saranpod_ui::nowplaying::load().0;
        self.now = true;
    }

    fn activate(&mut self) {
        let Some(p) = self.stack.last() else { return };
        let Some(row) = p.rows.get(p.st.sel).cloned() else { return };
        match row {
            Row::Menu(t, a, _) => match a {
                "playlists" => self.open(t.into(), String::new(), Load::Playlists, false),
                "artists" => self.open(t.into(), String::new(), Load::Artists, false),
                "albums" => self.open(t.into(), String::new(), Load::Albums, false),
                "songs" => self.open(t.into(), String::new(), Load::Songs, false),
                "recent" => self.open(t.into(), String::new(), Load::Recent, false),
                "starred" => self.open(t.into(), String::new(), Load::Starred, true),
                "shuffle" => {
                    self.toast("Shuffling your library…");
                    let (srv, tx) = (self.srv.clone(), self.tx.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(Msg::PlayNow(srv.random(100)));
                    });
                }
                _ => {}
            },
            Row::Play | Row::Shuffle => {
                let mut songs = p.songs();
                if matches!(row, Row::Shuffle) {
                    saranpod_ui::shuffle(&mut songs);
                }
                if !songs.is_empty() {
                    self.play(songs, 0);
                }
            }
            Row::E(e) => match e.kind {
                Kind::Playlist => self.open(e.title, e.cover, Load::Playlist(e.id), true),
                Kind::Artist => self.open(e.title, e.cover, Load::Artist(e.id), false),
                Kind::Album => self.open(e.title, e.cover, Load::Album(e.id), true),
                Kind::Song(_) => {
                    let songs = p.songs();
                    let idx = p.rows[..p.st.sel].iter().filter(|r| matches!(r, Row::E(Entry { kind: Kind::Song(_), .. }))).count();
                    self.play(songs, idx);
                }
            },
        }
    }

    fn toast(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now()));
    }
}

// ---------------------------------------------------------------- drawing

fn rows_for(app: &mut App) -> Vec<wd::Row> {
    let current = app.state.song.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    let rows = app.stack.last().unwrap().rows.clone();
    let mut out = vec![];
    for r in rows {
        out.push(match r {
            Row::Menu(t, a, g) => wd::Row::new(Icon::Glyph(g), t).chevron(!matches!(a, "shuffle")),
            Row::Play | Row::Shuffle => wd::Row::new(Icon::None, ""),
            Row::E(e) => {
                let artist = matches!(e.kind, Kind::Artist);
                let rad = if artist { 29.0 } else { 10.0 };
                let icon = match &e.kind {
                    Kind::Song(s) if s.id == current => Icon::Playing,
                    _ => match app.cover(&e.cover, 96) {
                        Some(img) => Icon::Image(img, rad),
                        None => Icon::Placeholder(if artist { "artist" } else { "note" }, rad),
                    },
                };
                let starred = matches!(&e.kind, Kind::Song(s) if s.starred);
                wd::Row::new(icon, e.title.clone()).sub(e.sub.clone()).chevron(!matches!(e.kind, Kind::Song(_))).heart(starred)
            }
        });
    }
    out
}

fn draw_list(g: &mut Gfx, app: &mut App) {
    let accent = app.theme.accent;
    wd::backdrop(g, app.backdrop.as_ref(), accent, 0);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);
    let depth = app.stack.len();
    let back = if depth > 1 { format!("‹ {}", app.stack[depth - 2].title) } else { "Navidrome library".into() };
    let (title, cover_id, collection, count, n) = {
        let p = app.stack.last().unwrap();
        (p.title.clone(), p.cover.clone(), p.collection, p.songs().len(), p.rows.len())
    };
    let card = if collection {
        let cover = app.cover(&cover_id, 600);
        let ph = if title == "Favourites" { "heart" } else { "note" };
        wd::collection_panel(g, &title, &back, accent, cover.as_ref(), ph, count)
    } else {
        let cover = if depth > 1 { app.cover(&cover_id, 600) } else { None };
        wd::header(g, &title, &back, depth > 1, accent, cover.as_ref(), if depth > 1 && n > 0 { Some(n) } else { None });
        wd::card_rect()
    };
    let rows = rows_for(app);
    let p = app.stack.last_mut().unwrap();
    p.st.pair = p.collection && matches!(p.rows.first(), Some(Row::Play));
    let empty = p.error.clone().unwrap_or_else(|| if p.loading { "Loading…".into() } else { "Nothing here".into() });
    wd::list(g, accent, &rows, &mut p.st, card, &empty);
    draw_mini(g, app);
}

/// iOS 27 Music floating capsule player.
fn draw_mini(g: &mut Gfx, app: &mut App) {
    let Some(sg) = app.state.song.clone() else {
        wd::hints(g, &[("MENU", "Home")], &[("B", "Back"), ("A", "Open")]);
        return;
    };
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
    if app.state.playing {
        g.pause(x + bw - 92.0, cy, 30.0, 0xffffffff);
    } else {
        g.play(x + bw - 88.0, cy, 30.0, 0xffffffff);
    }
    g.skip(x + bw - 40.0, cy, 26.0, 0xffffffff, true);
}

/// Now Playing, in the style chosen in SaranPod (Select cycles it).
fn draw_now(g: &mut Gfx, app: &mut App) {
    let st = app.state.clone();
    let badge = match &st.song {
        _ if st.error.is_some() => g.fit(F::Semi, 16.0, st.error.as_deref().unwrap_or_default(), 300.0),
        _ if st.buffering => "Buffering…".into(),
        Some(sg) if !app.srv.quality.starts_with("mp3") && matches!(sg.suffix.as_str(), "flac" | "alac" | "wav") => "Lossless".into(),
        Some(sg) => sg.suffix.to_uppercase(),
        None => String::new(),
    };
    let np = saranpod_ui::nowplaying::Np { st: &st, art: app.art.as_ref(), bg: app.backdrop.as_ref(), accent: app.theme.accent, badge };
    app.npui.draw(g, &app.sys, app.np_style, &np);
}

// ---------------------------------------------------------------- main

fn main() {
    let srv_opt = Server::load();
    if std::env::args().any(|a| a == "--service") {
        match srv_opt {
            Some(srv) => service::run(srv),
            None => eprintln!("no navidrome.cfg"),
        }
        return;
    }
    saranpod_ui::init_log("SaranPod-Music");
    let Some(srv) = srv_opt else {
        log("no navidrome.cfg found");
        return;
    };
    service::ensure_running();
    let sys = saranpod_ui::sys::Sys::new();
    let theme = saranpod_ui::theme::Theme::load(false);

    let sdl = sdl2::init().expect("sdl");
    let video = sdl.video().expect("video");
    let joy = sdl.joystick().expect("joystick");
    let _sticks: Vec<_> = (0..joy.num_joysticks().unwrap_or(0)).filter_map(|i| joy.open(i).ok()).collect();
    let win = video.window("SaranPod Music", W, H).fullscreen_desktop().build().expect("window");
    let mut canvas = win.into_canvas().accelerated().present_vsync().build().expect("canvas");
    let tc = canvas.texture_creator();
    let mut tex = tc.create_texture_streaming(PixelFormatEnum::ABGR8888, W, H).expect("texture");
    let font_dir = std::env::var("SARANPOD_FONTS").unwrap_or_else(|_| "res/fonts".into());
    let mut g = Gfx::new(gfx::Fonts::load(&font_dir));

    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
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

    let start_now = std::env::args().any(|a| a == "--now");
    let mut app = App {
        srv,
        sys,
        theme,
        stack: vec![music_home()],
        now: start_now,
        covers: HashMap::new(),
        asked: HashSet::new(),
        cover_tx,
        tx,
        art: None,
        art_key: String::new(),
        backdrop: None,
        serial: 0,
        toast: None,
        state: State::default(),
        quit: false,
        np_style: saranpod_ui::nowplaying::load().0,
        npui: saranpod_ui::nowplaying::NpUi::new(),
    };

    let mut events = sdl.event_pump().unwrap();
    let mut screen_on = true;
    let mut held: Option<(i32, Instant, Instant)> = None;
    let mut last_draw = Instant::now() - Duration::from_secs(10);
    let mut last_poll = Instant::now() - Duration::from_secs(10);
    let mut dirty = true;
    // Claude Code questions pop up here too
    let mut claude = saranpod_ui::claude::Watcher::start();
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
                Event::JoyButtonDown { button_idx, .. } if screen_on && claude.as_mut().map(|w| w.button(button_idx)).unwrap_or(false) => {}
                Event::JoyHatMotion { .. } if screen_on && claude.as_ref().and_then(|w| w.alert()).is_some() => {}
                Event::JoyButtonDown { button_idx, .. } if screen_on && app.now => {
                    use saranpod_ui::nowplaying::Out;
                    let st = app.state.clone();
                    match app.npui.button(button_idx, &app.sys, &st) {
                        Out::Back => {
                            app.npui.reset();
                            app.now = false;
                        }
                        Out::Route => {
                            let (_, n) = app.sys.audio_out();
                            app.toast(&format!("Playing on {n} · volume {}", app.sys.volume()));
                        }
                        Out::NextStyle => {
                            let (np, w) = saranpod_ui::nowplaying::load();
                            app.np_style = (np + 1) % saranpod_ui::nowplaying::STYLES.len();
                            saranpod_ui::nowplaying::save(app.np_style, w);
                            let name = saranpod_ui::nowplaying::STYLES[app.np_style];
                            app.toast(&format!("Style: {name}"));
                        }
                        Out::Used => {}
                    }
                }
                Event::JoyButtonDown { button_idx, .. } if screen_on => match button_idx {
                    B_A => {
                        {
                            app.activate();
                        }
                    }
                    B_B => {
                        if app.now {
                            app.now = false;
                        } else if app.stack.len() > 1 {
                            app.stack.pop();
                        } else {
                            break 'run; // back to the home screen; music keeps playing
                        }
                    }
                    B_START => {
                        ipc::send("toggle");
                    }
                    B_SELECT => {
                        if app.now {
                            // next Now Playing style (shared with the SaranPod theme)
                            let (np, w) = saranpod_ui::nowplaying::load();
                            app.np_style = (np + 1) % saranpod_ui::nowplaying::STYLES.len();
                            saranpod_ui::nowplaying::save(app.np_style, w);
                            let name = saranpod_ui::nowplaying::STYLES[app.np_style];
                            app.toast(&format!("Style: {name}"));
                        } else if app.state.song.is_some() {
                            app.np_style = saranpod_ui::nowplaying::load().0;
                            app.now = true;
                        }
                    }
                    B_L1 => {
                        ipc::send("prev");
                    }
                    B_R1 => {
                        ipc::send("next");
                    }
                    B_Y => {
                        if app.state.song.is_some() {
                            let on = !app.state.song.as_ref().map(|s| s.starred).unwrap_or(false);
                            ipc::send("star");
                            app.toast(if on { "Added to Favourites" } else { "Removed from Favourites" });
                        }
                    }
                    B_X => {
                        ipc::send("shuffle_rest");
                        app.toast("Up Next shuffled");
                    }
                    B_MENU => break 'run,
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
                        if dx != 0 || dy != 0 {
                            let st = app.state.clone();
                            app.npui.hat(dx, dy, &app.sys, &st);
                        }
                        held = None;
                    } else {
                        held = if dy != 0 { Some((dy, Instant::now(), Instant::now())) } else { None };
                        if dy != 0 {
                            moves.push(dy);
                        }
                        if dx != 0 {
                            let p = app.stack.last_mut().unwrap();
                            if !p.st.side(dx) {
                                moves.push(dx * ROWS as i32);
                            }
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
        if let Some(p) = app.stack.last_mut() {
            let n = p.rows.len();
            for d in moves {
                p.st.step(n, d);
            }
        }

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
                        app.covers.retain(|k, _| k.ends_with("@600"));
                        app.asked.retain(|k| k.ends_with("@600"));
                    }
                }
                Msg::PlayNow(r) => match r {
                    Ok(es) => {
                        let songs: Vec<Song> = es.into_iter().filter_map(|e| if let Kind::Song(s) = e.kind { Some(s) } else { None }).collect();
                        if !songs.is_empty() {
                            app.play(songs, 0);
                        }
                    }
                    Err(e) => app.toast(&e),
                },
            }
        }
        if app.quit {
            break;
        }

        // poll the music service
        if last_poll.elapsed() > Duration::from_millis(250) {
            last_poll = Instant::now();
            let ns = ipc::state().unwrap_or_default();
            if ns.serial != app.state.serial || ns.playing != app.state.playing || ns.song != app.state.song {
                dirty = true;
            }
            app.state = ns;
        }
        if let Some(sg) = app.state.song.clone() {
            if !sg.cover.is_empty() && app.art_key != sg.cover {
                if let Some(px) = app.cover(&sg.cover, 600) {
                    app.backdrop = Some(gfx::backdrop(&px));
                    app.art = Some(px);
                    app.art_key = sg.cover.clone();
                    dirty = true;
                }
            }
        }

        if let Some(w) = claude.as_mut() {
            if w.poll() {
                dirty = true;
            }
            if std::mem::take(&mut w.wake) && !screen_on {
                screen_on = true;
                app.sys.backlight(true);
            }
        }
        if !screen_on {
            continue;
        }
        let animating = !app.now && app.stack.last().map(|p| p.st.animating(p.rows.len())).unwrap_or(false);
        let toast_live = (app.now && app.npui.busy()) || app.toast.as_ref().map(|t| t.1.elapsed() < Duration::from_millis(1800)).unwrap_or(false);
        if !toast_live {
            app.toast = None;
        }
        let period = if app.state.song.is_some() { 500 } else { 5000 };
        if Gfx::shot_pending() {
            dirty = true;
        }
        // a scrolling title: about 30 frames a second
        let marquee = Gfx::marquee_live() && last_draw.elapsed() > Duration::from_millis(33);
        if !(dirty || animating || toast_live || marquee || last_draw.elapsed() > Duration::from_millis(period)) {
            continue;
        }
        Gfx::marquee_reset();
        dirty = false;
        last_draw = Instant::now();
        if app.now {
            draw_now(&mut g, &mut app);
        } else {
            draw_list(&mut g, &mut app);
        }
        if let Some((s, _)) = app.toast.clone() {
            wd::toast(&mut g, &s);
        }
        if let Some(w) = claude.as_ref() {
            w.draw_alert(&mut g);
        }
        g.maybe_shot();
        tex.update(None, g.px.data(), (W * 4) as usize).ok();
        canvas.copy(&tex, None, None).ok();
        canvas.present();
    }
    app.sys.backlight(true);
    log("SaranPod Music exit");
}
