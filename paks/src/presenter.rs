//! minui-presenter: a message (or a picture) on screen, in a Saran glass card.
use crate::{Args, K, Ui, title_case};
use saranpod_ui::gfx::{self, Align, F, H, W};
use saranpod_ui::widgets as wd;
use serde_json::Value;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

struct Slide {
    text: String,
    image: Option<String>,
    align: String,
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push_str("    "),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn main(a: Args) -> i32 {
    let default_align = a.or("message-alignment", "middle").to_string();
    let mut slides = vec![];
    let mut cur = 0usize;
    if let Some(p) = a.get("file") {
        let Ok(src) = std::fs::read_to_string(p) else {
            eprintln!("minui-presenter: can't read {p}");
            return 1;
        };
        let Ok(v) = serde_json::from_str::<Value>(&src) else { return 1 };
        let key = a.or("item-key", "items");
        for it in v.get(key).and_then(Value::as_array).cloned().unwrap_or_default() {
            slides.push(Slide {
                text: unescape(it.get("text").and_then(Value::as_str).unwrap_or("")),
                image: it.get("background_image").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from),
                align: it.get("alignment").and_then(Value::as_str).unwrap_or(&default_align).to_string(),
            });
        }
        cur = v.get("selected").and_then(Value::as_u64).unwrap_or(0) as usize;
    }
    if let Some(m) = a.get("message") {
        slides.insert(0, Slide { text: unescape(m), image: a.get("background-image").map(String::from), align: default_align.clone() });
    }
    if slides.is_empty() {
        eprintln!("minui-presenter: --message or --file is needed");
        return 1;
    }
    cur = cur.min(slides.len() - 1);

    let timeout: i64 = a.get("timeout").and_then(|s| s.parse().ok()).unwrap_or(0);
    let quit_last = a.flag("quit-after-last-item");
    let show_time = a.flag("show-time-left") && timeout > 0;
    let status = a.flag("show-hardware-group");
    // the buttons the pak asked for; B (cancel) always works, the others only when shown
    let btn = |k: &str, d: Option<K>| a.button(k, d);
    let confirm = btn("confirm-button", Some(K::A)).filter(|_| a.flag("confirm-show"));
    let cancel = btn("cancel-button", Some(K::B));
    let action = btn("action-button", None).filter(|_| a.flag("action-show"));
    let inaction = btn("inaction-button", None).filter(|_| a.flag("inaction-show"));
    let mut hints = vec![];
    if let Some(b) = inaction {
        hints.push((b.label().to_string(), title_case(a.or("inaction-text", "OTHER"))));
    }
    if let Some(b) = cancel.filter(|_| a.flag("cancel-show")) {
        hints.push((b.label().to_string(), title_case(a.or("cancel-text", "BACK"))));
    }
    if let Some(b) = action {
        hints.push((b.label().to_string(), title_case(a.or("action-text", "ACTION"))));
    }
    if let Some(b) = confirm {
        hints.push((b.label().to_string(), title_case(a.or("confirm-text", "SELECT"))));
    }

    let mut ui = Ui::new();
    let t0 = Instant::now();
    let mut img: Option<(String, Option<Pixmap>)> = None;
    let mut dirty = true;
    let mut last_draw = Instant::now();
    loop {
        if let Some(c) = crate::signalled() {
            return c;
        }
        dirty |= saranpod_ui::gfx::Gfx::shot_pending();
        if crate::take_usr1() {
            if cur + 1 >= slides.len() && quit_last {
                return 0;
            }
            cur = (cur + 1) % slides.len();
            dirty = true;
        }
        if timeout > 0 && t0.elapsed() >= Duration::from_secs(timeout as u64) {
            return 124;
        }
        // a picture is shown as soon as its file exists
        let want = slides[cur].image.clone();
        let have = img.as_ref().map(|(p, px)| (p.clone(), px.is_some()));
        if want.as_deref() != have.as_ref().map(|h| h.0.as_str()) || have.map(|h| !h.1).unwrap_or(false) && last_draw.elapsed() > Duration::from_millis(500) {
            img = want.map(|p| {
                let px = std::fs::read(&p).ok().and_then(|b| gfx::decode(&b, 1024));
                (p, px)
            });
            dirty = true;
        }
        if dirty || last_draw.elapsed() > Duration::from_secs(1) && (show_time || status) {
            draw(&mut ui, &slides, cur, img.as_ref().and_then(|i| i.1.as_ref()), status, &hints, show_time.then(|| timeout - t0.elapsed().as_secs() as i64));
            ui.present();
            dirty = false;
            last_draw = Instant::now();
        }
        for k in ui.keys(Duration::from_millis(250)) {
            if timeout < 0 {
                continue; // a "working…" message: buttons do nothing, the pak closes it
            }
            dirty = true;
            match k {
                K::Left if slides.len() > 1 => cur = (cur + slides.len() - 1) % slides.len(),
                K::Right if slides.len() > 1 => {
                    if cur + 1 >= slides.len() && quit_last {
                        return 0;
                    }
                    cur = (cur + 1) % slides.len();
                }
                k if Some(k) == cancel => return 2,
                k if Some(k) == confirm => return 0,
                k if Some(k) == action => return 4,
                k if Some(k) == inaction => return 5,
                K::Start => return 6,
                _ => {}
            }
        }
    }
}

fn draw(ui: &mut Ui, slides: &[Slide], cur: usize, img: Option<&Pixmap>, status: bool, hints: &[(String, String)], left: Option<i64>) {
    let s = &slides[cur];
    match img {
        Some(p) => {
            // a picture fills the screen (kept in proportion, on black)
            ui.g.fill(0xff000000);
            let k = (W as f32 / p.width() as f32).min(H as f32 / p.height() as f32);
            let (w, h) = (p.width() as f32 * k, p.height() as f32 * k);
            ui.g.image(p, (W as f32 - w) / 2.0, (H as f32 - h) / 2.0, w, h, 0.0, 1.0);
            if status {
                wd::status(&mut ui.g, &ui.sys, 48.0, W as f32 - 48.0);
            }
        }
        None => ui.backdrop(status, 0x66000000),
    }
    let g = &mut ui.g;
    let text = s.text.trim();
    if !text.is_empty() {
        let size = if img.is_some() { 27.0 } else { 34.0 };
        let maxw = 780.0;
        let mut lines = vec![];
        for para in text.split('\n') {
            if para.trim().is_empty() {
                lines.push(String::new());
            } else {
                lines.extend(wd::wrap(g, F::Semi, size, para, maxw, 12));
            }
        }
        let lh = size * 1.32;
        let tw = lines.iter().map(|l| g.fonts.width(F::Semi, size, l)).fold(0.0f32, f32::max);
        let (bw, bh) = ((tw + 88.0).max(260.0), lines.len() as f32 * lh + 60.0);
        let bx = (W as f32 - bw) / 2.0;
        let by = match s.align.as_str() {
            "top" => 96.0,
            "bottom" => H as f32 - 96.0 - bh,
            _ => (H as f32 - bh) / 2.0,
        };
        g.shadow(bx, by, bw, bh, 34.0, 1.2);
        g.glass(bx, by, bw, bh, 34.0);
        for (i, l) in lines.iter().enumerate() {
            g.text(F::Semi, size, l, W as f32 / 2.0, by + 30.0 + i as f32 * lh + size * 0.98, wd::FG, Align::Center);
        }
        if let Some(t) = left {
            g.text(F::Med, 22.0, &format!("{}s", t.max(0)), W as f32 / 2.0, by + bh + 34.0, wd::DIM, Align::Center);
        }
    }
    if slides.len() > 1 {
        let n = slides.len().min(20);
        let x0 = W as f32 / 2.0 - (n as f32 - 1.0) * 9.0;
        for i in 0..n {
            g.circle(x0 + i as f32 * 18.0, H as f32 - 92.0, 4.5, if i == cur.min(19) { 0xffffffff } else { 0x66ffffff });
        }
    }
    ui.hints(&[], hints);
}
