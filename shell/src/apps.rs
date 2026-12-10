//! Pop-up apps: small apps that live as widgets (Widgets page / Home) and open as a glass
//! sheet over the current screen. Network work runs on worker threads; results come back
//! over a channel so the UI never blocks.
//!
//! Addresses and tokens live in a config file on the SD card (never in the source):
//!   /mnt/SDCARD/.userdata/tg5040/SaranPod/apps.cfg
use crate::adb;
use crate::{B_A, B_B, B_L1, B_MENU, B_R1, B_SELECT, B_START, B_X, B_Y};
use saranpod_ui::gfx::{self, Align, F, Gfx, H, W};
use saranpod_ui::widgets as wd;
use std::collections::HashMap;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

pub const CFG: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod/apps.cfg";

/// Widget keys that open a pop-up app.
pub const APPS: [&str; 5] = ["claude", "speed", "lan", "memos", "tv"];
const APPROVALS_FLAG: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod/claude-approvals";

pub fn is_app(key: &str) -> bool {
    APPS.contains(&key)
}

fn load_cfg() -> HashMap<String, String> {
    std::fs::read_to_string(CFG)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

// ---------------------------------------------------------------- state

#[derive(Clone, Default)]
pub struct Speed {
    pub running: bool,
    pub phase: String,
    pub live: f32,     // Mbps right now
    pub progress: f32, // 0..1 of the current phase
    pub ping: Option<f32>,
    pub down: Option<f32>,
    pub up: Option<f32>,
    pub lan: Option<f32>,
    pub error: Option<String>,
    pub when: Option<Instant>,
}

#[derive(Clone)]
pub struct Device {
    pub ip: Ipv4Addr,
    pub mac: String,
    pub name: String,
    pub me: bool,
    pub router: bool,
}

#[derive(Clone, Default)]
pub struct Lan {
    pub scanning: bool,
    pub progress: f32,
    pub devices: Vec<Device>,
    pub when: Option<Instant>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct Memo {
    pub content: String,
    pub created: i64, // unix seconds
    pub pinned: bool,
}

#[derive(Clone, Default)]
pub struct Memos {
    pub loading: bool,
    pub list: Vec<Memo>,
    pub error: Option<String>,
    pub when: Option<Instant>,
    pub posted: Option<String>, // last post result to show
}

#[derive(Clone, Default)]
pub struct Tv {
    pub name: String,
    pub status: String,
    pub connected: bool,
    pub asking: bool, // the TV is showing "Allow USB debugging?"
}

#[derive(Clone)]
pub struct Pending {
    pub id: u64,
    pub tool: String,
    pub detail: String,
    pub project: String,
    pub asked: i64,
}

#[derive(Clone, Default)]
pub struct Claude {
    pub reachable: bool,
    pub host: String,
    pub five: Option<(f32, i64)>, // used %, resets at (unix)
    pub week: Option<(f32, i64)>,
    pub model: String,
    pub usage_at: i64,
    pub pending: Vec<Pending>,
    pub error: Option<String>,
}

pub enum Msg {
    Claude(Claude),
    Speed(Speed),
    Lan(Lan),
    Memos(Memos),
    Tv(Tv),
}

pub struct Apps {
    pub cfg: HashMap<String, String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub open: Option<&'static str>,
    pub sel: usize,
    pub speed: Speed,
    pub lan: Lan,
    pub memos: Memos,
    /// "Song — Artist" while music plays (set by the theme), for posting to Memos
    pub now_playing: Option<String>,
    confirm: Option<Instant>,
    pub tv: Tv,
    tv_keys: Option<Sender<u32>>,
    flash: Option<(&'static str, Instant)>, // remote button just pressed
    pub claude: Claude,
    approvals: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// a new question from Claude arrived: the theme wakes the screen
    pub wake: bool,
}

impl Apps {
    pub fn new() -> Apps {
        let (tx, rx) = channel();
        let mut a = Apps { cfg: load_cfg(), tx, rx, open: None, sel: 0, speed: Speed::default(), lan: Lan::default(), memos: Memos::default(), now_playing: None, confirm: None, tv: Tv::default(), tv_keys: None, flash: None, claude: Claude::default(), approvals: Default::default(), wake: false };
        a.approvals.store(std::path::Path::new(APPROVALS_FLAG).exists(), std::sync::atomic::Ordering::Relaxed);
        a.fetch_memos(); // so the widget has something to show
        if let (Some(url), Some(key)) = (a.cfg.get("bridge").cloned(), a.cfg.get("bridge_key").cloned()) {
            let (tx, on) = (a.tx.clone(), a.approvals.clone());
            std::thread::spawn(move || claude_poll(url, key, on, tx));
        } else {
            a.claude.error = Some("Add bridge and bridge_key to apps.cfg".into());
        }
        a
    }

    pub fn approvals_on(&self) -> bool {
        self.approvals.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn answer(&mut self, allow: bool) {
        let Some(p) = self.claude.pending.get(self.sel).cloned() else { return };
        self.claude.pending.retain(|q| q.id != p.id);
        self.sel = self.sel.min(self.claude.pending.len().saturating_sub(1));
        let (Some(url), Some(key)) = (self.cfg.get("bridge").cloned(), self.cfg.get("bridge_key").cloned()) else { return };
        std::thread::spawn(move || {
            let _ = ureq::post(&format!("{url}/answer"))
                .set("X-Key", &key)
                .timeout(Duration::from_secs(4))
                .send_json(serde_json::json!({ "id": p.id, "allow": allow }));
        });
    }

    fn fetch_memos(&mut self) {
        let (Some(url), Some(tok)) = (self.cfg.get("memos_url").cloned(), self.cfg.get("memos_token").cloned()) else {
            self.memos.error = Some("Add memos_url and memos_token to apps.cfg".into());
            return;
        };
        if self.memos.loading {
            return;
        }
        self.memos.loading = true;
        let (tx, keep) = (self.tx.clone(), self.memos.clone());
        std::thread::spawn(move || {
            let mut m = keep;
            m.loading = false;
            match memos_list(&url, &tok) {
                Ok(l) => {
                    m.list = l;
                    m.error = None;
                    m.when = Some(Instant::now());
                }
                Err(e) => m.error = Some(e),
            }
            let _ = tx.send(Msg::Memos(m));
        });
    }

    fn post_memo(&mut self, text: String) {
        let (Some(url), Some(tok)) = (self.cfg.get("memos_url").cloned(), self.cfg.get("memos_token").cloned()) else { return };
        let (tx, keep) = (self.tx.clone(), self.memos.clone());
        self.memos.posted = Some("Posting…".into());
        std::thread::spawn(move || {
            let mut m = keep;
            let body = serde_json::json!({ "content": text, "visibility": "PRIVATE" });
            let r = ureq::post(&format!("{url}/api/v1/memos")).set("Authorization", &format!("Bearer {tok}")).timeout(Duration::from_secs(10)).send_json(body);
            m.posted = Some(match r {
                Ok(_) => "Posted to Memos".into(),
                Err(e) => format!("Couldn't post: {}", short_err(&e.to_string())),
            });
            if let Ok(l) = memos_list(&url, &tok) {
                m.list = l;
                m.when = Some(Instant::now());
            }
            let _ = tx.send(Msg::Memos(m));
        });
    }

    /// Take finished / progress results from the workers. True if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(m) = self.rx.try_recv() {
            changed = true;
            match m {
                Msg::Speed(s) => self.speed = s,
                Msg::Lan(l) => self.lan = l,
                Msg::Memos(m) => self.memos = m,
                Msg::Tv(t) => self.tv = t,
                Msg::Claude(c) => {
                    // a question we haven't seen: pop up (and wake the screen)
                    let new = c.pending.iter().any(|p| !self.claude.pending.iter().any(|q| q.id == p.id));
                    if new && self.approvals_on() {
                        if self.open != Some("claude") {
                            self.open = Some("claude");
                            self.sel = 0;
                        }
                        self.wake = true;
                    }
                    self.claude = c;
                    self.sel = self.sel.min(self.claude.pending.len().saturating_sub(1));
                }
            }
        }
        changed
    }


    pub fn open(&mut self, key: &str) {
        let Some(&k) = APPS.iter().find(|a| **a == key) else { return };
        self.cfg = load_cfg();
        self.open = Some(k);
        self.sel = 0;
        if k == "lan" && self.lan.devices.is_empty() && !self.lan.scanning {
            self.start_lan();
        }
        if k == "memos" {
            self.memos.posted = None;
            self.fetch_memos();
        }
        if k == "tv" {
            self.start_tv();
        }
    }

    fn start_tv(&mut self) {
        if self.tv_keys.is_some() {
            return;
        }
        let Some(addr) = self.cfg.get("tv").cloned() else {
            self.tv.status = "Add tv=<address>:5555 to apps.cfg".into();
            return;
        };
        let addr = if addr.contains(':') { addr } else { format!("{addr}:5555") };
        let (ktx, krx) = channel();
        self.tv_keys = Some(ktx);
        let tx = self.tx.clone();
        std::thread::spawn(move || tv_worker(addr, tx, krx));
    }

    fn tv_key(&mut self, code: u32, label: &'static str) {
        self.flash = Some((label, Instant::now()));
        if let Some(k) = &self.tv_keys {
            if k.send(code).is_err() {
                self.tv_keys = None;
                self.start_tv();
            }
        }
    }

    fn start_speed(&mut self) {
        if self.speed.running {
            return;
        }
        self.speed = Speed { running: true, phase: "Starting".into(), ..Default::default() };
        let tx = self.tx.clone();
        let lan = self.cfg.get("speed_lan").cloned();
        std::thread::spawn(move || speed_test(tx, lan));
    }

    fn start_lan(&mut self) {
        if self.lan.scanning {
            return;
        }
        let old = std::mem::take(&mut self.lan.devices);
        self.lan = Lan { scanning: true, devices: old, ..Default::default() };
        let tx = self.tx.clone();
        std::thread::spawn(move || lan_scan(tx));
    }

    /// A button while a pop-up is open. Returns false if the pop-up was closed.
    pub fn button(&mut self, b: u8) {
        let Some(k) = self.open else { return };
        if k == "tv" {
            // the Brick becomes the TV remote; MENU closes it
            match b {
                B_MENU => self.open = None,
                B_A => self.tv_key(23, "ok"),
                B_B => self.tv_key(4, "back"),
                B_Y => self.tv_key(3, "home"),
                B_X => self.tv_key(85, "play"),
                B_L1 => self.tv_key(25, "vol-"),
                B_R1 => self.tv_key(24, "vol+"),
                B_START => self.tv_key(82, "menu"),
                B_SELECT => self.tv_key(164, "mute"),
                _ => {}
            }
            return;
        }
        match b {
            B_B | B_MENU => self.open = None,
            B_A if k == "claude" => self.answer(true),
            B_X if k == "claude" => self.answer(false),
            B_Y if k == "claude" => {
                let on = !self.approvals_on();
                self.approvals.store(on, std::sync::atomic::Ordering::Relaxed);
                if on {
                    let _ = std::fs::write(APPROVALS_FLAG, "1");
                } else {
                    let _ = std::fs::remove_file(APPROVALS_FLAG);
                }
            }
            B_X if k == "memos" => {
                // post what's playing (press twice to confirm)
                let Some(np) = self.now_playing.clone() else {
                    self.memos.posted = Some("Nothing is playing".into());
                    return;
                };
                if self.confirm.map(|t| t.elapsed() < Duration::from_secs(3)).unwrap_or(false) {
                    self.confirm = None;
                    self.post_memo(format!("#nowplaying {np}"));
                } else {
                    self.confirm = Some(Instant::now());
                    self.memos.posted = Some("Press X again to post what's playing".into());
                }
            }
            B_A | B_X | B_Y => match k {
                "speed" => self.start_speed(),
                "lan" => self.start_lan(),
                "memos" => self.fetch_memos(),
                _ => {}
            },
            _ => {}
        }
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        if self.open == Some("tv") {
            match (dx, dy) {
                (0, -1) => self.tv_key(19, "up"),
                (0, 1) => self.tv_key(20, "down"),
                (-1, 0) => self.tv_key(21, "left"),
                (1, 0) => self.tv_key(22, "right"),
                _ => {}
            }
            return;
        }
        if self.open == Some("claude") {
            let n = self.claude.pending.len();
            if n > 0 {
                self.sel = (self.sel as i32 + dy).clamp(0, n as i32 - 1) as usize;
            }
            return;
        }
        if self.open == Some("memos") {
            let n = self.memos.list.len();
            if n > 0 {
                self.sel = (self.sel as i32 + dy).clamp(0, n as i32 - 1) as usize;
            }
            return;
        }
        if self.open == Some("lan") {
            let n = self.lan.devices.len();
            let s = self.sel as i32 + dy * 2 + dx;
            if n > 0 {
                self.sel = s.clamp(0, n as i32 - 1) as usize;
            }
        }
    }

    // ------------------------------------------------------------ drawing

    /// The pop-up sheet over whatever is on screen.
    pub fn draw(&mut self, g: &mut Gfx, accent: u32) {
        let Some(k) = self.open else { return };
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x59000000);
        let (x, y, w, h) = (56.0f32, 64.0f32, W as f32 - 112.0, H as f32 - 128.0);
        g.shadow(x, y, w, h, 44.0, 2.0);
        g.glass(x, y, w, h, 44.0);
        match k {
            "speed" => self.draw_speed(g, x, y, w, h, accent),
            "lan" => self.draw_lan(g, x, y, w, h),
            "memos" => self.draw_memos(g, x, y, w, h),
            "claude" => {
                self.draw_claude(g, x, y, w, h);
                let sw = if self.approvals_on() { "Stop answering here" } else { "Answer here" };
                if self.claude.pending.is_empty() {
                    wd::hints(g, &[("Y", sw)], &[("B", "Close")]);
                } else {
                    wd::hints(g, &[("Y", sw)], &[("X", "Deny"), ("A", "Allow")]);
                }
                return;
            }
            "tv" => {
                self.draw_tv(g, x, y, w, h);
                wd::hints(g, &[("MENU", "Close"), ("Y", "Home"), ("X", "Play")], &[("B", "Back"), ("A", "OK")]);
                return;
            }
            _ => {}
        }
        let act = match k {
            "speed" if self.speed.running => None,
            "speed" => Some(if self.speed.when.is_some() { "Test Again" } else { "Start" }),
            "lan" if self.lan.scanning => None,
            "lan" => Some("Scan Again"),
            "memos" => Some("Refresh"),
            _ => None,
        };
        let left: &[(&str, &str)] = if k == "memos" && self.now_playing.is_some() { &[("X", "Post Now Playing")] } else { &[] };
        match act {
            Some(a) => wd::hints(g, left, &[("B", "Close"), ("A", a)]),
            None => wd::hints(g, left, &[("B", "Close")]),
        }
    }

    fn title(g: &mut Gfx, x: f32, y: f32, glyph: &str, name: &str, sub: &str, c: u32) {
        g.circle(x + 40.0, y + 52.0, 24.0, c);
        g.glyph(glyph, x + 40.0, y + 52.0, 26.0, 0xffffffff);
        g.text(F::Bold, 30.0, name, x + 78.0, y + 52.0, 0xffffffff, Align::Left);
        g.text(F::Med, 19.0, sub, x + 78.0, y + 78.0, 0x99ffffff, Align::Left);
    }

    fn draw_speed(&self, g: &mut Gfx, x: f32, y: f32, w: f32, _h: f32, _accent: u32) {
        let s = &self.speed;
        let sub = if s.running {
            s.phase.clone()
        } else if let Some(t) = s.when {
            format!("Tested {}", ago(t))
        } else {
            "Internet speed from this Brick".into()
        };
        Self::title(g, x + 16.0, y + 8.0, "bolt", "Speed Test", &sub, 0xff30d158);
        // gauge
        let (cx, cy, r) = (x + 260.0, y + 330.0, 160.0);
        let start = std::f32::consts::PI * 0.75;
        let sweep = std::f32::consts::PI * 1.5;
        g.arc(cx, cy, r, start, start + sweep, 16.0, 0x26ffffff);
        let shown = if s.running { s.live } else { s.down.or(s.up).unwrap_or(0.0) };
        // log-ish scale so 5 Mbps and 500 Mbps both read well
        let frac = ((shown.max(0.0) + 1.0).ln() / (1001.0f32).ln()).clamp(0.0, 1.0);
        if frac > 0.0 {
            let col = if s.phase == "Upload" { 0xffbf5af2 } else { 0xff30d158 };
            g.arc(cx, cy, r, start, start + sweep * frac, 16.0, col);
        }
        let num = if shown >= 100.0 { format!("{shown:.0}") } else { format!("{shown:.1}") };
        g.glass_text(F::Bold, 84.0, &num, cx, cy + 22.0, 0xffffffff, Align::Center);
        g.text(F::Semi, 22.0, "Mbps", cx, cy + 62.0, 0x99ffffff, Align::Center);
        if s.running {
            g.pill(cx - 90.0, cy + 110.0, 180.0, 8.0, 4.0, 0x26ffffff);
            g.pill(cx - 90.0, cy + 110.0, (180.0 * s.progress.clamp(0.0, 1.0)).max(8.0), 8.0, 4.0, 0xe6ffffff);
        }
        // results
        let rx = x + 500.0;
        let rw = w - 500.0 - 40.0;
        let rows: [(&str, &str, Option<f32>, &str, u32); 4] = [
            ("Ping", "clock", s.ping, "ms", 0xffffd60a),
            ("Download", "down", s.down, "Mbps", 0xff30d158),
            ("Upload", "up", s.up, "Mbps", 0xffbf5af2),
            ("Home network", "wifi", s.lan, "Mbps", 0xff0a84ff),
        ];
        for (i, (label, _gl, v, unit, c)) in rows.iter().enumerate() {
            if i == 3 && v.is_none() && !(s.running && s.phase == "Home network") {
                continue;
            }
            let ry = y + 150.0 + i as f32 * 100.0;
            g.pill(rx, ry, rw, 84.0, 24.0, 0x14ffffff);
            g.circle(rx + 34.0, ry + 42.0, 8.0, *c);
            g.text(F::Semi, 22.0, label, rx + 56.0, ry + 50.0, 0xccffffff, Align::Left);
            let val = match v {
                Some(n) if *unit == "ms" => format!("{n:.0} {unit}"),
                Some(n) if *n >= 100.0 => format!("{n:.0} {unit}"),
                Some(n) => format!("{n:.1} {unit}"),
                None if s.running && s.phase.starts_with(*label) => "…".into(),
                None => "—".into(),
            };
            g.text(F::Bold, 28.0, &val, rx + rw - 24.0, ry + 52.0, 0xffffffff, Align::Right);
        }
        if let Some(e) = &s.error {
            let e = g.fit(F::Med, 18.0, e, w - 80.0);
            g.text(F::Med, 18.0, &e, x + w / 2.0, y + 600.0, 0xffff453a, Align::Center);
        }
    }

    fn draw_lan(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
        let l = &self.lan;
        let sub = if l.scanning {
            format!("Scanning… {}%", (l.progress * 100.0) as u32)
        } else if let Some(t) = l.when {
            format!("{} devices · scanned {}", l.devices.len(), ago(t))
        } else {
            "Devices on your Wi-Fi".into()
        };
        Self::title(g, x + 16.0, y + 8.0, "wifi", "LAN Devices", &sub, 0xff0a84ff);
        if let Some(e) = &l.error {
            g.text(F::Med, 20.0, e, x + w / 2.0, y + h / 2.0, 0xffff453a, Align::Center);
            return;
        }
        let (cols, rh, gap) = (2usize, 76.0f32, 14.0f32);
        let cw = (w - 64.0 - gap) / 2.0;
        let top = y + 120.0;
        let visible = ((h - 140.0) / (rh + gap)) as usize; // rows that fit
        let row_sel = self.sel / cols;
        let first = row_sel.saturating_sub(visible.saturating_sub(1));
        for (i, d) in l.devices.iter().enumerate() {
            let r = i / cols;
            if r < first || r >= first + visible {
                continue;
            }
            let (cx, cy) = (x + 32.0 + (i % cols) as f32 * (cw + gap), top + (r - first) as f32 * (rh + gap));
            if i == self.sel {
                g.focus(cx, cy, cw, rh, 22.0);
            }
            g.pill(cx, cy, cw, rh, 22.0, if i == self.sel { 0x33ffffff } else { 0x14ffffff });
            let (icon, ic) = if d.me {
                ("gamepad", 0xffff375f)
            } else if d.router {
                ("wifi", 0xff0a84ff)
            } else {
                (device_glyph(&d.name), 0xff8e8e93)
            };
            g.circle(cx + 38.0, cy + rh / 2.0, 22.0, ic);
            g.glyph(icon, cx + 38.0, cy + rh / 2.0, 22.0, 0xffffffff);
            let name = if d.me {
                "This Brick".to_string()
            } else if d.name.is_empty() {
                if d.router { "Router".into() } else { "Unknown device".into() }
            } else {
                d.name.clone()
            };
            let name = g.fit(F::Semi, 22.0, &name, cw - 90.0);
            g.text(F::Semi, 22.0, &name, cx + 74.0, cy + 34.0, 0xffffffff, Align::Left);
            g.text(F::Med, 17.0, &format!("{}   {}", d.ip, d.mac), cx + 74.0, cy + 60.0, 0x80ffffff, Align::Left);
        }
        if l.scanning && l.devices.is_empty() {
            g.pill(x + w / 2.0 - 150.0, y + h / 2.0, 300.0, 8.0, 4.0, 0x26ffffff);
            g.pill(x + w / 2.0 - 150.0, y + h / 2.0, (300.0 * l.progress).max(8.0), 8.0, 4.0, 0xe6ffffff);
        }
    }

    fn draw_claude(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
        const ORANGE: u32 = 0xffd97757;
        let c = self.claude.clone();
        let sub = if let Some(e) = &c.error {
            e.clone()
        } else if !c.reachable {
            "Can't reach the laptop".into()
        } else if c.usage_at > 0 {
            format!("{} · usage from {}", c.host, rel_time(unix_now() - c.usage_at).to_lowercase())
        } else {
            format!("{} · usage shows after Claude replies", c.host)
        };
        Self::title(g, x + 16.0, y + 8.0, "sparkle", "Claude", &sub, ORANGE);
        // switch: answer Claude's questions from here
        let on = self.approvals_on();
        let (sx, sy) = (x + w - 300.0, y + 40.0);
        g.text(F::Semi, 18.0, "Answer here", sx, sy + 26.0, 0xccffffff, Align::Left);
        g.pill(sx + 140.0, sy + 6.0, 56.0, 32.0, 16.0, if on { 0xff34c759 } else { 0x40ffffff });
        g.circle(if on { sx + 180.0 } else { sx + 156.0 }, sy + 22.0, 13.0, 0xffffffff);
        g.text(F::Med, 15.0, "Y", sx + 214.0, sy + 27.0, 0x80ffffff, Align::Left);
        // usage bars
        let (ux, uw) = (x + 32.0, w - 64.0);
        let mut uy = y + 120.0;
        for (label, v) in [("5-hour limit", c.five), ("Weekly limit", c.week)] {
            g.text(F::Semi, 20.0, label, ux, uy + 20.0, 0xffffffff, Align::Left);
            let right = match v {
                Some((p, at)) => format!("{p:.0}% · resets {}", clock_at(at)),
                None => "—".into(),
            };
            g.text(F::Med, 18.0, &right, ux + uw, uy + 20.0, 0x99ffffff, Align::Right);
            let frac = v.map(|(p, _)| p / 100.0).unwrap_or(0.0).clamp(0.0, 1.0);
            let col = if frac > 0.85 { 0xffff453a } else if frac > 0.6 { 0xffff9f0a } else { ORANGE };
            g.pill(ux, uy + 34.0, uw, 10.0, 5.0, 0x26ffffff);
            if frac > 0.0 {
                g.pill(ux, uy + 34.0, (uw * frac).max(10.0), 10.0, 5.0, col);
            }
            uy += 70.0;
        }
        // questions waiting for an answer
        let top = y + 270.0;
        if c.pending.is_empty() {
            let msg = if on { "No questions from Claude right now" } else { "Turn on Answer here (Y) to approve from the Brick" };
            g.text(F::Semi, 21.0, msg, x + w / 2.0, top + 120.0, 0x99ffffff, Align::Center);
            return;
        }
        let mut cy = top;
        let first = self.sel.saturating_sub(1);
        for (i, p) in c.pending.iter().enumerate().skip(first) {
            if cy > y + h - 80.0 {
                break;
            }
            let sel = i == self.sel;
            let lines = wrap(g, F::Med, 19.0, &p.detail, uw - 48.0, if sel { 5 } else { 1 });
            let ch = (60.0 + lines.len() as f32 * 25.0 + 12.0).min(y + h - 16.0 - cy);
            if sel {
                g.focus(ux, cy, uw, ch, 22.0);
            }
            g.pill(ux, cy, uw, ch, 22.0, if sel { 0x33ffffff } else { 0x14ffffff });
            let tw = g.fonts.width(F::Bold, 17.0, &p.tool) + 24.0;
            g.pill(ux + 20.0, cy + 14.0, tw, 30.0, 15.0, ORANGE);
            g.text(F::Bold, 17.0, &p.tool, ux + 20.0 + tw / 2.0, cy + 35.0, 0xffffffff, Align::Center);
            g.text(F::Semi, 18.0, &format!("in {}", p.project), ux + 32.0 + tw, cy + 35.0, 0xccffffff, Align::Left);
            g.text(F::Med, 16.0, &rel_time(unix_now() - p.asked), ux + uw - 20.0, cy + 35.0, 0x80ffffff, Align::Right);
            for (k, l) in lines.iter().enumerate() {
                g.text(F::Med, 19.0, l, ux + 22.0, cy + 76.0 + k as f32 * 25.0, 0xffffffff, Align::Left);
            }
            cy += ch + 12.0;
        }
    }

    fn draw_tv(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, _h: f32) {
        let t = &self.tv;
        let name = if t.name.is_empty() { "TV Remote".to_string() } else { t.name.clone() };
        let sub = if t.status.is_empty() { "Connecting…".to_string() } else { t.status.clone() };
        Self::title(g, x + 16.0, y + 8.0, "tv", &name, &sub, if t.connected { 0xff30d158 } else { 0xff8e8e93 });
        let lit = |k: &str| self.flash.map(|(l, at)| l == k && at.elapsed() < Duration::from_millis(220)).unwrap_or(false);
        let key_bg = |on: bool| if on { 0xe6ffffff } else { 0x26ffffff };
        let key_fg = |on: bool| if on { 0xff1c1c1e } else { 0xffffffff };
        // D-pad ring with OK in the middle
        let (cx, cy, r) = (x + 250.0, y + 340.0, 170.0);
        g.circle(cx, cy, r, 0x1fffffff);
        for (k, dx, dy) in [("up", 0.0, -1.0), ("down", 0.0, 1.0), ("left", -1.0, 0.0), ("right", 1.0, 0.0)] {
            let (px, py) = (cx + dx * r * 0.68, cy + dy * r * 0.68);
            if lit(k) {
                g.circle(px, py, 40.0, 0x59ffffff);
            }
            g.arrow(px, py, 22.0, 0xe6ffffff, k);
        }
        g.circle(cx, cy, r * 0.42, key_bg(lit("ok")));
        g.text(F::Bold, 28.0, "OK", cx, cy + 10.0, key_fg(lit("ok")), Align::Center);
        // buttons on the right
        let bx = x + 520.0;
        let rows: [[(&str, &str, &str); 3]; 2] = [
            [("back", "Back", "B"), ("home", "Home", "Y"), ("play", "Play", "X")],
            [("menu", "Menu", "START"), ("mute", "Mute", "SELECT"), ("", "", "")],
        ];
        for (ri, row) in rows.iter().enumerate() {
            for (ci, (k, label, btn)) in row.iter().enumerate() {
                if k.is_empty() {
                    continue;
                }
                let (px, py) = (bx + ci as f32 * 124.0 + 50.0, y + 200.0 + ri as f32 * 140.0);
                g.circle(px, py, 46.0, key_bg(lit(k)));
                let gl = match *k {
                    "home" => "apps",
                    "play" => "now",
                    "menu" => "sliders",
                    "mute" => "speaker",
                    _ => "",
                };
                if gl.is_empty() {
                    g.arrow(px, py, 24.0, key_fg(lit(k)), "left");
                } else {
                    g.glyph(gl, px, py, 30.0, key_fg(lit(k)));
                }
                g.text(F::Semi, 18.0, label, px, py + 76.0, 0xccffffff, Align::Center);
                g.text(F::Med, 15.0, btn, px, py + 98.0, 0x80ffffff, Align::Center);
            }
        }
        // volume rocker
        let (vx, vy, vw) = (bx + 10.0, y + 520.0, w - 520.0 - 60.0);
        g.pill(vx, vy, vw, 64.0, 32.0, 0x26ffffff);
        if lit("vol-") {
            g.pill(vx, vy, vw / 2.0, 64.0, 32.0, 0x59ffffff);
        }
        if lit("vol+") {
            g.pill(vx + vw / 2.0, vy, vw / 2.0, 64.0, 32.0, 0x59ffffff);
        }
        g.text(F::Bold, 30.0, "−", vx + vw * 0.18, vy + 43.0, 0xffffffff, Align::Center);
        g.text(F::Semi, 18.0, "Volume  L1 / R1", vx + vw / 2.0, vy + 39.0, 0xccffffff, Align::Center);
        g.text(F::Bold, 30.0, "+", vx + vw * 0.82, vy + 43.0, 0xffffffff, Align::Center);
    }

    fn draw_memos(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, h: f32) {
        let m = &self.memos;
        let sub = if m.loading && m.list.is_empty() {
            "Loading…".to_string()
        } else if let Some(p) = &m.posted {
            p.clone()
        } else {
            format!("{} recent notes", m.list.len())
        };
        Self::title(g, x + 16.0, y + 8.0, "memo", "Memos", &sub, 0xffff9f0a);
        if let Some(e) = m.error.as_ref().filter(|_| m.list.is_empty()) {
            let e = g.fit(F::Med, 20.0, e, w - 80.0);
            g.text(F::Med, 20.0, &e, x + w / 2.0, y + h / 2.0, 0xffff453a, Align::Center);
            return;
        }
        // cards: the selected one is shown in full, the others as 2 lines
        let (cx, cw) = (x + 32.0, w - 64.0);
        let mut cy = y + 112.0;
        let bottom = y + h - 20.0;
        let now = unix_now();
        let first = self.sel.saturating_sub(1);
        for (i, memo) in m.list.iter().enumerate().skip(first) {
            if cy > bottom - 60.0 {
                break;
            }
            let on = i == self.sel;
            let max_lines = if on { 9 } else { 2 };
            let lines = wrap(g, F::Med, 21.0, &memo.content, cw - 48.0, max_lines);
            let ch = (36.0 + lines.len() as f32 * 28.0 + 14.0).min(bottom - cy);
            if on {
                g.focus(cx, cy, cw, ch, 22.0);
            }
            g.pill(cx, cy, cw, ch, 22.0, if on { 0x33ffffff } else { 0x14ffffff });
            let when = rel_time(now - memo.created);
            g.text(F::Semi, 16.0, &when, cx + 24.0, cy + 28.0, 0xffff9f0a, Align::Left);
            if memo.pinned {
                g.text(F::Semi, 16.0, "Pinned", cx + cw - 24.0, cy + 28.0, 0x99ffffff, Align::Right);
            }
            for (k, l) in lines.iter().enumerate() {
                let ly = cy + 60.0 + k as f32 * 28.0;
                if ly > cy + ch - 8.0 {
                    break;
                }
                g.text(F::Med, 21.0, l, cx + 24.0, ly, 0xffffffff, Align::Left);
            }
            cy += ch + 12.0;
        }
    }

    /// The widget tile for an app (Widgets page and Home).
    pub fn tile(&self, g: &mut Gfx, key: &str, x: f32, y: f32, _w: f32, h: f32) {
        let pad = 22.0;
        match key {
            "speed" => {
                let s = &self.speed;
                g.circle(x + pad + 16.0, y + pad + 16.0, 16.0, 0xff30d158);
                g.glyph("bolt", x + pad + 16.0, y + pad + 16.0, 17.0, 0xffffffff);
                g.text(F::Semi, 20.0, "Speed", x + pad + 42.0, y + pad + 23.0, 0xffffffff, Align::Left);
                let v = if s.running { Some(s.live) } else { s.down };
                match v {
                    Some(n) => {
                        let num = if n >= 100.0 { format!("{n:.0}") } else { format!("{n:.1}") };
                        g.text(F::Bold, (h * 0.26).min(58.0), &num, x + pad, y + h * 0.62, 0xffffffff, Align::Left);
                        g.text(F::Semi, 19.0, "Mbps down", x + pad, y + h * 0.62 + 30.0, 0x99ffffff, Align::Left);
                        let foot = match (s.up, s.ping) {
                            _ if s.running => s.phase.clone(),
                            (Some(u), Some(p)) => format!("↑ {u:.0} Mbps · {p:.0} ms"),
                            _ => String::new(),
                        };
                        g.text(F::Med, 17.0, &foot, x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
                    }
                    None => {
                        g.text(F::Semi, 22.0, "Test your", x + pad, y + h * 0.58, 0xccffffff, Align::Left);
                        g.text(F::Semi, 22.0, "internet", x + pad, y + h * 0.58 + 28.0, 0xccffffff, Align::Left);
                        g.text(F::Med, 17.0, "A to open", x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
                    }
                }
            }
            "memos" => {
                let m = &self.memos;
                g.circle(x + pad + 16.0, y + pad + 16.0, 16.0, 0xffff9f0a);
                g.glyph("memo", x + pad + 16.0, y + pad + 16.0, 18.0, 0xffffffff);
                g.text(F::Semi, 20.0, "Memos", x + pad + 42.0, y + pad + 23.0, 0xffffffff, Align::Left);
                match m.list.first() {
                    Some(memo) => {
                        g.text(F::Semi, 16.0, &rel_time(unix_now() - memo.created), x + _w - pad, y + pad + 22.0, 0x99ffffff, Align::Right);
                        let lines = wrap(g, F::Med, 21.0, &memo.content, _w - 2.0 * pad, ((h - 110.0) / 28.0).max(1.0) as usize);
                        for (k, l) in lines.iter().enumerate() {
                            g.text(F::Med, 21.0, l, x + pad, y + 88.0 + k as f32 * 28.0, 0xe6ffffff, Align::Left);
                        }
                    }
                    None => {
                        let t = if m.error.is_some() { "Not set up" } else { "Loading…" };
                        g.text(F::Semi, 22.0, t, x + pad, y + h * 0.58, 0xccffffff, Align::Left);
                    }
                }
                g.text(F::Med, 17.0, &format!("{} notes", m.list.len()), x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
            }
            "claude" => {
                let c = &self.claude;
                g.circle(x + pad + 16.0, y + pad + 16.0, 16.0, 0xffd97757);
                g.glyph("sparkle", x + pad + 16.0, y + pad + 16.0, 18.0, 0xffffffff);
                g.text(F::Semi, 20.0, "Claude", x + pad + 42.0, y + pad + 23.0, 0xffffffff, Align::Left);
                if !c.pending.is_empty() {
                    let t = format!("{} waiting", c.pending.len());
                    let tw = g.fonts.width(F::Bold, 16.0, &t) + 22.0;
                    g.pill(x + _w - pad - tw, y + pad + 2.0, tw, 28.0, 14.0, 0xffff453a);
                    g.text(F::Bold, 16.0, &t, x + _w - pad - tw / 2.0, y + pad + 22.0, 0xffffffff, Align::Center);
                }
                let bw = _w - 2.0 * pad;
                for (k, (label, v)) in [("5 hours", c.five), ("Week", c.week)].iter().enumerate() {
                    let by = y + 86.0 + k as f32 * 60.0;
                    g.text(F::Semi, 18.0, label, x + pad, by, 0xccffffff, Align::Left);
                    let t = v.map(|(p, _)| format!("{p:.0}%")).unwrap_or("—".into());
                    g.text(F::Bold, 18.0, &t, x + pad + bw, by, 0xffffffff, Align::Right);
                    let f = v.map(|(p, _)| p / 100.0).unwrap_or(0.0).clamp(0.0, 1.0);
                    g.pill(x + pad, by + 12.0, bw, 8.0, 4.0, 0x26ffffff);
                    if f > 0.0 {
                        g.pill(x + pad, by + 12.0, (bw * f).max(8.0), 8.0, 4.0, 0xffd97757);
                    }
                }
                let foot = if c.error.is_some() { "Not set up".to_string() } else if !c.reachable { "Laptop not reachable".into() } else if self.approvals_on() { "Answering here".into() } else { c.host.clone() };
                g.text(F::Med, 17.0, &foot, x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
            }
            "tv" => {
                let t = &self.tv;
                g.circle(x + pad + 16.0, y + pad + 16.0, 16.0, if t.connected { 0xff30d158 } else { 0xff5e5ce6 });
                g.glyph("remote", x + pad + 16.0, y + pad + 16.0, 18.0, 0xffffffff);
                g.text(F::Semi, 20.0, "TV Remote", x + pad + 42.0, y + pad + 23.0, 0xffffffff, Align::Left);
                let name = if t.name.is_empty() { self.cfg.get("tv").map(|_| "Android TV".to_string()).unwrap_or("Not set up".into()) } else { t.name.clone() };
                g.text(F::Bold, 30.0, &name, x + pad, y + h * 0.56, 0xffffffff, Align::Left);
                let st = if t.connected { "Connected · A to open".to_string() } else if t.status.is_empty() { "A to open".into() } else { t.status.clone() };
                let st = g.fit(F::Med, 18.0, &st, _w * 0.55);
                g.text(F::Med, 18.0, &st, x + pad, y + h - 20.0, 0x99ffffff, Align::Left);
                // little d-pad on the right
                let (dx, dy) = (x + _w - pad - 70.0, y + h / 2.0 + 10.0);
                g.circle(dx, dy, 62.0, 0x1fffffff);
                g.circle(dx, dy, 24.0, 0x33ffffff);
                for d in ["up", "down", "left", "right"] {
                    let (ox, oy) = match d {
                        "up" => (0.0, -42.0),
                        "down" => (0.0, 42.0),
                        "left" => (-42.0, 0.0),
                        _ => (42.0, 0.0),
                    };
                    g.arrow(dx + ox, dy + oy, 12.0, 0xb3ffffff, d);
                }
            }
            "lan" => {
                let l = &self.lan;
                g.circle(x + pad + 16.0, y + pad + 16.0, 16.0, 0xff0a84ff);
                g.glyph("wifi", x + pad + 16.0, y + pad + 16.0, 16.0, 0xffffffff);
                g.text(F::Semi, 20.0, "Network", x + pad + 42.0, y + pad + 23.0, 0xffffffff, Align::Left);
                if l.devices.is_empty() {
                    g.text(F::Semi, 22.0, "See who's", x + pad, y + h * 0.58, 0xccffffff, Align::Left);
                    g.text(F::Semi, 22.0, "on your Wi-Fi", x + pad, y + h * 0.58 + 28.0, 0xccffffff, Align::Left);
                } else {
                    g.text(F::Bold, (h * 0.3).min(66.0), &l.devices.len().to_string(), x + pad, y + h * 0.64, 0xffffffff, Align::Left);
                    g.text(F::Semi, 19.0, "devices", x + pad, y + h * 0.64 + 30.0, 0x99ffffff, Align::Left);
                }
                let foot = if l.scanning { "Scanning…".to_string() } else { l.when.map(|t| format!("Scanned {}", ago(t))).unwrap_or("A to scan".into()) };
                g.text(F::Med, 17.0, &foot, x + pad, y + h - 20.0, 0x80ffffff, Align::Left);
            }
            _ => {}
        }
    }
}

/// Local clock time of a unix timestamp: "4:10 pm", or "Mon 9:00 am" if not today.
fn clock_at(t: i64) -> String {
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let tt = t as libc::time_t;
        libc::localtime_r(&tt, &mut tm);
        let mut now: libc::tm = std::mem::zeroed();
        let n = unix_now() as libc::time_t;
        libc::localtime_r(&n, &mut now);
        let h12 = (tm.tm_hour + 11) % 12 + 1;
        let ap = if tm.tm_hour < 12 { "am" } else { "pm" };
        let time = format!("{h12}:{:02} {ap}", tm.tm_min);
        if tm.tm_yday == now.tm_yday && tm.tm_year == now.tm_year {
            time
        } else {
            const D: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
            format!("{} {time}", D[tm.tm_wday as usize % 7])
        }
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// "2026-12-10T08:18:51Z" → unix seconds.
fn parse_time(t: &str) -> i64 {
    let n = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let (y, m, d) = (n(0, 4), n(5, 7), n(8, 10));
    // days from civil (Howard Hinnant)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + n(11, 13) * 3600 + n(14, 16) * 60 + n(17, 19)
}

fn rel_time(s: i64) -> String {
    match s {
        i64::MIN..=59 => "Just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86399 => format!("{} h ago", s / 3600),
        86400..=604799 => format!("{} days ago", s / 86400),
        _ => format!("{} weeks ago", s / 604800),
    }
}

/// Word-wrap `text` to `width`, at most `max` lines (the last one ends in … if cut).
fn wrap(g: &mut Gfx, f: F, size: f32, text: &str, width: f32, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for para in text.lines() {
        let para = para.trim();
        if para.is_empty() {
            continue;
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if g.fonts.width(f, size, &cand) <= width {
                line = cand;
            } else {
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
                line = word.to_string();
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    if out.len() > max {
        out.truncate(max);
        if let Some(l) = out.last_mut() {
            *l = g.fit(f, size, &format!("{l} …"), width);
        }
    }
    out.iter().map(|l| if g.fonts.width(f, size, l) > width { g.fit(f, size, l, width) } else { l.clone() }).collect()
}

fn memos_list(url: &str, tok: &str) -> Result<Vec<Memo>, String> {
    let r = ureq::get(&format!("{url}/api/v1/memos?pageSize=20"))
        .set("Authorization", &format!("Bearer {tok}"))
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| short_err(&e.to_string()))?;
    let v: serde_json::Value = r.into_json().map_err(|e| e.to_string())?;
    let list = v["memos"].as_array().cloned().unwrap_or_default();
    Ok(list
        .iter()
        .map(|m| Memo {
            content: m["content"].as_str().unwrap_or("").to_string(),
            created: parse_time(m["createTime"].as_str().unwrap_or("")),
            pinned: m["pinned"].as_bool().unwrap_or(false),
        })
        .collect())
}

fn ago(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        _ => format!("{} h ago", s / 3600),
    }
}

/// Pick an icon from a device's name.
fn device_glyph(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("tv") || n.contains("chromecast") || n.contains("fire") {
        "tv"
    } else if n.contains("iphone") || n.contains("phone") || n.contains("galaxy") || n.contains("pixel") || n.contains("redmi") || n.contains("vivo") || n.contains("samsung") || n.starts_with("v2") || n.starts_with("sm-") {
        "phone"
    } else if n.contains("xps") || n.contains("laptop") || n.contains("mac") || n.contains("pc") || n.contains("desktop") {
        "laptop"
    } else if n.contains("kobo") || n.contains("kindle") {
        "book"
    } else if n.contains("server") || n.contains("hole") || n.contains("nas") || n.contains("pi") {
        "server"
    } else {
        "dot"
    }
}

// ---------------------------------------------------------------- speed test

fn mbps(bytes: usize, t: Duration) -> f32 {
    bytes as f32 * 8.0 / t.as_secs_f32().max(0.001) / 1e6
}

/// Endless zeros that stop after `secs` (or `max` bytes), reporting progress.
struct Upload {
    sent: usize,
    max: usize,
    start: Instant,
    secs: f32,
    last: Instant,
    tx: Sender<Msg>,
    s: Speed,
}

impl Read for Upload {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let el = self.start.elapsed();
        if el.as_secs_f32() > self.secs || self.sent >= self.max {
            return Ok(0);
        }
        let n = buf.len().min(64 * 1024).min(self.max - self.sent);
        buf[..n].fill(0);
        self.sent += n;
        if self.last.elapsed() > Duration::from_millis(200) {
            self.last = Instant::now();
            self.s.live = mbps(self.sent, el);
            self.s.progress = el.as_secs_f32() / self.secs;
            let _ = self.tx.send(Msg::Speed(self.s.clone()));
        }
        Ok(n)
    }
}

/// Download `url` for up to `secs`, reporting live speed. Returns Mbps.
fn download(tx: &Sender<Msg>, s: &mut Speed, url: &str, secs: f32) -> Result<f32, String> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout_read(Duration::from_secs(10)).build();
    let mut buf = vec![0u8; 64 * 1024];
    let (start, mut last, mut got) = (Instant::now(), Instant::now(), 0usize);
    // skip the first half-second (TCP slow start) when measuring
    let mut warm: Option<(Instant, usize)> = None;
    // keep fetching (the file may end before the time is up on a fast line)
    let mut rd: Box<dyn Read> = Box::new(std::io::empty());
    loop {
        let mut n = rd.read(&mut buf).map_err(|e| short_err(&e.to_string()))?;
        if n == 0 {
            if start.elapsed().as_secs_f32() > secs {
                break;
            }
            rd = agent.get(url).call().map_err(|e| short_err(&e.to_string()))?.into_reader();
            n = rd.read(&mut buf).map_err(|e| short_err(&e.to_string()))?;
            if n == 0 {
                break;
            }
        }
        got += n;
        let el = start.elapsed();
        if warm.is_none() && el > Duration::from_millis(500) {
            warm = Some((Instant::now(), got));
        }
        if last.elapsed() > Duration::from_millis(200) {
            last = Instant::now();
            s.live = match warm {
                Some((t, b)) if t.elapsed() > Duration::from_millis(200) => mbps(got - b, t.elapsed()),
                _ => mbps(got, el),
            };
            s.progress = el.as_secs_f32() / secs;
            let _ = tx.send(Msg::Speed(s.clone()));
        }
        if el.as_secs_f32() > secs {
            break;
        }
    }
    Ok(match warm {
        Some((t, b)) if t.elapsed() > Duration::from_millis(300) => mbps(got - b, t.elapsed()),
        _ => mbps(got, start.elapsed()),
    })
}

fn short_err(e: &str) -> String {
    e.split(':').last().unwrap_or(e).trim().chars().take(80).collect()
}

fn speed_test(tx: Sender<Msg>, lan_url: Option<String>) {
    let mut s = Speed { running: true, phase: "Ping".into(), ..Default::default() };
    let _ = tx.send(Msg::Speed(s.clone()));
    // ping: TCP connect time to the test server (no raw sockets needed)
    let addr: Option<SocketAddr> = ("speed.cloudflare.com", 443).to_socket_addrs().ok().and_then(|mut a| a.next());
    let Some(addr) = addr else {
        s.running = false;
        s.error = Some("No internet (can't find the test server)".into());
        let _ = tx.send(Msg::Speed(s));
        return;
    };
    let mut pings: Vec<f32> = (0..5)
        .filter_map(|_| {
            let t = Instant::now();
            TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok().map(|_| t.elapsed().as_secs_f32() * 1000.0)
        })
        .collect();
    pings.sort_by(|a, b| a.total_cmp(b));
    s.ping = pings.get(pings.len() / 2).copied();
    s.phase = "Download".into();
    let _ = tx.send(Msg::Speed(s.clone()));
    match download(&tx, &mut s, "https://speed.cloudflare.com/__down?bytes=50000000", 8.0) {
        Ok(m) => s.down = Some(m),
        Err(e) => s.error = Some(format!("Download: {e}")),
    }
    s.phase = "Upload".into();
    s.live = 0.0;
    s.progress = 0.0;
    let _ = tx.send(Msg::Speed(s.clone()));
    let up = Upload { sent: 0, max: 60_000_000, start: Instant::now(), secs: 6.0, last: Instant::now(), tx: tx.clone(), s: s.clone() };
    let start = Instant::now();
    let counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c2 = counter.clone();
    struct Counted<R: Read>(R, std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl<R: Read> Read for Counted<R> {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(b)?;
            self.1.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
            Ok(n)
        }
    }
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout(Duration::from_secs(20)).build();
    match agent.post("https://speed.cloudflare.com/__up").set("Content-Type", "application/octet-stream").send(Counted(up, c2)) {
        Ok(_) => s.up = Some(mbps(counter.load(std::sync::atomic::Ordering::Relaxed), start.elapsed())),
        Err(e) => s.error = Some(format!("Upload: {}", short_err(&e.to_string()))),
    }
    if let Some(u) = lan_url {
        s.phase = "Home network".into();
        s.live = 0.0;
        let _ = tx.send(Msg::Speed(s.clone()));
        match download(&tx, &mut s, &u, 5.0) {
            Ok(m) => s.lan = Some(m),
            Err(e) => s.error = Some(format!("Home network: {e}")),
        }
    }
    s.running = false;
    s.phase.clear();
    s.when = Some(Instant::now());
    let _ = tx.send(Msg::Speed(s));
}

// ---------------------------------------------------------------- LAN scan

/// This device's IPv4 address and netmask on wlan0.
fn my_net() -> Option<(Ipv4Addr, Ipv4Addr)> {
    unsafe {
        let mut ifs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifs) != 0 {
            return None;
        }
        let mut cur = ifs;
        let mut out = None;
        while !cur.is_null() {
            let i = &*cur;
            if !i.ifa_addr.is_null() && (*i.ifa_addr).sa_family as i32 == libc::AF_INET && !i.ifa_netmask.is_null() {
                let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy();
                if name != "lo" {
                    let a = &*(i.ifa_addr as *const libc::sockaddr_in);
                    let m = &*(i.ifa_netmask as *const libc::sockaddr_in);
                    out = Some((Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)), Ipv4Addr::from(u32::from_be(m.sin_addr.s_addr))));
                    if name == "wlan0" {
                        break;
                    }
                }
            }
            cur = i.ifa_next;
        }
        libc::freeifaddrs(ifs);
        out
    }
}

/// Reverse DNS (the LAN's DNS server, e.g. Pi-hole, knows DHCP names).
fn host_name(ip: Ipv4Addr) -> String {
    unsafe {
        let mut sa: libc::sockaddr_in = std::mem::zeroed();
        sa.sin_family = libc::AF_INET as libc::sa_family_t;
        sa.sin_addr.s_addr = u32::from(ip).to_be();
        let mut host = [0 as libc::c_char; 256];
        let r = libc::getnameinfo(
            &sa as *const _ as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            host.as_mut_ptr(),
            host.len() as libc::socklen_t,
            std::ptr::null_mut(),
            0,
            libc::NI_NAMEREQD,
        );
        if r != 0 {
            return String::new();
        }
        let n = std::ffi::CStr::from_ptr(host.as_ptr()).to_string_lossy().to_string();
        let n = n.trim_end_matches('.').to_string();
        let short = n.split('.').next().unwrap_or(&n).to_string();
        if short == "pi" && n.contains("hole") { "Pi-hole".into() } else { short }
    }
}

fn default_gateway() -> Option<Ipv4Addr> {
    let t = std::fs::read_to_string("/proc/net/route").ok()?;
    t.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 2 && f[1] == "00000000").then(|| u32::from_str_radix(f[2], 16).ok()).flatten().map(|g| Ipv4Addr::from(u32::from_be(g)))
    })
}

fn lan_scan(tx: Sender<Msg>) {
    let mut l = Lan { scanning: true, ..Default::default() };
    let Some((me, mask)) = my_net() else {
        l.scanning = false;
        l.error = Some("Not connected to Wi-Fi".into());
        let _ = tx.send(Msg::Lan(l));
        return;
    };
    let (base, m) = (u32::from(me) & u32::from(mask), u32::from(mask));
    let hosts = (!m).min(1023); // at most a /22
    let sock = UdpSocket::bind("0.0.0.0:0").ok();
    // two passes of a tiny UDP packet to every address: the kernel ARPs for each one,
    // and every device that's awake answers ARP (even with a firewall)
    for pass in 0..2 {
        for h in 1..hosts {
            if let Some(s) = &sock {
                let _ = s.send_to(&[0], (Ipv4Addr::from(base | h), 9));
            }
            if h % 32 == 0 {
                l.progress = (pass as f32 * 0.4) + 0.4 * h as f32 / hosts as f32;
                let _ = tx.send(Msg::Lan(l.clone()));
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        std::thread::sleep(Duration::from_millis(1200));
    }
    l.progress = 0.85;
    let _ = tx.send(Msg::Lan(l.clone()));
    let arp = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
    let gw = default_gateway();
    let mut devs: Vec<Device> = arp
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 6 || f[2] != "0x2" || f[3] == "00:00:00:00:00:00" {
                return None;
            }
            let ip: Ipv4Addr = f[0].parse().ok()?;
            (u32::from(ip) & m == base).then(|| Device { ip, mac: f[3].to_string(), name: String::new(), me: false, router: Some(ip) == gw })
        })
        .collect();
    let my_mac = std::fs::read_to_string("/sys/class/net/wlan0/address").unwrap_or_default().trim().to_string();
    devs.push(Device { ip: me, mac: my_mac, name: String::new(), me: true, router: false });
    // names, a few lookups at a time
    let ips: Vec<Ipv4Addr> = devs.iter().map(|d| d.ip).collect();
    let names: Vec<String> = std::thread::scope(|sc| {
        let hs: Vec<_> = ips.chunks(6).map(|ch| sc.spawn(move || ch.iter().map(|ip| host_name(*ip)).collect::<Vec<_>>())).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    for (d, n) in devs.iter_mut().zip(names) {
        d.name = n;
    }
    devs.sort_by_key(|d| (!d.me, !d.router, u32::from(d.ip)));
    l.devices = devs;
    l.scanning = false;
    l.progress = 1.0;
    l.when = Some(Instant::now());
    let _ = tx.send(Msg::Lan(l));
}

// ---------------------------------------------------------------- TV remote

fn tv_worker(addr: String, tx: Sender<Msg>, keys: Receiver<u32>) {
    let mut t = Tv::default();
    let host = addr.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or(addr.clone());
    t.name = host.parse::<Ipv4Addr>().ok().map(host_name).filter(|n| !n.is_empty()).unwrap_or_default();
    t.status = "Setting up the remote…".into();
    let _ = tx.send(Msg::Tv(t.clone()));
    let key = match adb::load_or_make_key() {
        Ok(k) => k,
        Err(e) => {
            t.status = format!("Key error: {e}");
            let _ = tx.send(Msg::Tv(t));
            return;
        }
    };
    loop {
        t.status = "Connecting…".into();
        t.connected = false;
        let _ = tx.send(Msg::Tv(t.clone()));
        let tx2 = tx.clone();
        let t2 = t.clone();
        let res = adb::Shell::connect(&addr, &key, move || {
            let mut a = t2.clone();
            a.asking = true;
            a.status = "On the TV: allow USB debugging (tick Always allow)".into();
            let _ = tx2.send(Msg::Tv(a));
        });
        match res {
            Ok(mut sh) => {
                t.connected = true;
                t.asking = false;
                t.status = "Connected".into();
                let _ = tx.send(Msg::Tv(t.clone()));
                loop {
                    match keys.recv_timeout(Duration::from_secs(15)) {
                        Ok(code) => {
                            // send everything that's queued in one go
                            let mut line = format!("input keyevent {code}");
                            while let Ok(c) = keys.try_recv() {
                                line.push_str(&format!("; input keyevent {c}"));
                            }
                            line.push('\n');
                            if let Err(e) = sh.run(&line) {
                                t.status = format!("Lost the TV ({e})");
                                break;
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => sh.drain(),
                        Err(_) => return, // app closed
                    }
                }
            }
            Err(e) => {
                t.status = e;
                t.asking = false;
                let _ = tx.send(Msg::Tv(t.clone()));
                // try again in a bit (or right away when a key is pressed)
                match keys.recv_timeout(Duration::from_secs(8)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    _ => {}
                }
            }
        }
    }
}

// ---------------------------------------------------------------- Claude (via saranpod-bridge on the PC)

fn claude_poll(url: String, key: String, approvals: std::sync::Arc<std::sync::atomic::AtomicBool>, tx: Sender<Msg>) {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(2)).timeout(Duration::from_secs(4)).build();
    loop {
        let on = approvals.load(std::sync::atomic::Ordering::Relaxed);
        let r = agent.get(&format!("{url}/status?approvals={}", on as u8)).set("X-Key", &key).call();
        let mut c = Claude::default();
        match r.ok().and_then(|r| r.into_json::<serde_json::Value>().ok()) {
            Some(v) => {
                c.reachable = true;
                c.host = v["host"].as_str().unwrap_or("").to_string();
                c.usage_at = v["usage_at"].as_i64().unwrap_or(0);
                let lim = &v["usage"]["rate_limits"];
                let win = |w: &str| lim[w]["used_percentage"].as_f64().map(|p| (p as f32, lim[w]["resets_at"].as_i64().unwrap_or(0)));
                c.five = win("five_hour");
                c.week = win("seven_day");
                c.model = v["usage"]["model"].as_str().unwrap_or("").to_string();
                c.pending = v["pending"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|p| Pending {
                                id: p["id"].as_u64().unwrap_or(0),
                                tool: p["tool"].as_str().unwrap_or("?").to_string(),
                                detail: p["detail"].as_str().unwrap_or("").to_string(),
                                project: p["project"].as_str().unwrap_or("").to_string(),
                                asked: p["asked"].as_i64().unwrap_or(0),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
            }
            None => c.reachable = false,
        }
        let ok = c.reachable;
        if tx.send(Msg::Claude(c)).is_err() {
            return;
        }
        // quick while the laptop answers (questions show up fast), slow when it's away
        std::thread::sleep(Duration::from_millis(if ok { 1500 } else { 10_000 }));
    }
}
