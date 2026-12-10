//! Now Playing screen, shared by SaranPod Music and the SaranPod theme, in several styles.
//! The chosen style is kept in .userdata/tg5040/SaranPod/style.cfg so both apps agree.
use crate::gfx::{Align, F, Gfx, H, W};
use crate::ipc::State;
use crate::sys::Sys;
use crate::{mmss, widgets as wd};
use tiny_skia::Pixmap;

pub const STYLES: [&str; 4] = ["Classic", "Cover", "Glass", "Minimal"];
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
        // ---- Glass: the iOS 27 Control Centre media card
        2 => {
            wd::backdrop(g, np.bg, np.accent, 0);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (cw, ch) = (540.0f32, 664.0f32);
            let (cx0, cy0) = (wf / 2.0 - cw / 2.0, 80.0);
            g.glass(cx0, cy0, cw, ch, 48.0);
            let asz = 290.0;
            art(g, np, wf / 2.0 - asz / 2.0, cy0 + 30.0, asz, 24.0);
            let (x, w) = (cx0 + 40.0, cw - 80.0);
            let t = g.fit(F::Bold, 30.0, &sg.title, w - 50.0);
            g.text(F::Bold, 30.0, &t, x, cy0 + 370.0, 0xffffffff, Align::Left);
            if sg.starred {
                g.heart(x + w - 12.0, cy0 + 360.0, 24.0, np.accent);
            } else {
                g.text(F::Bold, 22.0, "•••", x + w, cy0 + 364.0, 0x99ffffff, Align::Right);
            }
            let a = g.fit(F::Semi, 23.0, &sg.artist, w);
            g.text(F::Semi, 23.0, &a, x, cy0 + 402.0, 0xb3ffffff, Align::Left);
            progress(g, st, x, cy0 + 430.0, w, 8.0);
            controls(g, st, wf / 2.0, cy0 + 520.0, 0.85, false);
            volume(g, sys, x, cy0 + 584.0, w);
            route(g, sys, wf / 2.0, cy0 + 628.0);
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
        // ---- Classic: big art on the left, details on the right
        _ => {
            wd::backdrop(g, np.bg, np.accent, 0);
            wd::status(g, sys, 48.0, wf - 48.0);
            let (m, asz) = (48.0f32, 456.0f32);
            let size = asz * if st.playing { 1.0 } else { 0.9 };
            let (acx, acy) = (m + asz / 2.0, 392.0);
            art(g, np, acx - size / 2.0, acy - size / 2.0, size, 30.0);
            let x = m + asz + 56.0;
            let w = wf - m - x;
            let t = g.fit(F::Bold, 36.0, &sg.title, w - 40.0);
            g.text(F::Bold, 36.0, &t, x, 236.0, 0xffffffff, Align::Left);
            if sg.starred {
                g.heart(wf - m - 14.0, 224.0, 26.0, np.accent);
            }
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
                g.text(F::Med, 19.0, &s, x, 708.0, 0x80ffffff, Align::Left);
            }
            g.text(F::Med, 17.0, &format!("{} of {}", st.index + 1, st.count), acx, 698.0, 0x80ffffff, Align::Center);
        }
    }
}
