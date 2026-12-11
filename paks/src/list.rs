//! minui-list: a scrollable list / settings page, drawn as a Saran glass card.
use crate::{Args, K, Ui, hex, title_case, write_out};
use saranpod_ui::gfx::{Align, F, W};
use saranpod_ui::widgets as wd;
use serde_json::{Value, json};
use std::io::Read as _;
use std::time::Duration;

struct It {
    name: String,
    options: Vec<String>,
    sel: usize,
    header: bool,
    unsel: bool,
    disabled: bool,
    can_disable: bool,
    colour: Option<u32>,
    confirm_text: Option<String>,
    show_confirm: bool,
    hide_confirm: bool,
    hide_action: bool,
    hide_cancel: bool,
    raw: Value,
}

impl It {
    fn from_value(v: &Value) -> Option<It> {
        if let Some(s) = v.as_str() {
            return Some(It::plain(s));
        }
        let name = v.get("name")?.as_str()?.to_string();
        let f = v.get("features").cloned().unwrap_or(json!({}));
        let b = |k: &str| f.get(k).and_then(Value::as_bool).unwrap_or(false);
        let options: Vec<String> = v.get("options").and_then(Value::as_array).map(|a| a.iter().map(|o| o.as_str().map(String::from).unwrap_or_else(|| o.to_string())).collect()).unwrap_or_default();
        let sel = v.get("selected").and_then(Value::as_u64).unwrap_or(0) as usize;
        Some(It {
            colour: hex(&name),
            sel: sel.min(options.len().saturating_sub(1)),
            options,
            header: b("is_header"),
            unsel: b("unselectable"),
            disabled: b("disabled"),
            can_disable: b("can_disable"),
            confirm_text: f.get("confirm_text").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from),
            show_confirm: b("show_confirm"),
            hide_confirm: b("hide_confirm"),
            hide_action: b("hide_action"),
            hide_cancel: b("hide_cancel"),
            raw: v.clone(),
            name,
        })
    }
    fn plain(s: &str) -> It {
        It {
            name: s.to_string(),
            options: vec![],
            sel: 0,
            header: false,
            unsel: false,
            disabled: false,
            can_disable: false,
            colour: hex(s),
            confirm_text: None,
            show_confirm: false,
            hide_confirm: false,
            hide_action: false,
            hide_cancel: false,
            raw: Value::String(s.to_string()),
        }
    }
    fn selectable(&self) -> bool {
        !self.header && !self.unsel
    }
    fn to_value(&self) -> Value {
        let mut v = match &self.raw {
            Value::Object(_) => self.raw.clone(),
            _ => json!({ "name": self.name }),
        };
        if !self.options.is_empty() {
            v["selected"] = json!(self.sel);
        }
        if self.can_disable || self.disabled {
            if !v.get("features").map(Value::is_object).unwrap_or(false) {
                v["features"] = json!({});
            }
            v["features"]["disabled"] = json!(self.disabled);
        }
        v
    }
}

pub fn main(a: Args) -> i32 {
    // ---- input
    let mut src = String::new();
    match a.get("file") {
        Some("-") | None => {
            let _ = std::io::stdin().read_to_string(&mut src);
        }
        Some(p) => match std::fs::read_to_string(p) {
            Ok(s) => src = s,
            Err(e) => {
                eprintln!("minui-list: {p}: {e}");
                return 1;
            }
        },
    }
    let key = a.or("item-key", "items").to_string();
    let mut root: Option<Value> = None;
    let mut items: Vec<It> = vec![];
    let mut sel = 0usize;
    let mut alpha = a.flag("alphabetic-scroll");
    let mut wrap = matches!(a.get("scroll-method"), Some("wrap") | Some("pong"));
    if a.or("format", "json") == "text" {
        items = src.lines().filter(|l| !l.trim().is_empty()).map(It::plain).collect();
    } else {
        let v: Value = match serde_json::from_str(&strip_comments(&src)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("minui-list: bad JSON: {e}");
                return 10;
            }
        };
        match &v {
            Value::Array(arr) => items = arr.iter().filter_map(It::from_value).collect(),
            Value::Object(o) => {
                items = o.get(&key).and_then(Value::as_array).map(|arr| arr.iter().filter_map(It::from_value).collect()).unwrap_or_default();
                sel = o.get("selected").and_then(Value::as_u64).unwrap_or(0) as usize;
                alpha |= o.get("alphabetic_scroll").and_then(Value::as_bool).unwrap_or(false);
                if let Some(m) = o.get("scroll_method").and_then(Value::as_str) {
                    wrap = m == "wrap" || m == "pong";
                }
                root = Some(v.clone());
            }
            _ => return 10,
        }
    }
    if alpha {
        items.sort_by_key(|i| i.name.to_lowercase());
    }
    if let Some(s) = a.get("selected").and_then(|s| s.parse().ok()) {
        sel = s;
    }
    if !items.iter().any(It::selectable) {
        eprintln!("minui-list: nothing to select");
        return 1;
    }
    sel = sel.min(items.len() - 1);
    if !items[sel].selectable() {
        sel = items.iter().position(It::selectable).unwrap();
    }
    let start: Vec<(usize, bool)> = items.iter().map(|i| (i.sel, i.disabled)).collect();

    // ---- buttons (action > cancel / confirm > enable)
    let confirm = a.button("confirm-button", Some(K::A));
    let cancel = a.button("cancel-button", Some(K::B));
    let action = a.button("action-button", None);
    let enable = a.button("enable-button", Some(K::Y));
    let confirm_text = title_case(a.or("confirm-text", "SELECT"));
    let cancel_text = title_case(a.or("cancel-text", "BACK"));
    let action_text = title_case(a.or("action-text", "ACTION"));
    let enable_text = |d: bool| if d { "Enable" } else { "Disable" };
    let title = a.or("title", "").to_string();
    let title_align = a.or("title-alignment", "left").to_string();
    let status = !a.flag("hide-hardware-group");
    let always_confirm = a.flag("always-show-confirm");
    let has_options = items.iter().any(|i| !i.options.is_empty());

    let mut ui = Ui::new();
    let mut top = 0usize;
    let mut dirty = true;
    let mut tick = std::time::Instant::now();
    let code = loop {
        if let Some(c) = crate::signalled() {
            break c;
        }
        dirty |= saranpod_ui::gfx::Gfx::shot_pending();
        if dirty || tick.elapsed() > Duration::from_secs(5) {
            tick = std::time::Instant::now();
            let changed = items.iter().zip(&start).any(|(i, s)| (i.sel, i.disabled) != *s);
            let it = &items[sel];
            let show_confirm = !it.hide_confirm && (always_confirm || it.show_confirm || !has_options || changed);
            let mut right = vec![];
            if !it.hide_cancel {
                right.push((cancel.map(K::label).unwrap_or("B").to_string(), cancel_text.clone()));
            }
            if let Some(b) = action.filter(|_| !it.hide_action) {
                right.push((b.label().to_string(), action_text.clone()));
            }
            if let Some(b) = enable.filter(|_| it.can_disable) {
                right.push((b.label().to_string(), enable_text(it.disabled).to_string()));
            }
            if show_confirm {
                right.push((confirm.map(K::label).unwrap_or("A").to_string(), it.confirm_text.clone().map(|s| title_case(&s)).unwrap_or(confirm_text.clone())));
            }
            draw(&mut ui, &items, sel, &mut top, &title, &title_align, status, &right);
            ui.present();
            dirty = false;
        }
        let keys = ui.keys(Duration::from_millis(500));
        let mut done = None;
        for k in keys {
            dirty = true;
            let n = items.len();
            let it = &mut items[sel];
            match k {
                K::Up | K::Down => {
                    let next = if k == K::Up { (0..sel).rev().find(|&j| items[j].selectable()) } else { (sel + 1..n).find(|&j| items[j].selectable()) };
                    sel = match next {
                        Some(j) => j,
                        // held d-pad stops at the ends; a fresh press wraps round (like NextUI)
                        None if wrap || ui.fresh() => if k == K::Up { last_sel(&items) } else { first_sel(&items) },
                        None => sel,
                    };
                }
                K::Left | K::Right if !it.options.is_empty() => {
                    let m = it.options.len();
                    it.sel = if k == K::Left { (it.sel + m - 1) % m } else { (it.sel + 1) % m };
                }
                K::Left | K::Right => {
                    // page up / down
                    let page = 6;
                    let tgt = if k == K::Left { sel.saturating_sub(page) } else { (sel + page).min(n - 1) };
                    let pick = if k == K::Left { (0..=tgt).rev().find(|&j| items[j].selectable()) } else { (tgt..n).find(|&j| items[j].selectable()) };
                    sel = pick.or_else(|| (0..n).find(|&j| items[j].selectable())).unwrap();
                }
                K::L1 | K::R1 if alpha => {
                    let cur = items[sel].name.chars().next().map(|c| c.to_ascii_lowercase()).unwrap_or(' ');
                    let idx: Vec<usize> = (0..n).filter(|&j| items[j].selectable()).collect();
                    let first = |j: usize| items[j].name.chars().next().map(|c| c.to_ascii_lowercase()).unwrap_or(' ');
                    let pick = if k == K::R1 { idx.iter().copied().find(|&j| first(j) > cur).or(idx.first().copied()) } else {
                        let prev = idx.iter().copied().rev().find(|&j| first(j) < cur);
                        prev.map(|p| { let l = first(p); idx.iter().copied().find(|&j| first(j) == l).unwrap_or(p) }).or(idx.last().copied())
                    };
                    if let Some(p) = pick {
                        sel = p;
                    }
                }
                K::Menu => done = Some(3),
                k if Some(k) == action && !it.hide_action => done = Some(4),
                k if Some(k) == cancel && !it.hide_cancel => done = Some(2),
                k if Some(k) == confirm && !it.disabled => done = Some(0),
                k if Some(k) == enable && it.can_disable => it.disabled = !it.disabled,
                _ => {}
            }
        }
        if let Some(c) = done {
            break c;
        }
    };

    // ---- output (the state is written whatever the exit code)
    if a.get("write-value") == Some("state") {
        let list: Vec<Value> = items.iter().map(It::to_value).collect();
        let mut out = root.unwrap_or_else(|| json!({}));
        out[key.as_str()] = Value::Array(list);
        out["selected"] = json!(sel);
        write_out(a.get("write-location"), &serde_json::to_string_pretty(&out).unwrap_or_default());
    } else if code == 0 || code == 4 {
        write_out(a.get("write-location"), &items[sel].name);
    }
    code
}

fn first_sel(items: &[It]) -> usize {
    items.iter().position(It::selectable).unwrap_or(0)
}
fn last_sel(items: &[It]) -> usize {
    items.iter().rposition(It::selectable).unwrap_or(0)
}

/// JSON with // and /* */ comments allowed (outside strings).
fn strip_comments(s: &str) -> String {
    let (mut out, mut it, mut in_str) = (String::with_capacity(s.len()), s.chars().peekable(), false);
    while let Some(c) = it.next() {
        if in_str {
            out.push(c);
            if c == '\\' {
                if let Some(n) = it.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match (c, it.peek()) {
            ('"', _) => {
                in_str = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for n in it.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                it.next();
                let mut prev = ' ';
                for n in it.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

const RH: f32 = 68.0;

fn draw(ui: &mut Ui, items: &[It], sel: usize, top: &mut usize, title: &str, title_align: &str, status: bool, hints: &[(String, String)]) {
    let accent = ui.accent;
    ui.backdrop(status, 0x66000000);
    ui.title(title, title_align);
    let g = &mut ui.g;
    let (cx, cw) = (wd::EDGE, W as f32 - 2.0 * wd::EDGE);
    let cy = if title.is_empty() { 84.0 } else { 164.0 };
    let rows = ((saranpod_ui::gfx::H as f32 - 84.0 - cy - 16.0) / RH).floor() as usize;
    // the glass group is only as tall as its rows, like a Settings group
    let ch = rows.min(items.len()) as f32 * RH + 16.0;
    let n = items.len();
    // keep the selection in view, with a row of context when possible
    if sel < *top + 1 {
        *top = sel.saturating_sub(1);
    }
    if sel + 2 > *top + rows {
        *top = (sel + 2).saturating_sub(rows);
    }
    *top = (*top).min(n.saturating_sub(rows));
    g.glass(cx, cy, cw, ch, wd::RADIUS);
    for (vi, i) in (*top..n.min(*top + rows)).enumerate() {
        let it = &items[i];
        let y = cy + 8.0 + vi as f32 * RH;
        let mid = y + RH / 2.0;
        let on = i == sel;
        if it.header {
            let t = g.fit(F::Semi, 21.0, &it.name.to_uppercase(), cw - 80.0);
            g.text(F::Semi, 21.0, &t, cx + 40.0, mid + 16.0, wd::DIM, Align::Left);
            continue;
        }
        if on {
            g.pill(cx + 12.0, y + 4.0, cw - 24.0, RH - 8.0, (RH - 8.0) / 2.0, 0x2effffff);
        }
        let mut tx = cx + 40.0;
        if let Some(c) = it.colour {
            g.circle(tx + 14.0, mid, 15.0, 0x40ffffff);
            g.circle(tx + 14.0, mid, 13.0, c);
            tx += 44.0;
        }
        let fg = if it.disabled || it.unsel && it.options.is_empty() { wd::DIM } else { wd::FG };
        // right side: the option value
        let mut right_edge = cx + cw - 36.0;
        if it.options.len() == 1 || (it.unsel && !it.options.is_empty()) {
            let v = it.options.get(it.sel).cloned().unwrap_or_default();
            let v = g.fit(F::Med, 26.0, &v, cw * 0.5);
            let w = g.text(F::Med, 26.0, &v, right_edge, mid + 9.0, wd::DIM, Align::Right);
            right_edge -= w + 24.0;
        } else if let Some(on_val) = switch_state(&it.options, it.sel) {
            // two-way options (true/false, on/off, …) are an iOS switch
            let (w, h) = (64.0, 34.0);
            let x = right_edge - w;
            g.pill(x, mid - h / 2.0, w, h, h / 2.0, if on_val { 0xff34c759 } else { 0x47787880 });
            let kx = if on_val { x + w - h / 2.0 } else { x + h / 2.0 };
            g.circle(kx, mid + 1.5, h / 2.0 - 2.0, 0x26000000);
            g.circle(kx, mid, h / 2.0 - 3.0, 0xffffffff);
            right_edge = x - 20.0;
        } else if it.options.len() > 1 {
            let v = g.fit(F::Med, 25.0, &it.options[it.sel], cw * 0.42);
            let tw = g.fonts.width(F::Med, 25.0, &v);
            let w = tw + if on { 84.0 } else { 36.0 };
            let x = right_edge + 12.0 - w;
            g.pill(x, mid - 20.0, w, 40.0, 12.0, if on { 0x40ffffff } else { 0x24ffffff });
            if on {
                g.arrow(x + 22.0, mid, 13.0, accent, "left");
                g.arrow(x + w - 22.0, mid, 13.0, accent, "right");
            }
            g.text(F::Med, 25.0, &v, x + w / 2.0, mid + 9.0, wd::FG, Align::Center);
            right_edge = x - 20.0;
        } else if it.disabled {
            g.text(F::Med, 23.0, "Off", right_edge, mid + 8.0, wd::DIM, Align::Right);
        }
        let label = if it.colour.is_some() { it.name.to_uppercase() } else { it.name.clone() };
        let t = g.fit(F::Semi, 29.0, &label, right_edge - tx);
        g.text(F::Semi, 29.0, &t, tx, mid + 10.0, fg, Align::Left);
        let next_on = i + 1 == sel;
        if !on && !next_on && i + 1 < n && !items[i + 1].header {
            g.rect(cx + 40.0, y + RH - 1.0, cw - 80.0, 1.0, 0x1fffffff);
        }
    }
    if n > rows {
        let tr = ch - 48.0;
        let th = (tr * rows as f32 / n as f32).max(40.0);
        let ty = cy + 24.0 + (tr - th) * (*top as f32 / (n - rows) as f32);
        g.pill(cx + cw - 14.0, ty, 5.0, th, 3.0, 0x66ffffff);
    }
    ui.hints(&[], hints);
}

/// For a yes/no style option list: whether the current choice is the "on" one.
fn switch_state(opts: &[String], sel: usize) -> Option<bool> {
    if opts.len() != 2 {
        return None;
    }
    const ON: [&str; 6] = ["true", "on", "yes", "enabled", "enable", "1"];
    const OFF: [&str; 6] = ["false", "off", "no", "disabled", "disable", "0"];
    let l: Vec<String> = opts.iter().map(|o| o.trim().to_lowercase()).collect();
    let on_i = l.iter().position(|o| ON.contains(&o.as_str()))?;
    let off_i = l.iter().position(|o| OFF.contains(&o.as_str()))?;
    (on_i != off_i).then(|| sel == on_i)
}
