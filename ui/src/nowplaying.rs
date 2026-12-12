//! Now Playing screen, shared by SaranPod Music and the SaranPod theme, in several styles.
//! The chosen style is kept in .userdata/tg5040/SaranPod/style.cfg so both apps agree.
use crate::gfx::{self, Align, F, Gfx, H, W};
use std::f32::consts::{PI, TAU};
use crate::ipc::State;
use crate::sys::Sys;
use crate::{mmss, widgets as wd};
use tiny_skia::Pixmap;

pub const STYLES: [&str; 13] = ["Classic", "Cover", "Glass", "Minimal", "Saran", "Island", "Card", "Retro", "Classic v2", "Classic v3", "Lyrics", "Square", "Noir"];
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

/// Something on the Now Playing screen that can be focused with the D-pad and pressed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Prev,
    Toggle,
    Next,
    Star,
    More,
    Lyrics,
    Queue,
    Shuffle,
    Repeat,
    Volume,
    Seek,
    Route,
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub act: Act,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

thread_local! {
    static TARGETS: std::cell::RefCell<Vec<Target>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Register a pressable thing drawn by the current style.
fn hit(act: Act, x: f32, y: f32, w: f32, h: f32) {
    TARGETS.with(|t| t.borrow_mut().push(Target { act, x, y, w, h }));
}

/// Square hit box around a centre.
fn hit_c(act: Act, cx: f32, cy: f32, r: f32) {
    hit(act, cx - r, cy - r, r * 2.0, r * 2.0);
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
    hit(Act::Seek, x - 8.0, y - 14.0, w + 16.0, thick + 28.0);
    g.pill(x, y, w, thick, thick / 2.0, 0x33ffffff);
    g.pill(x, y, w * st.loaded.clamp(0.0, 1.0), thick, thick / 2.0, 0x1fffffff);
    g.pill(x, y, (w * pos / dur).max(thick), thick, thick / 2.0, 0xe6ffffff);
    g.text(F::Med, 19.0, &mmss(pos), x, y + 30.0, 0x99ffffff, Align::Left);
    g.text(F::Med, 19.0, &format!("-{}", mmss(dur - pos)), x + w, y + 30.0, 0x99ffffff, Align::Right);
}

/// prev / play-pause / next. `cream` = big cream play disc (iOS 27 hero style).
fn controls(g: &mut Gfx, st: &State, c: f32, cy: f32, scale: f32, cream: bool) {
    let gap = 120.0 * scale;
    hit_c(Act::Prev, c - gap, cy, 40.0 * scale);
    hit_c(Act::Toggle, c, cy, 48.0 * scale);
    hit_c(Act::Next, c + gap, cy, 40.0 * scale);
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
    hit(Act::Volume, x, y - 22.0, w, 44.0);
    let vol = sys.volume() as f32 / 20.0;
    g.pill(l, y - 3.5, r - l, 7.0, 3.5, 0x40ffffff);
    g.pill(l, y - 3.5, (r - l) * vol, 7.0, 3.5, 0xe6ffffff);
}

/// Audio output pill (like iOS's AirPlay button), centred at (cx, cy).
fn route(g: &mut Gfx, sys: &Sys, cx: f32, cy: f32) {
    let (rk, rn) = sys.audio_out();
    let c = if rk == "speaker" { 0xe6ffffff } else { 0xff0a84ff };
    let w = g.fonts.width(F::Semi, 19.0, &rn) + 64.0;
    hit(Act::Route, cx - w / 2.0, cy - 20.0, w, 40.0);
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

/// The quality pill, left-aligned and larger (Saran).
fn badge_left(g: &mut Gfx, np: &Np, x: f32, cy: f32) {
    if np.badge.is_empty() {
        return;
    }
    let lc = if np.st.error.is_some() { np.accent } else { 0xe6ffffff };
    let lw = g.fonts.width(F::Semi, 24.0, &np.badge) + 36.0;
    g.pill(x, cy - 22.0, lw, 44.0, 22.0, 0x33ffffff);
    g.text(F::Semi, 24.0, &np.badge, x + lw / 2.0, cy + 9.0, lc, Align::Center);
}

/// Repeat state colour: dim when off.
fn rep_col(st: &State) -> u32 {
    if st.repeat == 0 { 0x80ffffff } else { 0xffffffff }
}

thread_local! {
    static LYR_OFF: std::cell::Cell<f32> = const { std::cell::Cell::new(-1.0) };
}

/// Synced lyrics column from SaranPod for Android: the current line bright, the rest dimmer
/// the further away they are, gliding up as the song plays and fading under the top.
fn lyrics_column(g: &mut Gfx, st: &State, x0: f32, x1: f32) {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(sg) = &st.song else { return };
    let lyr = lyrics_for(sg);
    let lines = match &lyr {
        Some((_, _, l)) if !l.is_empty() => l.clone(),
        _ => {
            let m = if lyr.is_none() { "Loading lyrics…" } else { "No lyrics for this song" };
            g.text(F::Bold, 28.0, m, x0, 392.0, 0x80ffffff, Align::Left);
            LYR_ANIM.store(false, Relaxed);
            return;
        }
    };
    let synced = lyr.as_ref().map(|l| l.1).unwrap_or(false);
    let ms = (st.position * 1000.0) as i64;
    let cur = if synced {
        lines.iter().rposition(|l| l.0 >= 0 && l.0 <= ms + 250).unwrap_or(0)
    } else {
        ((st.position / st.duration.max(1.0)) * (lines.len() - 1) as f32).round() as usize
    };
    let (lh, gap) = (48.0f32, 26.0f32);
    let rows: Vec<Vec<String>> = lines.iter().map(|l| wd::wrap(g, F::Bold, 38.0, if l.1.is_empty() { "♪" } else { &l.1 }, x1 - x0, 4)).collect();
    let mut ys = Vec::with_capacity(rows.len());
    let mut acc = 0.0;
    for r in &rows {
        ys.push(acc);
        acc += r.len() as f32 * lh + gap;
    }
    let target = ys[cur.min(ys.len() - 1)];
    let mut off = LYR_OFF.with(|o| o.get());
    if off < 0.0 || (target - off).abs() > 2000.0 {
        off = target;
    } else if (target - off).abs() > 0.5 {
        off += (target - off) * 0.16;
    } else {
        off = target;
    }
    LYR_ANIM.store((target - off).abs() > 0.5, Relaxed);
    LYR_OFF.with(|o| o.set(off));
    let base = 300.0 - off;
    for (i, r) in rows.iter().enumerate() {
        let y = base + ys[i];
        if y > H as f32 + 40.0 {
            break;
        }
        if y + r.len() as f32 * lh < 60.0 {
            continue;
        }
        let mut a: u32 = if i == cur {
            0xff
        } else {
            let d = (i as i32 - cur as i32).unsigned_abs();
            if i < cur { 0x40u32.saturating_sub(d * 8).max(0x1a) } else { 0x66u32.saturating_sub(d * 10).max(0x22) }
        };
        for (k, row) in r.iter().enumerate() {
            let ry = y + lh * (k as f32 + 1.0) - 8.0;
            if ry < 100.0 {
                continue;
            }
            if ry < 150.0 {
                a = (a as f32 * (ry - 100.0) / 50.0) as u32;
            }
            g.text(F::Bold, 38.0, row, x0, ry, a << 24 | 0xffffff, Align::Left);
        }
    }
    if !synced {
        g.text(F::Med, 18.0, "Lyrics not time-synced", x0, H as f32 - 24.0, 0x66ffffff, Align::Left);
    }
}

/// Round frosted button.
fn round_btn(g: &mut Gfx, cx: f32, cy: f32, r: f32) {
    g.circle(cx, cy, r, 0x2effffff);
    g.arc(cx, cy, r - 1.0, 0.0, TAU, 1.5, 0x33ffffff);
}

/// Share icon: a box open at the top with an arrow out of it.
fn share(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: u32) {
    let w = s * 0.09;
    g.line(&[(cx - s * 0.16, cy - s * 0.12), (cx - s * 0.34, cy - s * 0.12), (cx - s * 0.34, cy + s * 0.42), (cx + s * 0.34, cy + s * 0.42), (cx + s * 0.34, cy - s * 0.12), (cx + s * 0.16, cy - s * 0.12)], w, c);
    g.line(&[(cx, cy + s * 0.14), (cx, cy - s * 0.46)], w, c);
    g.line(&[(cx - s * 0.17, cy - s * 0.29), (cx, cy - s * 0.46), (cx + s * 0.17, cy - s * 0.29)], w, c);
}

/// Draws the style and returns everything on it that can be pressed.
pub fn draw(g: &mut Gfx, sys: &Sys, style: usize, np: &Np) -> Vec<Target> {
    TARGETS.with(|t| t.borrow_mut().clear());
    draw_style(g, sys, style, np);
    TARGETS.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

fn draw_style(g: &mut Gfx, sys: &Sys, style: usize, np: &Np) {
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
        // ---- Noir: one black card with a thin rim light; artwork left, details right,
        //      hairlines and plain white controls (like the desktop's music widget)
        12 => {
            g.fill(0xff000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cx0, cy0, cw, ch) = (36.0f32, 96.0f32, wf - 72.0, 560.0f32);
            g.noir_card(cx0, cy0, cw, ch, 44.0);
            let asz = ch - 72.0;
            art(g, np, cx0 + 36.0, cy0 + 36.0, asz, 26.0);
            let x = cx0 + 36.0 + asz + 40.0;
            let w = cx0 + cw - 40.0 - x;
            let label = match (st.playing, np.badge.is_empty()) {
                (true, true) => "NOW PLAYING".to_string(),
                (false, true) => "PAUSED".to_string(),
                (p, false) => format!("{} · {}", if p { "NOW PLAYING" } else { "PAUSED" }, np.badge.to_uppercase()),
            };
            g.text(F::Semi, 18.0, &label, x, cy0 + 70.0, 0x8cffffff, Align::Left);
            g.marquee(F::Semi, 36.0, &sg.title, x, cy0 + 124.0, w, 0xffffffff, Align::Left);
            let a = g.fit(F::Med, 26.0, &sg.artist, w);
            g.text(F::Med, 26.0, &a, x, cy0 + 162.0, 0xb3ffffff, Align::Left);
            if !sg.album.is_empty() && sg.album != sg.title {
                let al = g.fit(F::Med, 21.0, &sg.album, w);
                g.text(F::Med, 21.0, &al, x, cy0 + 194.0, 0x66ffffff, Align::Left);
            }
            let py = cy0 + 270.0;
            bar(g, x, py, w, 4.0, frac(st), 0x26ffffff, 0xffffffff, 0.0);
            hit(Act::Seek, x - 8.0, py - 18.0, w + 16.0, 40.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 19.0, &mmss(st.position.min(dur)), x, py + 32.0, 0x8cffffff, Align::Left);
            g.text(F::Med, 19.0, &format!("−{}", mmss(dur - st.position.min(dur))), x + w, py + 32.0, 0x8cffffff, Align::Right);
            controls(g, st, x + w / 2.0, cy0 + 390.0, 0.8, false);
            // volume: a hairline between two small speakers
            let vy = cy0 + ch - 64.0;
            g.glyph("speaker", x + 10.0, vy, 20.0, 0x8cffffff);
            g.glyph("speaker", x + w - 10.0, vy, 26.0, 0xccffffff);
            let (l, r) = (x + 36.0, x + w - 40.0);
            hit(Act::Volume, x, vy - 22.0, w, 44.0);
            bar(g, l, vy - 2.0, r - l, 4.0, sys.volume() as f32 / 20.0, 0x26ffffff, 0xffffffff, 0.0);
            // where it plays, small and grey
            let (rk, rn) = sys.audio_out();
            let rn = g.fit(F::Med, 19.0, &rn, cw - 200.0);
            let tw = g.fonts.width(F::Med, 19.0, &rn);
            g.glyph(rk, wf / 2.0 - tw / 2.0 - 16.0, cy0 + ch + 42.0, 20.0, 0x99ffffff);
            g.text(F::Med, 19.0, &rn, wf / 2.0 + 4.0, cy0 + ch + 49.0, 0x99ffffff, Align::Center);
        }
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
            g.marquee(F::Bold, 52.0, &sg.title, x, hf - 236.0, wf - 420.0, 0xffffffff, Align::Left);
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
            g.marquee(F::Semi, 34.0, &sg.title, x, cy0 + 84.0, w - 60.0, 0xffffffff, Align::Left);
            let a = g.fit(F::Med, 29.0, &sg.artist, w - 60.0);
            g.text(F::Med, 29.0, &a, x, cy0 + 124.0, 0xb3ffffff, Align::Left);
            waveform(g, st, x + w - 46.0, cy0 + 72.0, 26.0, 0xccffffff);
            bar(g, x, cy0 + 168.0, w, 10.0, frac(st), 0x4dffffff, 0xf2ffffff, 0.0);
            hit(Act::Seek, x - 8.0, cy0 + 152.0, w + 16.0, 42.0);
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
            g.marquee(F::Bold, 64.0, &sg.title, x, 380.0, wf - 2.0 * x, 0xffffffff, Align::Left);
            let a = g.fit(F::Semi, 36.0, &sg.artist, wf - 2.0 * x);
            g.text(F::Semi, 36.0, &a, x, 432.0, 0xb3ffffff, Align::Left);
            progress(g, st, x, 500.0, wf - 2.0 * x, 6.0);
            controls(g, st, wf / 2.0, 610.0, 1.0, true);
            route(g, sys, wf / 2.0, 700.0);
        }
        // ---- Classic v2: dark card, artwork left, details right (iOS media card)
        8 => {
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
            hit_c(Act::Route, x + w - 18.0, cy0 + 70.0, 30.0);
            g.marquee(F::Bold, 31.0, &sg.title, x, cy0 + 112.0, w - 10.0, 0xffffffff, Align::Left);
            let sub = if sg.album.is_empty() || sg.album == sg.title { sg.artist.clone() } else { format!("{} — {}", sg.artist, sg.album) };
            let a = g.fit(F::Med, 23.0, &sub, w);
            g.text(F::Med, 23.0, &a, x, cy0 + 146.0, 0xe6ffffff, Align::Left);
            bar(g, x, cy0 + 232.0, w, 5.0, frac(st), 0x40ffffff, 0xd9ffffff, 9.0);
            hit(Act::Seek, x - 8.0, cy0 + 214.0, w + 16.0, 40.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 18.0, &mmss(st.position.min(dur)), x, cy0 + 268.0, 0x8cffffff, Align::Left);
            g.text(F::Med, 18.0, &format!("−{}", mmss(dur - st.position.min(dur))), x + w, cy0 + 268.0, 0x8cffffff, Align::Right);
            badge(g, np, x + w / 2.0, cy0 + 262.0);
            controls(g, st, x + w / 2.0, cy0 + 372.0, 0.85, false);
            let vy = cy0 + 486.0;
            g.glyph("speaker", x + 10.0, vy, 22.0, 0x99ffffff);
            g.glyph("speaker", x + w - 12.0, vy, 28.0, 0x99ffffff);
            bar(g, x + 38.0, vy - 3.0, w - 82.0, 6.0, sys.volume() as f32 / 20.0, 0x40ffffff, 0xd9ffffff, 15.0);
            hit(Act::Volume, x, vy - 22.0, w, 44.0);
            if let Some(nx) = &st.next {
                let s = g.fit(F::Med, 17.0, &format!("Up next: {} — {}", nx.title, nx.artist), w);
                let tw = g.text(F::Med, 17.0, &s, x, cy0 + ch - 36.0, 0x73ffffff, Align::Left);
                hit(Act::Queue, x - 8.0, cy0 + ch - 62.0, tw + 16.0, 38.0);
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
            g.text(F::Semi, 28.0, &format!("{}{}{}", crate::clock(), if ap.is_empty() { "" } else { " " }, ap), 50.0, 54.0, 0xffffffff, Align::Left);
            let (pct, chg) = sys.battery();
            g.battery(wf - 50.0 - 50.0, 44.0, pct, chg, 0xffffffff);
            g.wifi(wf - 50.0 - 82.0, 44.0, sys.wifi(), 0xffffffff);
            // title (with a little format box like the E badge), artist, album
            let x = 466.0;
            let tag = String::new(); // quality is shown in the pill below
            let tag_w = if tag.is_empty() { 0.0 } else { g.fonts.width(F::Bold, 20.0, &tag) + 20.0 };
            let w = g.marquee(F::Bold, 48.0, &sg.title, x, 226.0, wf - 50.0 - x - tag_w - 16.0, 0xffffffff, Align::Left);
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
            // quality pill (same as the other styles), star and •••
            badge_left(g, np, 52.0, 506.0);
            star(g, 829.0, 506.0, 21.0, 0xffffffff, sg.starred);
            hit_c(Act::Star, 829.0, 506.0, 34.0);
            more(g, 939.0, 506.0, 21.0, 0xffffffff);
            hit_c(Act::More, 939.0, 506.0, 34.0);
            // time + progress
            let dur = st.duration.max(1.0);
            g.text(F::Med, 24.0, &mmss(st.position.min(dur)), 52.0, 584.0, 0x99ffffff, Align::Left);
            g.text(F::Med, 24.0, &format!("-{}", mmss(dur - st.position.min(dur))), wf - 52.0, 584.0, 0x99ffffff, Align::Right);
            bar(g, 52.0, 602.0, wf - 104.0, 11.0, frac(st), 0x33ffffff, 0xffd3e2f0, 0.0);
            hit(Act::Seek, 44.0, 588.0, wf - 88.0, 40.0);
            // where it's playing, lyrics, up next
            let (rk, rn) = sys.audio_out();
            g.glyph(if rk == "speaker" { "speaker" } else { rk }, 70.0, 690.0, 34.0, 0xccffffff);
            let r = g.fit(F::Med, 28.0, &rn, 640.0);
            let rw = g.text(F::Med, 28.0, &r, 104.0, 700.0, 0xccffffff, Align::Left);
            hit(Act::Route, 44.0, 668.0, rw + 72.0, 44.0);
            lyrics(g, 829.0, 690.0, 38.0, 0xccffffff);
            hit_c(Act::Lyrics, 829.0, 690.0, 34.0);
            list(g, 939.0, 690.0, 38.0, 0xccffffff);
            hit_c(Act::Queue, 939.0, 690.0, 34.0);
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
            g.marquee(F::Semi, 38.0, &sg.title, tx, cy0 + 120.0, tw, 0xffffffff, Align::Left);
            let a = g.fit(F::Med, 33.0, &sg.artist, tw);
            g.text(F::Med, 33.0, &a, tx, cy0 + 166.0, 0x99ffffff, Align::Left);
            waveform(g, st, cx0 + cw - 124.0, cy0 + 112.0, 44.0, tint(np.art, np.accent));
            let dur = st.duration.max(1.0);
            let py = cy0 + 262.0;
            g.text(F::Med, 25.0, &mmss(st.position.min(dur)), x, py + 9.0, 0x99ffffff, Align::Left);
            g.text(F::Med, 25.0, &format!("−{}", mmss(dur - st.position.min(dur))), cx0 + cw - 60.0, py + 9.0, 0x99ffffff, Align::Right);
            bar(g, x + 80.0, py - 8.0, cw - 120.0 - 180.0, 16.0, frac(st), 0xff2c2c2e, 0xff8e8e93, 0.0);
            hit(Act::Seek, x + 72.0, py - 24.0, cw - 120.0 - 164.0, 48.0);
            hit_c(Act::Lyrics, cx0 + cw - 92.0, cy0 + 112.0, 36.0);
            let cyy = cy0 + 352.0;
            let c = wf / 2.0;
            hit_c(Act::Prev, c - 140.0, cyy, 46.0);
            hit_c(Act::Toggle, c, cyy, 50.0);
            hit_c(Act::Next, c + 140.0, cyy, 46.0);
            hit_c(Act::Route, cx0 + cw - 96.0, cyy, 36.0);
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
            hit_c(Act::Star, cx0 + 72.0, cy0 + 72.0, 34.0);
            hit_c(Act::Route, cx0 + cw - 72.0, cy0 + 72.0, 34.0);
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
            hit_c(Act::Toggle, tx + 38.0, by, 40.0);
            hit_c(Act::Prev, tx + 118.0, by, 31.0);
            hit_c(Act::Next, tx + 186.0, by, 31.0);
            g.circle(tx + 38.0, by, 38.0, 0xff353a46);
            if st.playing { g.pause(tx + 38.0, by, 30.0, 0xffffffff) } else { g.play(tx + 41.0, by, 32.0, 0xffffffff) }
            g.circle(tx + 118.0, by, 29.0, 0xff353a46);
            g.skip(tx + 118.0, by, 24.0, 0xffffffff, false);
            g.circle(tx + 186.0, by, 29.0, 0xff353a46);
            g.skip(tx + 186.0, by, 24.0, 0xffffffff, true);
            let (px, pw, py) = (ax, cw - 88.0, cy0 + ch - 112.0);
            hit(Act::Seek, px - 8.0, py - 14.0, pw + 16.0, 34.0);
            g.pill(px, py, pw, 6.0, 3.0, 0xff2e333d);
            let fw = (pw * frac(st)).max(6.0);
            g.hgradient(px, py, fw, 6.0, 0xff5b6170, 0xffcbb68c);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 21.0, &mmss(st.position.min(dur)), px, py + 52.0, 0x99c8cdd8, Align::Left);
            g.text(F::Med, 21.0, &mmss(dur), px + pw, py + 52.0, 0x99c8cdd8, Align::Right);
            g.glyph("shuffle", wf / 2.0 - 30.0, py + 44.0, 28.0, 0xe6ffffff);
            hit_c(Act::Shuffle, wf / 2.0 - 30.0, py + 44.0, 24.0);
            repeat(g, wf / 2.0 + 30.0, py + 44.0, 28.0, rep_col(st));
            if st.repeat == 2 {
                g.text(F::Bold, 13.0, "1", wf / 2.0 + 30.0, py + 49.0, 0xffffffff, Align::Center);
            }
            hit_c(Act::Repeat, wf / 2.0 + 30.0, py + 44.0, 24.0);
        }
        // ---- Lyrics: SaranPod for Android — art + controls on the left, synced lyrics on the right
        10 => {
            wd::backdrop(g, np.bg, np.accent, 0x40000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (rk, rn) = sys.audio_out();
            g.glyph(if rk == "speaker" { "speaker" } else { rk }, 514.0, 44.0, 26.0, 0xb3ffffff);
            let r = g.fit(F::Semi, 21.0, &rn, 300.0);
            let rw = g.text(F::Semi, 21.0, &r, 536.0, 52.0, 0xb3ffffff, Align::Left);
            hit(Act::Route, 498.0, 26.0, rw + 50.0, 38.0);
            let lx = 236.0;
            let sz = 250.0;
            art(g, np, lx - sz / 2.0, 84.0, sz, 22.0);
            g.marquee(F::Bold, 30.0, &sg.title, lx, 384.0, 2.0 * (lx - 48.0), 0xffffffff, Align::Center);
            let a = g.fit(F::Med, 22.0, &sg.artist, 2.0 * (lx - 48.0));
            g.text(F::Med, 22.0, &a, lx, 416.0, 0xb3ffffff, Align::Center);
            let (px, pw) = (48.0, 2.0 * lx - 96.0);
            bar(g, px, 468.0, pw, 7.0, frac(st), 0x33ffffff, 0xe6ffffff, 0.0);
            hit(Act::Seek, px - 8.0, 452.0, pw + 16.0, 38.0);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 21.0, &mmss(st.position.min(dur)), px, 510.0, 0xb3ffffff, Align::Left);
            g.text(F::Med, 21.0, &format!("-{}", mmss(dur - st.position.min(dur))), px + pw, 510.0, 0xb3ffffff, Align::Right);
            if !np.badge.is_empty() {
                let bw = g.fonts.width(F::Semi, 17.0, &np.badge) + 62.0;
                g.pill(lx - bw / 2.0, 486.0, bw, 32.0, 16.0, 0x26ffffff);
                for k in 0..4 {
                    let bh = [8.0f32, 14.0, 18.0, 11.0][k];
                    g.pill(lx - bw / 2.0 + 16.0 + k as f32 * 6.0, 502.0 - bh / 2.0, 3.0, bh, 1.5, 0xe6ffffff);
                }
                g.text(F::Semi, 17.0, &np.badge, lx - bw / 2.0 + 46.0, 508.0, 0xe6ffffff, Align::Left);
            }
            let cy = 590.0;
            hit_c(Act::Prev, lx - 116.0, cy, 42.0);
            hit_c(Act::Toggle, lx, cy, 50.0);
            hit_c(Act::Next, lx + 116.0, cy, 42.0);
            g.skip(lx - 116.0, cy, 54.0, 0xb3ffffff, false);
            if st.playing { g.pause(lx, cy, 70.0, 0xffffffff) } else { g.play(lx + 5.0, cy, 72.0, 0xffffffff) }
            g.skip(lx + 116.0, cy, 54.0, 0xb3ffffff, true);
            let by = 692.0;
            for (k, act) in [Act::Shuffle, Act::Repeat, Act::Star].iter().enumerate() {
                let bx = lx - 104.0 + k as f32 * 104.0;
                round_btn(g, bx, by, 38.0);
                hit_c(*act, bx, by, 40.0);
                match act {
                    Act::Shuffle => g.glyph("shuffle", bx, by, 32.0, 0xffffffff),
                    Act::Repeat => {
                        repeat(g, bx, by, 32.0, rep_col(st));
                        if st.repeat == 2 {
                            g.text(F::Bold, 13.0, "1", bx, by + 5.0, 0xffffffff, Align::Center);
                        }
                    }
                    _ => g.heart(bx, by, 28.0, if sg.starred { np.accent } else { 0xffffffff }),
                }
            }
            lyrics_column(g, st, 500.0, wf - 48.0);
            hit(Act::Lyrics, 490.0, 260.0, wf - 528.0, 120.0);
        }
        // ---- Square: a square artwork card with a glass name pill, share and heart
        11 => {
            wd::backdrop(g, np.bg, np.accent, 0x26000000);
            wd::status(g, sys, 48.0, wf - 48.0);
            let s = 600.0f32;
            let (x, y) = (wf / 2.0 - s / 2.0, 104.0);
            g.shadow(x - 22.0, y - 22.0, s + 44.0, s + 44.0, 80.0, 3.0);
            g.pill(x - 22.0, y - 22.0, s + 44.0, s + 44.0, 80.0, 0x80181818);
            match np.art {
                Some(img) => g.image(img, x, y, s, s, 58.0, 1.0),
                None => g.pill(x, y, s, s, 58.0, 0xff2c2c30),
            }
            g.vgradient(x, y + s * 0.55, s, s * 0.45 - 30.0, 0x00000000, 0x8c000000);
            g.pill(x, y + s - 60.0, s, 60.0, 58.0, 0x00000000);
            // name pill: little round art, artist + album
            let pw = 340.0;
            g.glass(x + 22.0, y + 22.0, pw, 84.0, 42.0);
            g.pill(x + 22.0, y + 22.0, pw, 84.0, 42.0, 0x4d000000);
            if let Some(img) = np.art {
                g.image(img, x + 32.0, y + 32.0, 64.0, 64.0, 32.0, 1.0);
            }
            g.marquee(F::Bold, 25.0, &sg.title, x + 110.0, y + 60.0, pw - 110.0, 0xffffffff, Align::Left);
            let al = g.fit(F::Med, 20.0, &sg.artist, pw - 110.0);
            g.text(F::Med, 20.0, &al, x + 110.0, y + 88.0, 0xccffffff, Align::Left);
            let (c1, c2, cy) = (x + s - 180.0, x + s - 74.0, y + 64.0);
            g.glass(c1 - 42.0, cy - 42.0, 84.0, 84.0, 42.0);
            g.pill(c1 - 42.0, cy - 42.0, 84.0, 84.0, 42.0, 0x4d000000);
            share(g, c1, cy, 36.0, 0xffffffff);
            hit_c(Act::More, c1, cy, 44.0);
            g.glass(c2 - 42.0, cy - 42.0, 84.0, 84.0, 42.0);
            g.pill(c2 - 42.0, cy - 42.0, 84.0, 84.0, 42.0, 0x4d000000);
            g.heart(c2, cy, 32.0, if sg.starred { np.accent } else { 0xffffffff });
            hit_c(Act::Star, c2, cy, 44.0);
            // time + bar + controls
            let dur = st.duration.max(1.0);
            let (bx, bw) = (x + 40.0, s - 80.0);
            g.text(F::Semi, 24.0, &mmss(st.position.min(dur)), bx, y + s - 168.0, 0xffffffff, Align::Left);
            g.text(F::Semi, 24.0, &format!("-{}", mmss(dur - st.position.min(dur))), bx + bw, y + s - 168.0, 0xffffffff, Align::Right);
            bar(g, bx, y + s - 146.0, bw, 6.0, frac(st), 0x4dffffff, 0xffffffff, 0.0);
            hit(Act::Seek, bx - 8.0, y + s - 164.0, bw + 16.0, 40.0);
            let ccy = y + s - 72.0;
            let c = wf / 2.0;
            for (dx, r) in [(-112.0f32, 40.0f32), (0.0, 46.0), (112.0, 40.0)] {
                g.glass(c + dx - r, ccy - r, r * 2.0, r * 2.0, r);
                g.pill(c + dx - r, ccy - r, r * 2.0, r * 2.0, r, 0x4d000000);
            }
            hit_c(Act::Prev, c - 112.0, ccy, 42.0);
            hit_c(Act::Toggle, c, ccy, 48.0);
            hit_c(Act::Next, c + 112.0, ccy, 42.0);
            g.rect(c - 112.0 - 15.0, ccy - 13.0, 4.0, 26.0, 0xffffffff);
            g.polygon(&[(c - 112.0 + 14.0, ccy - 14.0), (c - 112.0 + 14.0, ccy + 14.0), (c - 112.0 - 9.0, ccy)], 0xffffffff);
            g.rect(c + 112.0 + 11.0, ccy - 13.0, 4.0, 26.0, 0xffffffff);
            g.polygon(&[(c + 112.0 - 14.0, ccy - 14.0), (c + 112.0 - 14.0, ccy + 14.0), (c + 112.0 + 9.0, ccy)], 0xffffffff);
            if st.playing { g.pause(c, ccy, 34.0, 0xffffffff) } else { g.play(c + 3.0, ccy, 36.0, 0xffffffff) }
        }
        // ---- Classic: the original — big art on the left, details on the right
        0 => {
            wd::backdrop(g, np.bg, np.accent, 0);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (m, asz) = (48.0f32, 456.0f32);
            let size = asz * if st.playing { 1.0 } else { 0.9 };
            let (acx, acy) = (m + asz / 2.0, 392.0);
            art(g, np, acx - size / 2.0, acy - size / 2.0, size, 30.0);
            let x = m + asz + 56.0;
            let w = wf - m - x;
            g.marquee(F::Bold, 36.0, &sg.title, x, 236.0, w - 50.0, 0xffffffff, Align::Left);
            g.heart(wf - m - 14.0, 224.0, 26.0, if sg.starred { np.accent } else { 0x4dffffff });
            hit_c(Act::Star, wf - m - 14.0, 224.0, 28.0);
            let a = g.fit(F::Semi, 27.0, &sg.artist, w);
            g.text(F::Semi, 27.0, &a, x, 276.0, 0xb3ffffff, Align::Left);
            if !sg.album.is_empty() && sg.album != sg.artist && sg.album != sg.title {
                let al = g.fit(F::Med, 22.0, &sg.album, w);
                g.text(F::Med, 22.0, &al, x, 310.0, 0x80ffffff, Align::Left);
            }
            progress(g, st, x, 388.0, w, 8.0);
            badge(g, np, x + w / 2.0, 444.0);
            controls(g, st, x + w / 2.0, 520.0, 1.0, false);
            volume(g, sys, x, 600.0, w);
            route(g, sys, x + w / 2.0, 652.0);
            if let Some(nx) = &st.next {
                let s = g.fit(F::Med, 19.0, &format!("Up next: {} — {}", nx.title, nx.artist), w);
                let tw = g.text(F::Med, 19.0, &s, x, 708.0, 0x80ffffff, Align::Left);
                hit(Act::Queue, x - 8.0, 684.0, tw + 16.0, 36.0);
            }
            g.text(F::Med, 17.0, &format!("{} of {}", st.index + 1, st.count), acx, 698.0, 0x80ffffff, Align::Center);
        }
        // ---- Classic v3: the original Glass — the iOS 27 Control Centre media card
        9 => {
            wd::backdrop(g, np.bg, np.accent, 0);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cw, ch) = (540.0f32, 664.0f32);
            let (cx0, cy0) = (wf / 2.0 - cw / 2.0, 80.0);
            g.glass(cx0, cy0, cw, ch, 48.0);
            let asz = 290.0;
            art(g, np, wf / 2.0 - asz / 2.0, cy0 + 30.0, asz, 24.0);
            let (x, w) = (cx0 + 40.0, cw - 80.0);
            g.marquee(F::Bold, 30.0, &sg.title, x, cy0 + 370.0, w - 90.0, 0xffffffff, Align::Left);
            g.heart(x + w - 62.0, cy0 + 360.0, 24.0, if sg.starred { np.accent } else { 0x66ffffff });
            hit_c(Act::Star, x + w - 62.0, cy0 + 360.0, 24.0);
            g.text(F::Bold, 22.0, "•••", x + w, cy0 + 364.0, 0x99ffffff, Align::Right);
            hit_c(Act::More, x + w - 16.0, cy0 + 358.0, 24.0);
            let a = g.fit(F::Semi, 23.0, &sg.artist, w);
            g.text(F::Semi, 23.0, &a, x, cy0 + 402.0, 0xb3ffffff, Align::Left);
            progress(g, st, x, cy0 + 430.0, w, 8.0);
            controls(g, st, wf / 2.0, cy0 + 520.0, 0.85, false);
            volume(g, sys, x, cy0 + 584.0, w);
            route(g, sys, wf / 2.0, cy0 + 628.0);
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
            g.marquee(F::Bold, 34.0, &sg.title, x, py0 + 74.0, w, 0xffffffff, Align::Left);
            let a = g.fit(F::Bold, 24.0, &sg.artist, w);
            g.text(F::Bold, 24.0, &a, x, py0 + 112.0, 0xff8c8c8c, Align::Left);
            hit(Act::Star, x, py0 + 130.0, 190.0, 40.0);
            for k in 0..5 {
                let on = sg.starred;
                star(g, x + 16.0 + k as f32 * 36.0, py0 + 150.0, 14.0, if on { 0xffffc93c } else { 0x55ffffff }, true);
            }
            let vy = py0 + 220.0;
            g.glyph("speaker", x + 12.0, vy, 24.0, 0xffcfcfcf);
            g.glyph("speaker", x + w - 12.0, vy, 30.0, 0xffcfcfcf);
            let (vl, vw) = (x + 40.0, w - 84.0);
            hit(Act::Volume, x, vy - 22.0, w, 44.0);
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
            hit_c(Act::Prev, px0 + 62.0, cy, 30.0);
            hit_c(Act::Toggle, px0 + 126.0, cy, 30.0);
            hit_c(Act::Next, px0 + 190.0, cy, 30.0);
            g.skip(px0 + 62.0, cy, 34.0, 0xffe6e6e6, false);
            if st.playing { g.pause(px0 + 126.0, cy, 36.0, 0xffe6e6e6) } else { g.play(px0 + 129.0, cy, 38.0, 0xffe6e6e6) }
            g.skip(px0 + 190.0, cy, 34.0, 0xffe6e6e6, true);
            g.rect(px0 + 240.0, by + 12.0, 1.0, ph - top - 24.0, 0xff0a0a0a);
            g.rect(px0 + 241.0, by + 12.0, 1.0, ph - top - 24.0, 0x22ffffff);
            let dur = st.duration.max(1.0);
            g.text(F::Med, 22.0, &mmss(st.position.min(dur)), px0 + 270.0, cy + 8.0, 0xffcfcfcf, Align::Left);
            g.text(F::Med, 22.0, &mmss(dur), px0 + pw - 30.0, cy + 8.0, 0xffcfcfcf, Align::Right);
            let (bl, bw) = (px0 + 340.0, pw - 30.0 - 80.0 - 340.0);
            hit(Act::Seek, bl - 8.0, cy - 20.0, bw + 16.0, 40.0);
            g.pill(bl, cy - 6.0, bw, 12.0, 6.0, 0xff0d0d0d);
            let bf = (bw * frac(st)).max(12.0);
            g.vgradient(bl + 1.0, cy - 5.0, bf - 2.0, 10.0, 0xff6cc0ff, 0xff1d6fcf);
        }
    }
}

// ======================================================================== controls
// Shared by SaranPod Music and the theme: D-pad focus over the pressable parts of every
// style, and the sheets they open (lyrics, Up Next, the ••• menu).

const B_B: u8 = 0;
const B_A: u8 = 1;
const B_Y: u8 = 2;
const B_X: u8 = 3;
const B_L1: u8 = 4;
const B_R1: u8 = 5;
const B_SELECT: u8 = 6;
const B_START: u8 = 7;
const B_MENU: u8 = 8;

/// What the app should do after a button.
#[derive(PartialEq, Debug)]
pub enum Out {
    Used,
    /// leave Now Playing
    Back,
    /// show audio output settings (theme: Control Centre)
    Route,
    /// switch to the next style
    NextStyle,
}

#[derive(PartialEq, Clone, Copy)]
enum Sheet {
    None,
    Lyrics,
    Queue,
    More,
}

type Lyr = Option<(String, bool, Vec<(i64, String)>)>; // song id, synced, lines

// Lyrics are shared by the Lyrics style and the lyrics sheet.
static LYR: std::sync::Mutex<Lyr> = std::sync::Mutex::new(None);
static LYR_REQ: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static LYR_LOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the Lyrics style is scrolling: draw every frame
static LYR_ANIM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lyrics for this song, fetching them in the background the first time.
fn lyrics_for(sg: &crate::ipc::Song) -> Lyr {
    use std::sync::atomic::Ordering::Relaxed;
    let have = LYR.lock().unwrap().clone().filter(|l| l.0 == sg.id);
    if have.is_some() {
        return have;
    }
    let mut req = LYR_REQ.lock().unwrap();
    if *req != sg.id {
        *req = sg.id.clone();
        LYR_LOADING.store(true, Relaxed);
        let sg = sg.clone();
        std::thread::spawn(move || {
            let v = crate::ipc::request_wait(&serde_json::json!({"cmd": "lyrics", "id": sg.id, "artist": sg.artist, "title": sg.title}), 20_000);
            let ok = v.is_some();
            let v = v.unwrap_or_default();
            let lines: Vec<(i64, String)> = v["lines"].as_array().map(|a| a.iter().map(|l| (l[0].as_i64().unwrap_or(-1), l[1].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
            *LYR.lock().unwrap() = Some((sg.id.clone(), v["synced"].as_bool().unwrap_or(false), lines));
            if !ok {
                LYR_REQ.lock().unwrap().clear(); // try again later
            }
            LYR_LOADING.store(false, Relaxed);
        });
    }
    None
}

pub struct NpUi {
    sel: Option<usize>,
    targets: Vec<Target>,
    sheet: Sheet,
    osel: usize,
    queue: Vec<crate::ipc::Song>,
    toast: Option<(String, std::time::Instant)>,
}

impl Default for NpUi {
    fn default() -> Self {
        Self::new()
    }
}

const MORE: [&str; 6] = ["Favourite", "Lyrics", "Up Next", "Shuffle Up Next", "Repeat", "Change style"];

impl NpUi {
    pub fn new() -> NpUi {
        NpUi { sel: None, targets: vec![], sheet: Sheet::None, osel: 0, queue: vec![], toast: None }
    }

    /// Leaving Now Playing: forget the focus and close sheets.
    pub fn reset(&mut self) {
        self.sel = None;
        self.sheet = Sheet::None;
    }

    /// True while something moves on screen (toast / loading lyrics), so the app keeps drawing.
    pub fn busy(&self) -> bool {
        LYR_LOADING.load(std::sync::atomic::Ordering::Relaxed) || LYR_ANIM.load(std::sync::atomic::Ordering::Relaxed) || self.toast.as_ref().map(|t| t.1.elapsed().as_millis() < 1800).unwrap_or(false) || self.sheet == Sheet::Lyrics
    }

    fn say(&mut self, s: &str) {
        self.toast = Some((s.to_string(), std::time::Instant::now()));
    }

    pub fn draw(&mut self, g: &mut Gfx, sys: &Sys, style: usize, np: &Np) {
        self.targets = draw(g, sys, style, np);
        if let Some(i) = self.sel {
            if i >= self.targets.len() {
                self.sel = None;
            }
        }
        if self.sheet == Sheet::None {
            if let Some(t) = self.sel.and_then(|i| self.targets.get(i)).copied() {
                g.focus(t.x, t.y, t.w, t.h, (t.h / 2.0).min(26.0));
            }
        }
        match self.sheet {
            Sheet::None => {}
            Sheet::Lyrics => self.draw_lyrics(g, np),
            Sheet::Queue => self.draw_queue(g, np),
            Sheet::More => self.draw_more(g, np),
        }
        if let Some((t, at)) = self.toast.clone() {
            if at.elapsed().as_millis() < 1800 {
                wd::toast(g, &t);
            } else {
                self.toast = None;
            }
        }
    }

    pub fn hat(&mut self, dx: i32, dy: i32, sys: &Sys, st: &State) {
        if self.sheet != Sheet::None {
            let n = match self.sheet {
                Sheet::Queue => self.queue.len(),
                Sheet::More => MORE.len(),
                _ => self.lyr_lines(),
            };
            if dy != 0 && n > 0 {
                self.osel = (self.osel as i32 + dy).clamp(0, n as i32 - 1) as usize;
            }
            if self.sheet == Sheet::Lyrics && dx != 0 {
                crate::ipc::request(&serde_json::json!({"cmd": "seek_by", "d": dx as f32 * 10.0}));
            }
            return;
        }
        let Some(i) = self.sel else {
            // first press: focus play/pause (or whatever is nearest the bottom middle)
            self.sel = self.targets.iter().position(|t| t.act == Act::Toggle).or_else(|| {
                self.targets.iter().enumerate().min_by_key(|(_, t)| ((t.x + t.w / 2.0 - W as f32 / 2.0).abs() + (H as f32 - t.y) * 0.5) as i32).map(|(k, _)| k)
            });
            return;
        };
        let cur = self.targets[i];
        if dx != 0 && dy == 0 {
            match cur.act {
                Act::Volume => {
                    sys.set_volume(sys.volume() + dx);
                    return;
                }
                Act::Seek => {
                    let _ = st;
                    crate::ipc::request(&serde_json::json!({"cmd": "seek_by", "d": dx as f32 * 10.0}));
                    return;
                }
                _ => {}
            }
        }
        // geometric move: nearest target in that direction, preferring ones in line
        let (cx, cy) = (cur.x + cur.w / 2.0, cur.y + cur.h / 2.0);
        let mut best: Option<(f32, usize)> = None;
        for (k, t) in self.targets.iter().enumerate() {
            if k == i {
                continue;
            }
            let (tx, ty) = (t.x + t.w / 2.0, t.y + t.h / 2.0);
            let (along, across) = if dx != 0 { ((tx - cx) * dx as f32, (ty - cy).abs()) } else { ((ty - cy) * dy as f32, (tx - cx).abs()) };
            if along <= 4.0 {
                continue;
            }
            let overlap = if dx != 0 { t.y < cur.y + cur.h && cur.y < t.y + t.h } else { t.x < cur.x + cur.w && cur.x < t.x + t.w };
            let score = along + across * if overlap { 0.3 } else { 2.0 };
            if best.map(|b| score < b.0).unwrap_or(true) {
                best = Some((score, k));
            }
        }
        if let Some((_, k)) = best {
            self.sel = Some(k);
        }
    }

    pub fn button(&mut self, b: u8, sys: &Sys, st: &State) -> Out {
        if self.sheet != Sheet::None {
            match b {
                B_B | B_MENU => self.sheet = Sheet::None,
                B_A => match self.sheet {
                    Sheet::Queue => {
                        if self.osel < self.queue.len() {
                            crate::ipc::request(&serde_json::json!({"cmd": "jump", "index": self.osel}));
                            self.sheet = Sheet::None;
                        }
                    }
                    Sheet::More => {
                        self.sheet = Sheet::None;
                        return match self.osel {
                            0 => self.act(Act::Star, sys, st),
                            1 => self.act(Act::Lyrics, sys, st),
                            2 => self.act(Act::Queue, sys, st),
                            3 => self.act(Act::Shuffle, sys, st),
                            4 => self.act(Act::Repeat, sys, st),
                            _ => Out::NextStyle,
                        };
                    }
                    _ => {
                        crate::ipc::send("toggle");
                    }
                },
                B_START => {
                    crate::ipc::send("toggle");
                }
                _ => {}
            }
            return Out::Used;
        }
        match b {
            B_A => {
                let a = self.sel.and_then(|i| self.targets.get(i)).map(|t| t.act).unwrap_or(Act::Toggle);
                self.act(a, sys, st)
            }
            B_B => {
                if self.sel.is_some() {
                    self.sel = None;
                    Out::Used
                } else {
                    Out::Back
                }
            }
            B_MENU => Out::Back,
            B_START => self.act(Act::Toggle, sys, st),
            B_L1 => self.act(Act::Prev, sys, st),
            B_R1 => self.act(Act::Next, sys, st),
            B_Y => self.act(Act::Star, sys, st),
            B_X => self.act(Act::More, sys, st),
            B_SELECT => Out::NextStyle,
            _ => Out::Used,
        }
    }

    fn act(&mut self, a: Act, sys: &Sys, st: &State) -> Out {
        match a {
            Act::Prev => {
                crate::ipc::send("prev");
            }
            Act::Next => {
                crate::ipc::send("next");
            }
            Act::Toggle => {
                crate::ipc::send("toggle");
            }
            Act::Star => {
                let on = !st.song.as_ref().map(|s| s.starred).unwrap_or(false);
                crate::ipc::send("star");
                self.say(if on { "Added to Favourites" } else { "Removed from Favourites" });
            }
            Act::Shuffle => {
                crate::ipc::send("shuffle_rest");
                self.say("Up Next shuffled");
            }
            Act::Repeat => {
                crate::ipc::send("repeat");
                self.say(["Repeat all", "Repeat this song", "Repeat off"][st.repeat as usize % 3]);
            }
            Act::Volume => self.say(&format!("Volume {}", sys.volume())),
            Act::Seek => {
                crate::ipc::send("toggle");
            }
            Act::Route => return Out::Route,
            Act::More => {
                self.sheet = Sheet::More;
                self.osel = 0;
            }
            Act::Queue => {
                let v = crate::ipc::request(&serde_json::json!({"cmd": "queue"}));
                self.queue = v.as_ref().and_then(|v| v["songs"].as_array()).map(|a| a.iter().map(crate::ipc::Song::from_json).collect()).unwrap_or_default();
                let idx = v.as_ref().and_then(|v| v["index"].as_u64()).unwrap_or(0) as usize;
                self.osel = (idx + 1).min(self.queue.len().saturating_sub(1));
                self.sheet = Sheet::Queue;
            }
            Act::Lyrics => {
                self.sheet = Sheet::Lyrics;
                self.osel = 0;
                if let Some(sg) = &st.song {
                    lyrics_for(sg);
                }
            }
        }
        Out::Used
    }

    fn lyr_lines(&self) -> usize {
        LYR.lock().unwrap().as_ref().map(|l| l.2.len()).unwrap_or(0)
    }

    fn sheet_bg(g: &mut Gfx, np: &Np, title: &str, sub: &str) {
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x59000000);
        if let Some(a) = np.art {
            g.image(a, 48.0, 40.0, 72.0, 72.0, 12.0, 1.0);
        }
        let t = g.fit(F::Bold, 30.0, title, W as f32 - 300.0);
        g.text(F::Bold, 30.0, &t, 140.0, 70.0, 0xffffffff, Align::Left);
        let s = g.fit(F::Med, 22.0, sub, W as f32 - 300.0);
        g.text(F::Med, 22.0, &s, 140.0, 102.0, 0x99ffffff, Align::Left);
    }

    fn draw_lyrics(&mut self, g: &mut Gfx, np: &Np) {
        let st = np.st;
        let (title, artist) = st.song.as_ref().map(|s| (s.title.clone(), s.artist.clone())).unwrap_or_default();
        Self::sheet_bg(g, np, &title, &artist);
        let lyr = st.song.as_ref().and_then(lyrics_for);
        let (wf, hf) = (W as f32, H as f32);
        match lyr {
            None => {
                g.text(F::Semi, 28.0, "Loading lyrics…", wf / 2.0, hf / 2.0, 0x99ffffff, Align::Center);
            }
            Some((_, _, lines)) if lines.is_empty() => {
                g.text(F::Bold, 32.0, "No lyrics for this song", wf / 2.0, hf / 2.0 - 10.0, 0xffffffff, Align::Center);
                g.text(F::Med, 22.0, "Add an .lrc file next to it on the server", wf / 2.0, hf / 2.0 + 30.0, 0x99ffffff, Align::Center);
            }
            Some((_, synced, lines)) => {
                let cur = if synced {
                    let ms = (st.position * 1000.0) as i64;
                    lines.iter().rposition(|l| l.0 >= 0 && l.0 <= ms).unwrap_or(0)
                } else {
                    self.osel.min(lines.len() - 1)
                };
                // current line sits a third of the way down; the rest flow around it
                let mut y = 330.0;
                for (k, (_, text)) in lines.iter().enumerate().skip(cur) {
                    let on = k == cur && synced;
                    let rows = wd::wrap(g, F::Bold, 38.0, if text.is_empty() { "♪" } else { text }, wf - 140.0, 3);
                    for r in &rows {
                        g.text(F::Bold, 38.0, r, 70.0, y, if on { 0xffffffff } else { 0x66ffffff }, Align::Left);
                        y += 48.0;
                    }
                    y += 14.0;
                    if y > hf - 60.0 {
                        break;
                    }
                }
                let mut y = 330.0 - 62.0;
                for (_, text) in lines[..cur].iter().rev() {
                    let r = g.fit(F::Bold, 38.0, if text.is_empty() { "♪" } else { text }, wf - 140.0);
                    if y < 160.0 {
                        break;
                    }
                    g.text(F::Bold, 38.0, &r, 70.0, y, 0x40ffffff, Align::Left);
                    y -= 62.0;
                }
            }
        }
        wd::hints(g, &[("←→", "Seek")], &[("B", "Close")]);
    }

    fn draw_queue(&mut self, g: &mut Gfx, np: &Np) {
        let st = np.st;
        Self::sheet_bg(g, np, "Up Next", &format!("{} songs", self.queue.len()));
        let row = 64.0;
        let top = 140.0;
        let vis = ((H as f32 - top - 70.0) / row) as usize;
        let start = self.osel.saturating_sub(vis / 2).min(self.queue.len().saturating_sub(vis));
        for (k, sg) in self.queue.iter().enumerate().skip(start).take(vis) {
            let y = top + (k - start) as f32 * row;
            if k == self.osel {
                g.pill(40.0, y, W as f32 - 80.0, row - 6.0, 18.0, 0x33ffffff);
            }
            let playing = k == st.index;
            let n = if playing { "▶".to_string() } else { format!("{}", k + 1) };
            g.text(F::Semi, 20.0, &n, 90.0, y + 38.0, if playing { np.accent } else { 0x80ffffff }, Align::Center);
            g.marquee(F::Semi, 25.0, &sg.title, 130.0, y + 39.0, 560.0, 0xffffffff, Align::Left);
            let a = g.fit(F::Med, 21.0, &sg.artist, 260.0);
            g.text(F::Med, 21.0, &a, W as f32 - 64.0, y + 39.0, 0x99ffffff, Align::Right);
        }
        wd::hints(g, &[("A", "Play")], &[("B", "Close")]);
    }

    fn draw_more(&mut self, g: &mut Gfx, np: &Np) {
        let st = np.st;
        let (title, artist) = st.song.as_ref().map(|s| (s.title.clone(), s.artist.clone())).unwrap_or_default();
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x40000000);
        let (w, row) = (480.0f32, 62.0f32);
        let h = 110.0 + row * MORE.len() as f32 + 16.0;
        let (x, y) = (W as f32 / 2.0 - w / 2.0, H as f32 / 2.0 - h / 2.0);
        g.shadow(x, y, w, h, 36.0, 2.5);
        g.glass(x, y, w, h, 36.0);
        g.pill(x, y, w, h, 36.0, 0x40000000);
        if let Some(a) = np.art {
            g.image(a, x + 24.0, y + 22.0, 66.0, 66.0, 12.0, 1.0);
        }
        let t = g.fit(F::Bold, 25.0, &title, w - 140.0);
        g.text(F::Bold, 25.0, &t, x + 108.0, y + 52.0, 0xffffffff, Align::Left);
        let a = g.fit(F::Med, 20.0, &artist, w - 140.0);
        g.text(F::Med, 20.0, &a, x + 108.0, y + 80.0, 0x99ffffff, Align::Left);
        let starred = st.song.as_ref().map(|s| s.starred).unwrap_or(false);
        for (k, label) in MORE.iter().enumerate() {
            let ry = y + 110.0 + k as f32 * row;
            if k == self.osel {
                g.pill(x + 12.0, ry, w - 24.0, row - 4.0, 18.0, 0x33ffffff);
            }
            let text = match k {
                0 if starred => "Remove from Favourites".to_string(),
                0 => "Add to Favourites".to_string(),
                4 => format!("Repeat: {}", ["Off", "All", "This song"][st.repeat as usize % 3]),
                _ => label.to_string(),
            };
            g.text(F::Semi, 24.0, &text, x + 36.0, ry + 38.0, 0xffffffff, Align::Left);
            let gl = ["heart", "now", "playlist", "shuffle", "", "palette"][k];
            if k == 4 {
                repeat(g, x + w - 48.0, ry + 29.0, 28.0, 0xccffffff);
            } else if k == 0 {
                g.heart(x + w - 48.0, ry + 29.0, 24.0, if starred { np.accent } else { 0xccffffff });
            } else {
                g.glyph(gl, x + w - 48.0, ry + 29.0, 28.0, 0xccffffff);
            }
        }
        wd::hints(g, &[("A", "Choose")], &[("B", "Close")]);
    }
}

/// For the PC preview only: pretend these lyrics came from the server.
#[doc(hidden)]
pub fn preview_lyrics(id: &str, lines: Vec<(i64, String)>) {
    *LYR_REQ.lock().unwrap() = id.to_string();
    *LYR.lock().unwrap() = Some((id.to_string(), true, lines));
}
