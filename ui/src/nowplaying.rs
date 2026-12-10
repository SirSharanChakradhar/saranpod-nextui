//! Now Playing screen, shared by SaranPod Music and the SaranPod theme, in several styles.
//! The chosen style is kept in .userdata/tg5040/SaranPod/style.cfg so both apps agree.
use crate::gfx::{self, Align, F, Gfx, H, W};
use std::f32::consts::{PI, TAU};
use crate::ipc::State;
use crate::sys::Sys;
use crate::{mmss, widgets as wd};
use tiny_skia::Pixmap;

pub const STYLES: [&str; 8] = ["Classic", "Cover", "Glass", "Minimal", "Saran", "Island", "Card", "Retro"];
pub const WIDGET_STYLES: [&str; 3] = ["Cover", "Glass", "Minimal"];

const CFG: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod/style.cfg";

/// (Now Playing style, Home music widget style)
pub fn load() -> (usize, usize) {
    let t = std::fs::read_to_string(CFG).unwrap_or_default();
    let get = |k: &str, n: usize| t.lines().find_map(|l| l.strip_prefix(k)).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0) % n;
    (get("nowplaying=", STYLES.len()), get("widget=", WIDGET_STYLES.len()))
}

pub fn save(np: usize, widget: usize) {
    let _ = std::fs::create_dir_all("/mnt/SDCARD/.userdata/tg5040/SaranPod");
    let _ = std::fs::write(CFG, format!("nowplaying={np}\nwidget={widget}\n"));
}

pub struct Np<'a> {
    pub st: &'a State,
    pub art: Option<&'a Pixmap>,
    pub bg: Option<&'a Pixmap>, // blurred cover, full screen
    pub accent: u32,
    pub badge: String, // "Lossless", "MP3", "Buffering…"
}

const CREAM: u32 = 0xfff4efe6;
const INK: u32 = 0xff1c1c1e;

fn art(g: &mut Gfx, np: &Np, x: f32, y: f32, s: f32, r: f32) {
    g.shadow(x, y, s, s, r, 2.0);
    match np.art {
        Some(img) => g.image(img, x, y, s, s, r, 1.0),
        None => {
            g.pill(x, y, s, s, r, 0xff2c2c30);
            g.note(x + s / 2.0, y + s / 2.0, s * 0.3, 0x66ffffff);
        }
    }
}

fn progress(g: &mut Gfx, st: &State, x: f32, y: f32, w: f32, thick: f32) {
    let dur = st.duration.max(1.0);
    let pos = st.position.min(dur);
    g.pill(x, y, w, thick, thick / 2.0, 0x33ffffff);
    g.pill(x, y, w * st.loaded.clamp(0.0, 1.0), thick, thick / 2.0, 0x1fffffff);
    g.pill(x, y, (w * pos / dur).max(thick), thick, thick / 2.0, 0xe6ffffff);
    g.text(F::Med, 19.0, &mmss(pos), x, y + 30.0, 0x99ffffff, Align::Left);
    g.text(F::Med, 19.0, &format!("-{}", mmss(dur - pos)), x + w, y + 30.0, 0x99ffffff, Align::Right);
}

/// prev / play-pause / next. `cream` = big cream play disc (iOS 27 hero style).
fn controls(g: &mut Gfx, st: &State, c: f32, cy: f32, scale: f32, cream: bool) {
    let gap = 120.0 * scale;
    if cream {
        g.circle(c - gap, cy, 30.0 * scale, 0x33ffffff);
        g.skip(c - gap, cy, 28.0 * scale, 0xffffffff, false);
        g.circle(c, cy, 42.0 * scale, CREAM);
        if st.playing {
            g.pause(c, cy, 34.0 * scale, INK);
        } else {
            g.play(c + 3.0 * scale, cy, 36.0 * scale, INK);
        }
        g.circle(c + gap, cy, 30.0 * scale, 0x33ffffff);
        g.skip(c + gap, cy, 28.0 * scale, 0xffffffff, true);
    } else {
        g.skip(c - gap, cy, 46.0 * scale, 0xffffffff, false);
        if st.playing {
            g.pause(c, cy, 56.0 * scale, 0xffffffff);
        } else {
            g.play(c + 4.0 * scale, cy, 58.0 * scale, 0xffffffff);
        }
        g.skip(c + gap, cy, 46.0 * scale, 0xffffffff, true);
    }
}

fn volume(g: &mut Gfx, sys: &Sys, x: f32, y: f32, w: f32) {
    g.glyph("speaker", x + 12.0, y, 24.0, 0x99ffffff);
    g.glyph("speaker", x + w - 12.0, y, 30.0, 0xccffffff);
    let (l, r) = (x + 40.0, x + w - 44.0);
    let vol = sys.volume() as f32 / 20.0;
    g.pill(l, y - 3.5, r - l, 7.0, 3.5, 0x40ffffff);
    g.pill(l, y - 3.5, (r - l) * vol, 7.0, 3.5, 0xe6ffffff);
}

/// Audio output pill (like iOS's AirPlay button), centred at (cx, cy).
fn route(g: &mut Gfx, sys: &Sys, cx: f32, cy: f32) {
    let (rk, rn) = sys.audio_out();
    let c = if rk == "speaker" { 0xe6ffffff } else { 0xff0a84ff };
    let w = g.fonts.width(F::Semi, 19.0, &rn) + 64.0;
    g.pill(cx - w / 2.0, cy - 20.0, w, 40.0, 20.0, 0x26ffffff);
    g.glyph(rk, cx - w / 2.0 + 24.0, cy, 20.0, c);
    g.text(F::Semi, 19.0, &rn, cx - w / 2.0 + 44.0, cy + 7.0, c, Align::Left);
}

fn badge(g: &mut Gfx, np: &Np, cx: f32, cy: f32) {
    if np.badge.is_empty() {
        return;
    }
    let lc = if np.st.error.is_some() { np.accent } else { 0x99ffffff };
    let lw = g.fonts.width(F::Semi, 16.0, &np.badge) + 20.0;
    g.pill(cx - lw / 2.0, cy - 13.0, lw, 26.0, 13.0, 0x1fffffff);
    g.text(F::Semi, 16.0, &np.badge, cx, cy + 6.0, lc, Align::Center);
}


/// Track bar: rounded track, fill, optional round knob. Returns the fill end x.
fn bar(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, frac: f32, track: u32, fill: u32, knob: f32) -> f32 {
    let fx = x + w * frac.clamp(0.0, 1.0);
    g.pill(x, y, w, h, h / 2.0, track);
    g.pill(x, y, (fx - x).max(h), h, h / 2.0, fill);
    if knob > 0.0 {
        g.shadow(fx - knob, y + h / 2.0 - knob, knob * 2.0, knob * 2.0, knob, 0.8);
        g.circle(fx, y + h / 2.0, knob, 0xffffffff);
    }
    fx
}

fn frac(st: &State) -> f32 {
    let d = st.duration.max(1.0);
    st.position.min(d) / d
}

fn star(g: &mut Gfx, cx: f32, cy: f32, r: f32, c: u32, filled: bool) {
    let pts: Vec<(f32, f32)> = (0..=10)
        .map(|k| {
            let a = -PI / 2.0 + k as f32 * PI / 5.0;
            let rr = if k % 2 == 0 { r } else { r * 0.45 };
            (cx + rr * a.cos(), cy + rr * a.sin())
        })
        .collect();
    if filled {
        g.polygon(&pts, c);
    } else {
        g.line(&pts, r * 0.12, c);
    }
}

fn more(g: &mut Gfx, cx: f32, cy: f32, r: f32, c: u32) {
    g.arc(cx, cy, r, 0.0, TAU, r * 0.11, c);
    for k in [-1.0f32, 0.0, 1.0] {
        g.circle(cx + k * r * 0.42, cy, r * 0.1, c);
    }
}

/// Speech bubble with quote marks (lyrics).
fn lyrics(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    let (l, r, t, b) = (cx - s * 0.5, cx + s * 0.5, cy - s * 0.4, cy + s * 0.25);
    g.line(&[(l + s * 0.2, b), (l, b), (l, t), (r, t), (r, b), (cx - s * 0.05, b), (l + s * 0.15, cy + s * 0.48), (l + s * 0.2, b)], s * 0.09, c);
    for dx in [-0.13f32, 0.13] {
        g.circle(cx + dx * s, cy - s * 0.1, s * 0.07, c);
        g.line(&[(cx + dx * s + s * 0.06, cy - s * 0.1), (cx + dx * s + s * 0.01, cy + s * 0.04)], s * 0.06, c);
    }
}

/// Up Next list icon.
fn list(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    for k in -1..=1 {
        let y = cy + k as f32 * s * 0.3;
        g.circle(cx - s * 0.42, y, s * 0.07, c);
        g.line(&[(cx - s * 0.22, y), (cx + s * 0.48, y)], s * 0.09, c);
    }
}

fn airplay(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    for (k, r) in [0.18f32, 0.32, 0.46].iter().enumerate() {
        let _ = k;
        g.arc(cx, cy, s * r, PI * 0.8, PI * 2.2, s * 0.07, c);
    }
    g.polygon(&[(cx, cy + s * 0.12), (cx - s * 0.2, cy + s * 0.46), (cx + s * 0.2, cy + s * 0.46)], c);
}

fn repeat(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    let (l, r, t, b) = (cx - s * 0.42, cx + s * 0.42, cy - s * 0.22, cy + s * 0.22);
    g.line(&[(l, cy + s * 0.05), (l, t), (r - s * 0.08, t)], s * 0.08, c);
    g.line(&[(r - s * 0.2, t - s * 0.12), (r - s * 0.06, t), (r - s * 0.2, t + s * 0.12)], s * 0.08, c);
    g.line(&[(r, cy - s * 0.05), (r, b), (l + s * 0.08, b)], s * 0.08, c);
    g.line(&[(l + s * 0.2, b - s * 0.12), (l + s * 0.06, b), (l + s * 0.2, b + s * 0.12)], s * 0.08, c);
}

/// Little live waveform (moves while playing).
fn waveform(g: &mut Gfx, st: &State, x: f32, cy: f32, h: f32, c: u32) {
    let t = st.position * 6.0;
    for k in 0..5 {
        let v = if st.playing { 0.35 + 0.65 * ((t + k as f32 * 1.7).sin() * 0.5 + 0.5) } else { 0.3 };
        let bh = h * v;
        g.pill(x + k as f32 * h * 0.32, cy - bh / 2.0, h * 0.16, bh, h * 0.08, c);
    }
}

/// The soft full-screen artwork background, made once per cover.
fn soft_bg(art: &Pixmap) -> std::rc::Rc<Pixmap> {
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(usize, std::rc::Rc<Pixmap>)>> = const { std::cell::RefCell::new(None) };
    }
    let key = art.data().as_ptr() as usize ^ (art.width() as usize) << 1 ^ art.data().get(art.data().len() / 2).copied().unwrap_or(0) as usize;
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((k, p)) = c.as_ref() {
            if *k == key {
                return p.clone();
            }
        }
        let p = std::rc::Rc::new(gfx::soft_backdrop(art));
        *c = Some((key, p.clone()));
        p
    })
}

/// Lighten a dark artwork colour into a readable tint.
fn tint(art: Option<&Pixmap>, fallback: u32) -> u32 {
    match art {
        Some(a) => {
            let c = gfx::avg_color(a);
            let lum = ((c >> 16) & 255) * 3 + ((c >> 8) & 255) * 6 + (c & 255);
            gfx::shade(c, (1800.0 / lum.max(60) as f32).clamp(1.0, 4.0))
        }
        None => fallback,
    }
}

pub fn draw(g: &mut Gfx, sys: &Sys, style: usize, np: &Np) {
    let st = np.st;
    let Some(sg) = st.song.clone() else {
        wd::backdrop(g, np.bg, np.accent, 0);
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        g.note(W as f32 / 2.0, H as f32 / 2.0 - 60.0, 120.0, 0x66ffffff);
        g.text(F::Bold, 34.0, "Not Playing", W as f32 / 2.0, H as f32 / 2.0 + 70.0, 0xffffffff, Align::Center);
        return;
    };
    let (wf, hf) = (W as f32, H as f32);
    match style % STYLES.len() {
        // ---- Cover: the artwork fills the screen, details over a dark fade (iOS 27 hero)
        1 => {
            match np.art {
                Some(img) => g.image(img, 0.0, 0.0, wf, hf, 0.0, 1.0),
                None => wd::backdrop(g, np.bg, np.accent, 0),
            }
            g.vgradient(0.0, hf * 0.25, wf, hf * 0.75, 0x00000000, 0xf2000000);
            g.vgradient(0.0, 0.0, wf, 110.0, 0x80000000, 0x00000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let x = 56.0;
            let t = g.fit(F::Bold, 52.0, &sg.title, wf - 420.0);
            g.text(F::Bold, 52.0, &t, x, hf - 236.0, 0xffffffff, Align::Left);
            let a = g.fit(F::Semi, 28.0, &format!("{} — {}", sg.artist, sg.album), wf - 420.0);
            g.text(F::Semi, 28.0, &a, x, hf - 192.0, 0xccffffff, Align::Left);
            controls(g, st, wf - 190.0, hf - 220.0, 1.0, true);
            progress(g, st, x, hf - 140.0, wf - 2.0 * x, 8.0);
            route(g, sys, wf / 2.0, hf - 62.0);
            badge(g, np, wf - x - 50.0, hf - 62.0);
        }
        // ---- Glass: frosted landscape card (iOS Control Centre, expanded)
        2 => {
            wd::backdrop(g, np.bg, np.accent, 0x33000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (40.0f32, 140.0f32, wf - 80.0, 500.0f32);
            g.shadow(cx0, cy0, cw, ch, 56.0, 2.0);
            g.glass(cx0, cy0, cw, ch, 56.0);
            g.pill(cx0, cy0, cw, ch, 56.0, 0x2effffff);
            let asz = ch - 64.0;
            art(g, np, cx0 + 32.0, cy0 + 32.0, asz, 22.0);
            let x = cx0 + 32.0 + asz + 44.0;
            let w = cx0 + cw - 44.0 - x;
            let t = g.fit(F::Semi, 34.0, &sg.title, w - 60.0);
            g.text(F::Semi, 34.0, &t, x, cy0 + 84.0, 0xffffffff, Align::Left);
            let a = g.fit(F::Med, 29.0, &sg.artist, w - 60.0);
            g.text(F::Med, 29.0, &a, x, cy0 + 124.0, 0xb3ffffff, Align::Left);
            waveform(g, st, x + w - 46.0, cy0 + 72.0, 26.0, 0xccffffff);
            bar(g, x, cy0 + 168.0, w, 10.0, frac(st), 0x4dffffff, 0xf2ffffff, 0.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 20.0, &mmss(st.position.min(dur)), x, cy0 + 202.0, 0xb3ffffff, Align::Left);
            g.text(F::Med, 20.0, &format!("−{}", mmss(dur - st.position.min(dur))), x + w, cy0 + 202.0, 0xb3ffffff, Align::Right);
            controls(g, st, x + w / 2.0, cy0 + 280.0, 0.95, false);
            volume(g, sys, x, cy0 + 366.0, w);
            route(g, sys, x + w / 2.0, cy0 + 432.0);
            badge(g, np, wf / 2.0, cy0 + ch + 50.0);
        }
        // ---- Minimal: big type, small artwork
        3 => {
            wd::backdrop(g, np.bg, np.accent, 0x33000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let x = 64.0;
            art(g, np, x, 96.0, 150.0, 18.0);
            g.text(F::Semi, 20.0, if st.playing { "NOW PLAYING" } else { "PAUSED" }, x + 176.0, 150.0, np.accent, Align::Left);
            let al = g.fit(F::Med, 22.0, &sg.album, wf - x - 240.0);
            g.text(F::Med, 22.0, &al, x + 176.0, 184.0, 0x99ffffff, Align::Left);
            badge(g, np, x + 176.0 + 50.0, 222.0);
            let t = g.fit(F::Bold, 64.0, &sg.title, wf - 2.0 * x);
            g.text(F::Bold, 64.0, &t, x, 380.0, 0xffffffff, Align::Left);
            let a = g.fit(F::Semi, 36.0, &sg.artist, wf - 2.0 * x);
            g.text(F::Semi, 36.0, &a, x, 432.0, 0xb3ffffff, Align::Left);
            progress(g, st, x, 500.0, wf - 2.0 * x, 6.0);
            controls(g, st, wf / 2.0, 610.0, 1.0, true);
            route(g, sys, wf / 2.0, 700.0);
        }
        // ---- Classic: dark card, artwork left, details right (iOS media card)
        0 => {
            wd::backdrop(g, np.bg, np.accent, 0x66000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (36.0f32, 104.0f32, wf - 72.0, 600.0f32);
            g.shadow(cx0, cy0, cw, ch, 60.0, 2.5);
            g.pill(cx0, cy0, cw, ch, 60.0, 0xf0121214);
            let asz = ch - 72.0;
            art(g, np, cx0 + 36.0, cy0 + 36.0, asz, 24.0);
            let x = cx0 + 36.0 + asz + 40.0;
            let w = cx0 + cw - 40.0 - x;
            let (_, rn) = sys.audio_out();
            let src = g.fit(F::Semi, 19.0, &rn, w - 60.0);
            g.text(F::Semi, 19.0, &src, x, cy0 + 72.0, 0x8cffffff, Align::Left);
            airplay(g, x + w - 18.0, cy0 + 70.0, 36.0, 0xe6ffffff);
            let t = g.fit(F::Bold, 31.0, &sg.title, w - 10.0);
            g.text(F::Bold, 31.0, &t, x, cy0 + 112.0, 0xffffffff, Align::Left);
            let sub = if sg.album.is_empty() || sg.album == sg.title { sg.artist.clone() } else { format!("{} — {}", sg.artist, sg.album) };
            let a = g.fit(F::Med, 23.0, &sub, w);
            g.text(F::Med, 23.0, &a, x, cy0 + 146.0, 0xe6ffffff, Align::Left);
            bar(g, x, cy0 + 232.0, w, 5.0, frac(st), 0x40ffffff, 0xd9ffffff, 9.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 18.0, &mmss(st.position.min(dur)), x, cy0 + 268.0, 0x8cffffff, Align::Left);
            g.text(F::Med, 18.0, &format!("−{}", mmss(dur - st.position.min(dur))), x + w, cy0 + 268.0, 0x8cffffff, Align::Right);
            badge(g, np, x + w / 2.0, cy0 + 262.0);
            controls(g, st, x + w / 2.0, cy0 + 372.0, 0.85, false);
            let vy = cy0 + 486.0;
            g.glyph("speaker", x + 10.0, vy, 22.0, 0x99ffffff);
            g.glyph("speaker", x + w - 12.0, vy, 28.0, 0x99ffffff);
            bar(g, x + 38.0, vy - 3.0, w - 82.0, 6.0, sys.volume() as f32 / 20.0, 0x40ffffff, 0xd9ffffff, 15.0);
            if let Some(nx) = &st.next {
                let s = g.fit(F::Med, 17.0, &format!("Up next: {} — {}", nx.title, nx.artist), w);
                g.text(F::Med, 17.0, &s, x, cy0 + ch - 36.0, 0x73ffffff, Align::Left);
            }
        }
        // ---- Saran: the blue iPod screen. Artwork melts into a background of its own colour.
        4 => {
            // background: the album art itself, blurred and faded (no flat colour)
            let base = np.art.map(|a| gfx::shade(gfx::avg_color(a), 0.72)).unwrap_or(0xff1d3a55);
            match np.art {
                Some(img) => {
                    let bg = soft_bg(img);
                    g.blit(&bg);
                    g.vgradient(0.0, hf * 0.6, wf, hf * 0.4, 0x00000000, 0x40000000);
                }
                None => g.fill(base),
            }
            match np.art {
                Some(img) => g.faded_art(img, 0.0, 70.0, 500.0, 0.5, 0.42),
                None => g.note(220.0, 300.0, 150.0, 0x40ffffff),
            }
            // status bar: "9:41 AM  Music" … wifi, battery
            let ap = crate::ampm();
            let tw = g.text(F::Semi, 28.0, &format!("{}{}{}", crate::clock(), if ap.is_empty() { "" } else { " " }, ap), 50.0, 54.0, 0xffffffff, Align::Left);
            g.text(F::Med, 28.0, "Music", 50.0 + tw + 14.0, 54.0, 0x99ffffff, Align::Left);
            let (pct, chg) = sys.battery();
            g.battery(wf - 50.0 - 50.0, 44.0, pct, chg, 0xffffffff);
            g.wifi(wf - 50.0 - 82.0, 44.0, sys.wifi(), 0xffffffff);
            // title (with a little format box like the E badge), artist, album
            let x = 466.0;
            // the little box after the title shows the format only when the quality line says something else
            let tag = if np.badge.is_empty() || np.badge.eq_ignore_ascii_case(&sg.suffix) { String::new() } else { sg.suffix.to_uppercase() };
            let tag_w = if tag.is_empty() { 0.0 } else { g.fonts.width(F::Bold, 20.0, &tag) + 20.0 };
            let t = g.fit(F::Bold, 48.0, &sg.title, wf - 50.0 - x - tag_w - 16.0);
            let w = g.text(F::Bold, 48.0, &t, x, 226.0, 0xffffffff, Align::Left);
            if tag_w > 0.0 {
                let bx = x + w + 16.0;
                g.pill(bx, 194.0, tag_w, 36.0, 7.0, 0xffcfe0f0);
                g.text(F::Bold, 20.0, &tag, bx + tag_w / 2.0, 219.0, gfx::shade(base, 0.8), Align::Center);
            }
            let a = g.fit(F::Med, 34.0, &sg.artist, wf - 50.0 - x);
            g.text(F::Med, 34.0, &a, x, 290.0, 0xf2ffffff, Align::Left);
            if !sg.album.is_empty() && sg.album != sg.title {
                let al = g.fit(F::Med, 34.0, &sg.album, wf - 50.0 - x);
                g.text(F::Med, 34.0, &al, x, 350.0, 0x99ffffff, Align::Left);
            }
            // quality line ("Lossless") with a small mark, star and •••
            let q = if np.badge.is_empty() { sg.suffix.to_uppercase() } else { np.badge.clone() };
            if !q.is_empty() {
                for k in 0..4 {
                    let bh = [14.0f32, 26.0, 34.0, 20.0][k];
                    g.pill(52.0 + k as f32 * 11.0, 506.0 - bh / 2.0, 6.0, bh, 3.0, 0xffffffff);
                }
                let mut it = q.splitn(2, ' ');
                let first = it.next().unwrap_or("");
                let fw = g.text(F::Bold, 34.0, first, 106.0, 518.0, 0xffffffff, Align::Left);
                if let Some(rest) = it.next() {
                    g.text(F::Med, 34.0, rest, 106.0 + fw + 10.0, 518.0, 0xffffffff, Align::Left);
                }
            }
            star(g, 829.0, 506.0, 21.0, 0xffffffff, sg.starred);
            more(g, 939.0, 506.0, 21.0, 0xffffffff);
            // time + progress
            let dur = st.duration.max(1.0);
            g.text(F::Med, 24.0, &mmss(st.position.min(dur)), 52.0, 584.0, 0x99ffffff, Align::Left);
            g.text(F::Med, 24.0, &format!("-{}", mmss(dur - st.position.min(dur))), wf - 52.0, 584.0, 0x99ffffff, Align::Right);
            bar(g, 52.0, 602.0, wf - 104.0, 11.0, frac(st), 0x33ffffff, 0xffd3e2f0, 0.0);
            // where it's playing, lyrics, up next
            let (rk, rn) = sys.audio_out();
            g.glyph(if rk == "speaker" { "speaker" } else { rk }, 70.0, 690.0, 34.0, 0xccffffff);
            let r = g.fit(F::Med, 28.0, &rn, 640.0);
            g.text(F::Med, 28.0, &r, 104.0, 700.0, 0xccffffff, Align::Left);
            lyrics(g, 829.0, 690.0, 38.0, 0xccffffff);
            list(g, 939.0, 690.0, 38.0, 0xccffffff);
        }
        // ---- Island: black expanded Dynamic Island card
        5 => {
            wd::backdrop(g, np.bg, np.accent, 0x99000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (60.0f32, 170.0f32, wf - 120.0, 430.0f32);
            g.shadow(cx0, cy0, cw, ch, 100.0, 3.0);
            g.pill(cx0, cy0, cw, ch, 100.0, 0xff000000);
            let x = cx0 + 60.0;
            art(g, np, x, cy0 + 54.0, 150.0, 30.0);
            let tx = x + 186.0;
            let tw = cx0 + cw - 160.0 - tx;
            let t = g.fit(F::Semi, 38.0, &sg.title, tw);
            g.text(F::Semi, 38.0, &t, tx, cy0 + 120.0, 0xffffffff, Align::Left);
            let a = g.fit(F::Med, 33.0, &sg.artist, tw);
            g.text(F::Med, 33.0, &a, tx, cy0 + 166.0, 0x99ffffff, Align::Left);
            waveform(g, st, cx0 + cw - 124.0, cy0 + 112.0, 44.0, tint(np.art, np.accent));
            let dur = st.duration.max(1.0);
            let py = cy0 + 262.0;
            g.text(F::Med, 25.0, &mmss(st.position.min(dur)), x, py + 9.0, 0x99ffffff, Align::Left);
            g.text(F::Med, 25.0, &format!("−{}", mmss(dur - st.position.min(dur))), cx0 + cw - 60.0, py + 9.0, 0x99ffffff, Align::Right);
            bar(g, x + 80.0, py - 8.0, cw - 120.0 - 180.0, 16.0, frac(st), 0xff2c2c2e, 0xff8e8e93, 0.0);
            let cyy = cy0 + 352.0;
            let c = wf / 2.0;
            g.skip(c - 140.0, cyy, 58.0, 0xffffffff, false);
            if st.playing { g.pause(c, cyy, 64.0, 0xffffffff) } else { g.play(c + 5.0, cyy, 66.0, 0xffffffff) }
            g.skip(c + 140.0, cyy, 58.0, 0xffffffff, true);
            let (rk, _) = sys.audio_out();
            g.glyph(if rk == "speaker" { "speaker" } else { rk }, cx0 + cw - 96.0, cyy, 40.0, 0x99ffffff);
            badge(g, np, wf / 2.0, cy0 + ch + 54.0);
        }
        // ---- Card: square dark music card
        6 => {
            g.vgradient(0.0, 0.0, wf, hf, 0xff3b404c, 0xff262a32);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cw, ch) = (560.0f32, 600.0f32);
            let (cx0, cy0) = (wf / 2.0 - cw / 2.0, 108.0);
            g.shadow(cx0, cy0, cw, ch, 60.0, 3.0);
            g.pill(cx0, cy0, cw, ch, 60.0, 0xff1e2129);
            g.circle(cx0 + 72.0, cy0 + 72.0, 32.0, 0xff353a46);
            g.heart(cx0 + 72.0, cy0 + 72.0, 26.0, if sg.starred { np.accent } else { 0xccffffff });
            g.circle(cx0 + cw - 72.0, cy0 + 72.0, 32.0, 0xff353a46);
            g.glyph("speaker", cx0 + cw - 72.0, cy0 + 72.0, 26.0, 0xccffffff);
            let asz = 230.0;
            let (ax, ay) = (cx0 + 44.0, cy0 + 170.0);
            art(g, np, ax, ay, asz, 20.0);
            let tx = ax + asz + 28.0;
            let tw = cx0 + cw - 40.0 - tx;
            let a = g.fit(F::Med, 21.0, &sg.artist, tw);
            g.text(F::Med, 21.0, &a, tx, ay + 30.0, 0x99c8cdd8, Align::Left);
            for (k, l) in wd::wrap(g, F::Bold, 31.0, &sg.title, tw, 3).iter().enumerate() {
                g.text(F::Bold, 31.0, l, tx, ay + 74.0 + k as f32 * 38.0, 0xffffffff, Align::Left);
            }
            let by = ay + asz - 38.0;
            g.circle(tx + 38.0, by, 38.0, 0xff353a46);
            if st.playing { g.pause(tx + 38.0, by, 30.0, 0xffffffff) } else { g.play(tx + 41.0, by, 32.0, 0xffffffff) }
            g.circle(tx + 118.0, by, 29.0, 0xff353a46);
            g.skip(tx + 118.0, by, 24.0, 0xffffffff, false);
            g.circle(tx + 186.0, by, 29.0, 0xff353a46);
            g.skip(tx + 186.0, by, 24.0, 0xffffffff, true);
            let (px, pw, py) = (ax, cw - 88.0, cy0 + ch - 112.0);
            g.pill(px, py, pw, 6.0, 3.0, 0xff2e333d);
            let fw = (pw * frac(st)).max(6.0);
            g.hgradient(px, py, fw, 6.0, 0xff5b6170, 0xffcbb68c);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 21.0, &mmss(st.position.min(dur)), px, py + 52.0, 0x99c8cdd8, Align::Left);
            g.text(F::Med, 21.0, &mmss(dur), px + pw, py + 52.0, 0x99c8cdd8, Align::Right);
            g.glyph("shuffle", wf / 2.0 - 28.0, py + 44.0, 28.0, 0x99c8cdd8);
            repeat(g, wf / 2.0 + 28.0, py + 44.0, 28.0, 0xe6ffffff);
        }
        // ---- Retro: glossy 2010s skeuomorphic player
        _ => {
            g.fill(0xffd8d8d8);
            for k in (0..H as i32).step_by(6) {
                g.rect(0.0, k as f32, wf, 2.0, 0x0d000000);
            }
            let (px0, py0, pw, ph) = (100.0f32, 150.0f32, wf - 200.0, 470.0f32);
            g.shadow(px0, py0, pw, ph, 12.0, 2.5);
            g.pill(px0, py0, pw, ph, 12.0, 0xff1e1e20);
            let top = 340.0;
            if let Some(b) = np.bg {
                g.image(b, px0, py0, pw, top, 12.0, 0.55);
            }
            g.pill(px0, py0, pw, top, 12.0, 0x66000000);
            let asz = 280.0;
            g.rect(px0 + 28.0, py0 + 28.0, asz + 4.0, asz + 4.0, 0x33ffffff);
            art(g, np, px0 + 30.0, py0 + 30.0, asz, 2.0);
            let x = px0 + asz + 66.0;
            let w = px0 + pw - 30.0 - x;
            let t = g.fit(F::Bold, 34.0, &sg.title, w);
            g.text(F::Bold, 34.0, &t, x, py0 + 74.0, 0xffffffff, Align::Left);
            let a = g.fit(F::Bold, 24.0, &sg.artist, w);
            g.text(F::Bold, 24.0, &a, x, py0 + 112.0, 0xff8c8c8c, Align::Left);
            for k in 0..5 {
                let on = sg.starred;
                star(g, x + 16.0 + k as f32 * 36.0, py0 + 150.0, 14.0, if on { 0xffffc93c } else { 0x55ffffff }, true);
            }
            let vy = py0 + 220.0;
            g.glyph("speaker", x + 12.0, vy, 24.0, 0xffcfcfcf);
            g.glyph("speaker", x + w - 12.0, vy, 30.0, 0xffcfcfcf);
            let (vl, vw) = (x + 40.0, w - 84.0);
            g.pill(vl, vy - 5.0, vw, 10.0, 5.0, 0xff0d0d0d);
            let vf = vw * sys.volume() as f32 / 20.0;
            g.vgradient(vl, vy - 4.0, vf.max(8.0), 8.0, 0xff7cc4ff, 0xff1f74d1);
            g.circle(vl + vf, vy, 14.0, 0xff9a9a9a);
            g.circle(vl + vf, vy - 1.0, 12.0, 0xfff2f2f2);
            // control bar
            let by = py0 + top;
            g.vgradient(px0, by, pw, ph - top, 0xff3a3a3d, 0xff1b1b1d);
            g.rect(px0, by, pw, 1.0, 0x33ffffff);
            let cy = by + (ph - top) / 2.0;
            g.skip(px0 + 62.0, cy, 34.0, 0xffe6e6e6, false);
            if st.playing { g.pause(px0 + 126.0, cy, 36.0, 0xffe6e6e6) } else { g.play(px0 + 129.0, cy, 38.0, 0xffe6e6e6) }
            g.skip(px0 + 190.0, cy, 34.0, 0xffe6e6e6, true);
            g.rect(px0 + 240.0, by + 12.0, 1.0, ph - top - 24.0, 0xff0a0a0a);
            g.rect(px0 + 241.0, by + 12.0, 1.0, ph - top - 24.0, 0x22ffffff);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 22.0, &mmss(st.position.min(dur)), px0 + 270.0, cy + 8.0, 0xffcfcfcf, Align::Left);
            g.text(F::Med, 22.0, &mmss(dur), px0 + pw - 30.0, cy + 8.0, 0xffcfcfcf, Align::Right);
            let (bl, bw) = (px0 + 340.0, pw - 30.0 - 80.0 - 340.0);
            g.pill(bl, cy - 6.0, bw, 12.0, 6.0, 0xff0d0d0d);
            let bf = (bw * frac(st)).max(12.0);
            g.vgradient(bl + 1.0, cy - 5.0, bf - 2.0, 10.0, 0xff6cc0ff, 0xff1d6fcf);
        }
    }
}
