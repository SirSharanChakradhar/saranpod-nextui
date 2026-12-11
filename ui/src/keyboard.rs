//! Saran's on-screen keyboard: any screen that needs text opens one, moves over the keys
//! with the D-pad and types with A. The caller maps buttons to the calls below:
//! A `press`, B `backspace`, X `space`, Y `shift`, L1/R1 `left`/`right`, START `done`, MENU cancel.
use crate::gfx::{Align, Gfx, F, H, W};

const ROWS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,.-"];
/// The emoji page: one code point each, so every key is a single char.
const EMOJI: [&str; 4] = ["😀😂😍😎🥳😭😡👍🙏👋", "❤🔥✨⭐🎵🎧🎶🎸🎮📚", "☀🌙☁🌧🌈🌸🌴🐶🐱🦁", "☕🍕🍔🍰🏠🚗✈🚀⚽💡"];
// the bottom row: (label, width in keys)
const BOTTOM: [(&str, usize); 7] = [("shift", 1), ("emoji", 1), ("left", 1), ("space", 3), ("right", 1), ("delete", 1), ("Done", 2)];

pub enum Kb {
    Typing,
    Done(String),
}

pub struct Keyboard {
    pub title: String,
    pub text: String,
    row: usize,
    col: usize,
    shift: bool,
    emoji: bool, // the emoji page instead of letters
    cur: usize,  // the caret, in chars from the start
    max: usize,
}

impl Keyboard {
    pub fn new(title: &str, text: &str, max: usize) -> Keyboard {
        Keyboard { title: title.into(), text: text.into(), row: 1, col: 0, shift: text.is_empty(), emoji: false, cur: text.chars().count(), max }
    }

    pub fn hat(&mut self, dx: i32, dy: i32) {
        let rows = ROWS.len() + 1;
        if dy != 0 {
            // keep roughly the same place across the wide bottom keys
            let x = self.x_of();
            self.row = (self.row as i32 + dy).rem_euclid(rows as i32) as usize;
            self.col = self.col_at(x);
        }
        if dx != 0 {
            let n = if self.row < ROWS.len() { 10 } else { BOTTOM.len() };
            self.col = (self.col as i32 + dx).rem_euclid(n as i32) as usize;
        }
    }

    fn rows(&self) -> [&'static str; 4] {
        if self.emoji { EMOJI } else { ROWS }
    }

    /// The key's left edge, in key units.
    fn x_of(&self) -> usize {
        if self.row < ROWS.len() { self.col } else { BOTTOM[..self.col].iter().map(|b| b.1).sum() }
    }
    fn col_at(&self, x: usize) -> usize {
        if self.row < ROWS.len() {
            return x.min(9);
        }
        let mut at = 0;
        for (i, b) in BOTTOM.iter().enumerate() {
            if x < at + b.1 {
                return i;
            }
            at += b.1;
        }
        BOTTOM.len() - 1
    }

    /// Byte offset of char `i`.
    fn at(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map(|(b, _)| b).unwrap_or(self.text.len())
    }

    fn put(&mut self, c: char) {
        if self.text.chars().count() < self.max {
            let b = self.at(self.cur);
            self.text.insert(b, c);
            self.cur += 1;
        }
    }

    /// Move the caret one place.
    pub fn left(&mut self) {
        self.cur = self.cur.saturating_sub(1);
    }
    pub fn right(&mut self) {
        self.cur = (self.cur + 1).min(self.text.chars().count());
    }

    /// A: type the focused key.
    pub fn press(&mut self) -> Kb {
        if self.row < ROWS.len() {
            let c = self.rows()[self.row].chars().nth(self.col).unwrap_or(' ');
            self.put(if self.shift && !self.emoji { c.to_ascii_uppercase() } else { c });
            self.shift = false;
            return Kb::Typing;
        }
        match BOTTOM[self.col].0 {
            "shift" => self.shift = !self.shift,
            "emoji" => self.emoji = !self.emoji,
            "space" => self.put(' '),
            "delete" => self.backspace(),
            "left" => self.left(),
            "right" => self.right(),
            _ => return self.done(),
        }
        Kb::Typing
    }
    /// Delete the char before the caret.
    pub fn backspace(&mut self) {
        if self.cur > 0 {
            let b = self.at(self.cur - 1);
            self.text.remove(b);
            self.cur -= 1;
        }
    }
    pub fn space(&mut self) {
        self.put(' ');
    }
    pub fn shift(&mut self) {
        self.shift = !self.shift;
    }
    pub fn done(&self) -> Kb {
        Kb::Done(self.text.trim().to_string())
    }

    pub fn draw(&self, g: &mut Gfx, accent: u32) {
        g.rect(0.0, 0.0, W as f32, H as f32, 0xb3000000);
        let (kw, kh, gap) = (84.0f32, 64.0f32, 8.0f32);
        let pw = 10.0 * kw + 9.0 * gap + 48.0;
        let ph = 5.0 * kh + 4.0 * gap + 170.0;
        let (px, py) = (W as f32 / 2.0 - pw / 2.0, H as f32 - ph - 16.0);
        g.pill(px, py, pw, ph, 36.0, 0xf21c1c1f); // solid, so the screen behind does not show through
        g.pill(px + 1.0, py + 1.0, pw - 2.0, 1.5, 1.0, 0x1fffffff);
        g.text(F::Semi, 22.0, &self.title, px + 30.0, py + 40.0, 0x99ffffff, Align::Left);
        // the text, with a caret
        g.pill(px + 24.0, py + 56.0, pw - 48.0, 64.0, 18.0, 0x26ffffff);
        // scroll from the start just enough that the caret stays in the box
        let room = pw - 110.0;
        let mut start = 0;
        while start < self.cur && g.fonts.width(F::Semi, 32.0, &self.text[self.at(start)..self.at(self.cur)]) > room {
            start += 1;
        }
        let shown = g.fit(F::Semi, 32.0, &self.text[self.at(start)..], room);
        g.text(F::Semi, 32.0, &shown, px + 46.0, py + 100.0, 0xffffffff, Align::Left);
        let cx = g.fonts.width(F::Semi, 32.0, &self.text[self.at(start)..self.at(self.cur)]);
        g.rect(px + 47.0 + cx, py + 70.0, 3.0, 38.0, accent);
        let ky = py + 138.0;
        for (r, keys) in self.rows().iter().enumerate() {
            for (c, ch) in keys.chars().enumerate() {
                let (x, y) = (px + 24.0 + c as f32 * (kw + gap), ky + r as f32 * (kh + gap));
                let on = self.row == r && self.col == c;
                g.pill(x, y, kw, kh, 14.0, if on { 0xffffffff } else { 0x2effffff });
                let s = if self.shift { ch.to_ascii_uppercase() } else { ch }.to_string();
                g.text(F::Semi, 30.0, &s, x + kw / 2.0, y + kh / 2.0 + 11.0, if on { 0xff000000 } else { 0xffffffff }, Align::Center);
            }
        }
        let y = ky + 4.0 * (kh + gap);
        let mut x = px + 24.0;
        for (i, (label, n)) in BOTTOM.iter().enumerate() {
            let w = *n as f32 * kw + (*n as f32 - 1.0) * gap;
            let on = self.row == ROWS.len() && self.col == i;
            let fill = match (on, *label) {
                (true, _) => 0xffffffff,
                (false, "Done") => accent,
                (false, "shift") if self.shift => 0x80ffffff,
                _ => 0x2effffff,
            };
            g.pill(x, y, w, kh, 14.0, fill);
            let fg = if on { 0xff000000 } else { 0xffffffff };
            match *label {
                "shift" => g.glyph("up", x + w / 2.0, y + kh / 2.0, 28.0, fg),
                "left" => { g.text(F::Semi, 26.0, "◀", x + w / 2.0, y + kh / 2.0 + 9.0, fg, Align::Center); }
                "right" => { g.text(F::Semi, 26.0, "▶", x + w / 2.0, y + kh / 2.0 + 9.0, fg, Align::Center); }
                "delete" => {
                    g.glyph("xmark", x + w / 2.0, y + kh / 2.0, 24.0, fg);
                }
                l => {
                    let l = if l == "emoji" { if self.emoji { "ABC" } else { "😀" } } else { l };
                    g.text(F::Semi, 24.0, l, x + w / 2.0, y + kh / 2.0 + 9.0, fg, Align::Center);
                }
            }
            x += w + gap;
        }
        g.text(F::Med, 19.0, "A type   B delete   X space   Y shift   L1/R1 move   START done   MENU cancel", W as f32 / 2.0, py + ph - 14.0, 0x80ffffff, Align::Center);
    }
}
