//! Shared SaranPod widgets: status bar, list card, headers, button hints, toast.
use crate::gfx::{Align, F, Gfx, H, W};
use crate::sys::Sys;
use tiny_skia::Pixmap;

pub const ROWS: usize = 7;
pub const EDGE: f32 = 32.0;
pub const RADIUS: f32 = 40.0;
pub const FG: u32 = 0xffffffff;
pub const DIM: u32 = 0x99ffffff;

#[derive(Clone)]
pub enum Icon {
    None,
    Glyph(&'static str),     // accent coloured
    Dim(&'static str),       // grey
    Image(Pixmap, f32),      // image + corner radius
    Placeholder(&'static str, f32),
    Letter(String),
    Playing,
}

#[derive(Clone)]
pub struct Row {
    pub icon: Icon,
    pub title: String,
    pub sub: String,
    pub chevron: bool,
    pub heart: bool,
}

impl Row {
    pub fn new(icon: Icon, title: impl Into<String>) -> Row {
        Row { icon, title: title.into(), sub: String::new(), chevron: false, heart: false }
    }
    pub fn sub(mut self, s: impl Into<String>) -> Row {
        self.sub = s.into();
        self
    }
    pub fn chevron(mut self, on: bool) -> Row {
        self.chevron = on;
        self
    }
    pub fn heart(mut self, on: bool) -> Row {
        self.heart = on;
        self
    }
}

/// Selection + smooth scroll of a list.
#[derive(Clone, Default)]
pub struct ListState {
    pub sel: usize,
    pub scroll: f32, // < 0 = not placed yet
    pub pair: bool,  // first two rows are Play / Shuffle side by side
}

impl ListState {
    pub fn new() -> ListState {
        ListState { sel: 0, scroll: -1.0, pair: false }
    }
    fn vrow(&self, i: usize) -> usize {
        if self.pair { i.saturating_sub(1) } else { i }
    }
    fn vrows(&self, n: usize) -> usize {
        if self.pair { n.saturating_sub(1) } else { n }
    }
    pub fn target(&self, n: usize) -> f32 {
        (self.vrow(self.sel) as f32 - (ROWS / 2) as f32).clamp(0.0, (self.vrows(n) as f32 - ROWS as f32).max(0.0))
    }
    pub fn animating(&self, n: usize) -> bool {
        self.scroll >= 0.0 && (self.scroll - self.target(n)).abs() > 0.01
    }
    /// d = ±1 (row, wraps) or ±ROWS (page, clamps).
    pub fn step(&mut self, n: usize, d: i32) {
        if n == 0 {
            return;
        }
        let n = n as i32;
        let mut s = self.sel as i32;
        if d.abs() == 1 {
            let step = if self.pair && d == 1 && s <= 1 { 2 - s } else if self.pair && d == -1 && s == 2 { -2 } else { d };
            s = (s + step).rem_euclid(n);
        } else {
            s = (s + d).clamp(0, n - 1);
        }
        self.sel = s as usize;
    }
    /// Left / right between Play and Shuffle.
    pub fn side(&mut self, d: i32) -> bool {
        if self.pair && self.sel <= 1 {
            self.sel = if d > 0 { 1 } else { 0 };
            return true;
        }
        false
    }
}

pub fn status(g: &mut Gfx, sys: &Sys, x0: f32, x1: f32) {
    status_bar(g, sys, x0, x1, true)
}

/// The status bar; `time` false leaves the clock out (Home shows a big one instead).
pub fn status_bar(g: &mut Gfx, sys: &Sys, x0: f32, x1: f32, time: bool) {
    // iOS status bar: semibold time on the left; Wi-Fi + battery (with % inside) on the right
    let w = if time { g.text(F::Semi, 29.0, &crate::clock(), x0, 54.0, FG, Align::Left) } else { 0.0 };
    // like iOS: headphones / Bluetooth icon next to the time
    let (kind, name) = sys.audio_out();
    let (pct, chg) = sys.battery();
    let bx = x1 - 56.0;
    g.battery(bx, 44.0, pct, chg, FG);
    g.wifi(bx - 30.0, 44.0, sys.wifi(), FG);
    // Bluetooth on: its symbol next to Wi-Fi
    let mut right = bx - 30.0 - 22.0;
    if saranpod_hw::load().bluetooth {
        g.glyph("bluetooth", right - 8.0, 44.0, 24.0, FG);
        right -= 34.0;
    }
    // the headphones in use, like Boombrick: a pill in the middle with the icon and name
    if kind == "headphones" || kind == "bluetooth" {
        let edge = (x0 + w + 16.0).max(W as f32 - right + 16.0); // clear of the time and the icons
        let max = (W as f32 - 2.0 * edge).max(120.0);
        let t = g.fit(F::Med, 21.0, &name, max - 58.0);
        let pw = g.fonts.width(F::Med, 21.0, &t) + 58.0;
        let px = W as f32 / 2.0 - pw / 2.0;
        g.pill(px, 27.0, pw, 34.0, 17.0, 0x40000000);
        g.glyph(sys.audio_icon(), px + 22.0, 44.0, 22.0, FG);
        g.text(F::Med, 21.0, &t, px + 40.0, 51.5, FG, Align::Left);
    }
}

/// Big title + red breadcrumb, with an optional small cover.
pub fn header(g: &mut Gfx, title: &str, crumb: &str, back: bool, accent: u32, cover: Option<&Pixmap>, count: Option<usize>) {
    let mut hx = 48.0;
    if let Some(img) = cover {
        g.image(img, hx, 72.0, 86.0, 86.0, 14.0, 1.0);
        hx += 106.0;
    }
    let t = g.fit(F::Bold, 46.0, title, W as f32 - 48.0 - hx);
    g.glass_text(F::Bold, 50.0, &t, hx, 126.0, 0xffffffff, Align::Left);
    let c = g.fit(F::Semi, 24.0, crumb, 600.0);
    let w = g.text(if back { F::Semi } else { F::Med }, 24.0, &c, hx, 157.0, if back { accent } else { DIM }, Align::Left);
    if let Some(n) = count {
        g.text(F::Med, 24.0, &format!("   ·   {n} item{}", if n == 1 { "" } else { "s" }), hx + w, 156.0, DIM, Align::Left);
    }
}

/// Album / playlist page: big cover and title on the left. Returns the list card rect.
pub fn collection_panel(g: &mut Gfx, title: &str, back: &str, accent: u32, cover: Option<&Pixmap>, placeholder: &str, count: usize) -> (f32, f32, f32, f32) {
    let (lx, lw, cs) = (EDGE, 330.0f32, 290.0f32);
    let (cx, cy) = (lx + (lw - cs) / 2.0, 84.0);
    g.shadow(cx, cy, cs, cs, 18.0, 1.6);
    match cover {
        Some(img) => g.image(img, cx, cy, cs, cs, 18.0, 1.0),
        None => {
            g.pill(cx, cy, cs, cs, 18.0, 0x26ffffff);
            g.glyph(placeholder, cx + cs / 2.0, cy + cs / 2.0, 90.0, DIM);
        }
    }
    let tx = lx + lw / 2.0;
    let t = g.fit(F::Bold, 31.0, title, lw);
    g.text(F::Bold, 31.0, &t, tx, cy + cs + 46.0, FG, Align::Center);
    let b = g.fit(F::Semi, 24.0, back, lw);
    g.text(F::Semi, 24.0, &b, tx, cy + cs + 80.0, accent, Align::Center);
    g.text(F::Med, 22.0, &format!("{count} song{}", if count == 1 { "" } else { "s" }), tx, cy + cs + 110.0, DIM, Align::Center);
    let top = 92.0;
    (lx + lw + 20.0, top - 8.0, W as f32 - EDGE - (lx + lw + 20.0), ROWS as f32 * 78.0 + 16.0)
}

pub fn card_rect() -> (f32, f32, f32, f32) {
    (EDGE, 172.0 - 8.0, W as f32 - 2.0 * EDGE, ROWS as f32 * 68.0 + 16.0)
}

/// The glass list. `rows` may start with two Play/Shuffle entries when st.pair.
pub fn list(g: &mut Gfx, accent: u32, rows: &[Row], st: &mut ListState, card: (f32, f32, f32, f32), empty: &str) {
    let (cx0, cy0, cw, ch) = card;
    let row_h = (ch - 16.0) / ROWS as f32;
    let top = cy0 + 8.0;
    g.glass(cx0, cy0, cw, ch, RADIUS);
    let n = rows.len();
    if n == 0 {
        let m = g.fit(F::Semi, 28.0, empty, cw - 80.0);
        g.text(F::Semi, 28.0, &m, cx0 + cw / 2.0, cy0 + ch / 2.0 + 10.0, DIM, Align::Center);
        return;
    }
    st.sel = st.sel.min(n - 1);
    let target = st.target(n);
    if st.scroll < 0.0 || (st.scroll - target).abs() <= 0.01 {
        st.scroll = target;
    } else {
        st.scroll += (target - st.scroll) * 0.35;
    }
    let vrows = st.vrows(n);
    let text_x = cx0 + 92.0;
    let text_w = cx0 + cw - 70.0 - text_x;
    let first = st.scroll.floor().max(0.0) as usize;
    let last = (first + ROWS).min(vrows.saturating_sub(1));
    for vr in first..=last {
        let y = top + (vr as f32 - st.scroll) * row_h;
        if y < cy0 - row_h * 0.5 || y + row_h > cy0 + ch + row_h * 0.5 {
            continue;
        }
        let cyr = y + row_h / 2.0;
        if st.pair && vr == 0 {
            let gap = 12.0;
            let bw = (cw - 24.0 - gap) / 2.0;
            for k in 0..2 {
                let bx = cx0 + 12.0 + k as f32 * (bw + gap);
                let on = st.sel == k;
                g.pill(bx, y + 6.0, bw, row_h - 12.0, (row_h - 12.0) / 2.0, if on { accent } else { 0x24ffffff });
                let c = if on { FG } else { accent };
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
        let i = if st.pair { vr + 1 } else { vr };
        let r = &rows[i];
        let sel = i == st.sel;
        if sel {
            g.pill(cx0 + 12.0, y + 4.0, cw - 24.0, row_h - 8.0, (row_h - 8.0) / 2.0, 0x2effffff);
        }
        let ix = cx0 + 50.0;
        let cz = (29.0f32).min(row_h / 2.0 - 6.0);
        match &r.icon {
            Icon::None => {}
            Icon::Glyph(name) => g.glyph(name, ix, cyr, 30.0, accent),
            Icon::Dim(name) => g.glyph(name, ix, cyr, 28.0, DIM),
            Icon::Image(img, rad) => g.image(img, ix - cz, cyr - cz, cz * 2.0, cz * 2.0, rad.min(cz), 1.0),
            Icon::Placeholder(name, rad) => {
                g.pill(ix - cz, cyr - cz, cz * 2.0, cz * 2.0, rad.min(cz), 0x26ffffff);
                g.glyph(name, ix, cyr, 26.0, DIM);
            }
            Icon::Letter(s) => {
                g.pill(ix - 24.0, cyr - 24.0, 48.0, 48.0, 14.0, 0x26ffffff);
                g.text(F::Bold, 24.0, s, ix, cyr + 9.0, FG, Align::Center);
            }
            Icon::Playing => g.glyph("now", ix, cyr, 26.0, accent),
        }
        if r.sub.is_empty() {
            let t = g.fit(F::Semi, 32.0, &r.title, text_w);
            g.text(F::Semi, 32.0, &t, text_x, cyr + 11.0, FG, Align::Left);
        } else {
            let t = g.fit(F::Semi, 29.0, &r.title, text_w);
            g.text(F::Semi, 29.0, &t, text_x, cyr - 3.0, FG, Align::Left);
            let s = g.fit(F::Med, 23.0, &r.sub, text_w);
            g.text(F::Med, 23.0, &s, text_x, cyr + 25.0, DIM, Align::Left);
        }
        if r.heart {
            g.heart(cx0 + cw - (if r.chevron { 78.0 } else { 46.0 }), cyr, 20.0, accent);
        }
        if r.chevron {
            g.chevron(cx0 + cw - 46.0, cyr, if sel { FG } else { DIM });
        }
        if !sel && i + 1 != st.sel && i + 1 < n {
            g.rect(text_x, y + row_h - 1.0, cx0 + cw - 40.0 - text_x, 1.0, 0x1fffffff);
        }
    }
    if vrows > ROWS {
        let tr = ch - 48.0;
        let th = (tr * ROWS as f32 / vrows as f32).max(40.0);
        let ty = cy0 + 24.0 + (tr - th) * (st.scroll / (vrows - ROWS) as f32);
        g.pill(cx0 + cw - 14.0, ty, 5.0, th, 3.0, 0x66ffffff);
    }
}

/// Button hints in the bottom corners, like NextUI themes ("POWER Sleep", "A Open").
pub fn hints(g: &mut Gfx, left: &[(&str, &str)], right: &[(&str, &str)]) {
    let y = H as f32 - 44.0;
    let draw = |g: &mut Gfx, items: &[(&str, &str)], mut x: f32, rtl: bool| {
        let items: Vec<_> = if rtl { items.iter().rev().collect() } else { items.iter().collect() };
        for (k, label) in items {
            let kw = g.fonts.width(F::Bold, 17.0, k).max(16.0) + 18.0;
            let lw = g.fonts.width(F::Semi, 21.0, label);
            let w = kw + lw + 22.0;
            let bx = if rtl { x - w } else { x };
            g.pill(bx, y - 18.0, w, 36.0, 18.0, 0x66000000);
            g.pill(bx + 5.0, y - 13.0, kw, 26.0, 13.0, 0xe6ffffff);
            // arrows and other symbols: the bold face lacks them
            let kf = if k.is_ascii() { F::Bold } else { F::Semi };
            g.text(kf, 17.0, k, bx + 5.0 + kw / 2.0, y + 6.0, 0xff111114, Align::Center);
            g.text(F::Semi, 21.0, label, bx + kw + 13.0, y + 7.5, FG, Align::Left);
            x = if rtl { bx - 10.0 } else { bx + w + 10.0 };
        }
    };
    draw(g, left, EDGE, false);
    draw(g, right, W as f32 - EDGE, true);
}

pub fn toast(g: &mut Gfx, s: &str) {
    let w = g.fonts.width(F::Semi, 22.0, s) + 48.0;
    g.glass(W as f32 / 2.0 - w / 2.0, 70.0, w, 52.0, 26.0);
    g.text(F::Semi, 25.0, s, W as f32 / 2.0, 104.0, FG, Align::Center);
}

/// Wallpaper backdrop, or SaranPod's dark glow when there is none.
pub fn backdrop(g: &mut Gfx, img: Option<&Pixmap>, accent: u32, shade: u32) {
    // Noir: always plain black, whatever the wallpaper
    let img = img.filter(|_| !crate::gfx::noir());
    match img {
        Some(b) => {
            g.image(b, 0.0, 0.0, W as f32, H as f32, 0.0, 1.0);
            if shade >> 24 != 0 {
                g.rect(0.0, 0.0, W as f32, H as f32, shade);
            }
        }
        None if crate::gfx::noir() => g.fill(0xff000000),
        None => {
            g.fill(0xff101014);
            for i in 0..12 {
                g.circle(820.0, 120.0, 520.0 - i as f32 * 36.0, (accent & 0x00ffffff) | 0x06000000);
            }
        }
    }
}

/// Word-wrap `text` to `width`, at most `max` lines (the last one ends in … if cut).
pub fn wrap(g: &mut Gfx, f: F, size: f32, text: &str, width: f32, max: usize) -> Vec<String> {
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
