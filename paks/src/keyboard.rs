//! minui-keyboard: type a line of text, on a Saran glass keyboard.
use crate::{Args, K, Ui, write_out};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::widgets as wd;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Ch(char),
    Shift,
    Sym,
    Space,
    Del,
    Done,
}

const LOWER: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm.@_"];
const SYMS: [&str; 4] = ["!@#$%^&*()", "-_=+[]{}\\|", ";:'\",.<>/?", "`~€£¥§°…•¶"];

/// Rows of (key, width in units); a unit is one letter key.
fn layout(shift: bool, sym: bool) -> Vec<Vec<(Key, f32)>> {
    let src = if sym { SYMS } else { LOWER };
    let mut rows: Vec<Vec<(Key, f32)>> = src
        .iter()
        .map(|r| r.chars().map(|c| (Key::Ch(if shift && !sym { c.to_ascii_uppercase() } else { c }), 1.0)).collect())
        .collect();
    rows.push(vec![(Key::Shift, 1.5), (Key::Sym, 1.5), (Key::Space, 4.0), (Key::Del, 1.5), (Key::Done, 1.5)]);
    rows
}

/// Centre x (0..10 units) of key `c` in a row.
fn centre(row: &[(Key, f32)], c: usize) -> f32 {
    let total: f32 = row.iter().map(|k| k.1).sum();
    let off = (10.0 - total) / 2.0;
    off + row[..c].iter().map(|k| k.1).sum::<f32>() + row[c].1 / 2.0
}

pub fn main(a: Args) -> i32 {
    let title = a.or("title", "").to_string();
    let status = a.flag("show-hardware-group");
    let mut text: Vec<char> = a.or("initial-value", "").chars().collect();
    let (mut shift, mut sym) = (false, false);
    let (mut r, mut c) = (1usize, 0usize);
    let mut ui = Ui::new();
    let mut dirty = true;
    loop {
        if let Some(code) = crate::signalled() {
            return code;
        }
        dirty |= saranpod_ui::gfx::Gfx::shot_pending();
        let rows = layout(shift, sym);
        if dirty {
            draw(&mut ui, &title, &text, &rows, r, c, shift, sym, status);
            ui.present();
            dirty = false;
        }
        for k in ui.keys(Duration::from_millis(1000)) {
            dirty = true;
            let rows = layout(shift, sym);
            match k {
                K::Left => c = (c + rows[r].len() - 1) % rows[r].len(),
                K::Right => c = (c + 1) % rows[r].len(),
                K::Up | K::Down => {
                    let x = centre(&rows[r], c);
                    r = if k == K::Up { (r + rows.len() - 1) % rows.len() } else { (r + 1) % rows.len() };
                    c = (0..rows[r].len()).min_by(|&i, &j| (centre(&rows[r], i) - x).abs().total_cmp(&(centre(&rows[r], j) - x).abs())).unwrap_or(0);
                }
                K::A => match rows[r][c].0 {
                    Key::Ch(ch) => {
                        text.push(ch);
                        if shift && !sym {
                            shift = false; // one capital, like a phone
                        }
                    }
                    Key::Shift => shift = !shift,
                    Key::Sym => sym = !sym,
                    Key::Space => text.push(' '),
                    Key::Del => {
                        text.pop();
                    }
                    Key::Done => break_out(&a, &text),
                },
                K::B => {
                    text.pop();
                }
                K::X => text.push(' '),
                K::L1 | K::Select => shift = !shift,
                K::R1 => sym = !sym,
                K::Start => break_out(&a, &text),
                K::Y => return 2,
                K::Menu => return 3,
            }
        }
    }
}

fn break_out(a: &Args, text: &[char]) -> ! {
    let s: String = text.iter().collect();
    write_out(a.get("write-location"), &s);
    std::process::exit(0);
}

fn draw(ui: &mut Ui, title: &str, text: &[char], rows: &[Vec<(Key, f32)>], r: usize, c: usize, shift: bool, sym: bool, status: bool) {
    let accent = ui.accent;
    ui.backdrop(status, 0x66000000);
    ui.title(if title.is_empty() { "Type" } else { title }, "left");
    let g = &mut ui.g;
    // the text field
    let (fx, fy, fw, fh) = (wd::EDGE, 160.0, W as f32 - 2.0 * wd::EDGE, 76.0);
    g.glass(fx, fy, fw, fh, 24.0);
    let s: String = text.iter().collect();
    let mut shown = s.clone();
    while g.fonts.width(F::Semi, 32.0, &shown) > fw - 70.0 && !shown.is_empty() {
        shown.remove(0);
    }
    let tw = g.text(F::Semi, 32.0, &shown, fx + 28.0, fy + fh / 2.0 + 11.0, wd::FG, Align::Left);
    g.rect(fx + 30.0 + tw, fy + 18.0, 3.0, fh - 36.0, accent);

    // the keys
    let (kx, ky, kw) = (wd::EDGE, 258.0, W as f32 - 2.0 * wd::EDGE);
    let kh = H as f32 - 84.0 - ky;
    g.glass(kx, ky, kw, kh, 32.0);
    let unit = (kw - 32.0) / 10.0;
    let rh = (kh - 24.0) / rows.len() as f32;
    for (ri, row) in rows.iter().enumerate() {
        let y = ky + 12.0 + ri as f32 * rh;
        for (ci, (k, w)) in row.iter().enumerate() {
            let cxu = centre(row, ci);
            let (bw, bh) = (w * unit - 10.0, rh - 10.0);
            let bx = kx + 16.0 + cxu * unit - bw / 2.0;
            let on = ri == r && ci == c;
            let special = !matches!(k, Key::Ch(_));
            let active = (*k == Key::Shift && shift) || (*k == Key::Sym && sym);
            let fill = if on {
                accent
            } else if active {
                0x66ffffff
            } else if special {
                0x1affffff
            } else {
                0x2effffff
            };
            g.pill(bx, y + 5.0, bw, bh, 14.0, fill);
            let mid = (bx + bw / 2.0, y + 5.0 + bh / 2.0);
            let label = match k {
                Key::Ch(ch) => ch.to_string(),
                Key::Shift => "shift".into(),
                Key::Sym => if sym { "abc".into() } else { "#+=".into() },
                Key::Space => "space".into(),
                Key::Del => "delete".into(),
                Key::Done => "done".into(),
            };
            let size = if special { 22.0 } else { 30.0 };
            g.text(if special { F::Semi } else { F::Med }, size, &label, mid.0, mid.1 + size * 0.36, wd::FG, Align::Center);
        }
    }
    ui.hints(
        &[("L1".into(), "Shift".into()), ("R1".into(), if sym { "Letters".into() } else { "Symbols".into() })],
        &[("Y".into(), "Cancel".into()), ("B".into(), "Delete".into()), ("A".into(), "Type".into()), ("START".into(), "Done".into())],
    );
}
