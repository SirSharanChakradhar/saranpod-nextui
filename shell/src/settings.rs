//! Settings, in the style of macOS System Settings / iOS 27: a sidebar of categories on the
//! left, and on the right grouped glass panels of rows with switches, sliders and pop-up buttons.
use super::{sysd, App, Theme, B_A, B_B, B_MENU, B_SELECT};
use saranpod_ui::gfx::{self, Align, Gfx, F, H, W};
use saranpod_ui::widgets as wd;

/// (name, glyph, icon colour) — iOS Settings colours.
const CATS: [(&str, &str, u32); 7] = [
    ("Wi-Fi", "wifi", 0xff0a84ff),
    ("Bluetooth", "bluetooth", 0xff0a84ff),
    ("Sound", "speaker", 0xffff375f),
    ("Display", "sun", 0xff5e5ce6),
    ("Appearance", "palette", 0xff48484a),
    ("Battery", "bolt", 0xff30d158),
    ("About", "info", 0xff8e8e93),
];

const ACCENTS: [&str; 2] = ["SaranPod red", "From theme"];

enum Ctl {
    Toggle(bool),
    Slider(i32, i32, i32), // value, min, max
    Popup(usize, Vec<&'static str>),
    Info(String),
}

struct SRow {
    key: &'static str,
    label: String,
    ctl: Ctl,
}

struct Group {
    title: &'static str,
    rows: Vec<SRow>,
}

#[derive(Default)]
pub struct SetUi {
    cat: usize,
    right: bool,         // focus in the right pane
    row: usize,          // focused control (index among controls, not info rows)
    popup: Option<usize>, // open pop-up menu: highlighted option
}

fn row(key: &'static str, label: impl Into<String>, ctl: Ctl) -> SRow {
    SRow { key, label: label.into(), ctl }
}

fn info(label: &str, v: impl Into<String>) -> SRow {
    row("", label, Ctl::Info(v.into()))
}

fn page(app: &App, cat: usize) -> Vec<Group> {
    let st = saranpod_hw::load();
    let (out_kind, out_name) = app.sys.audio_out();
    match CATS[cat].0 {
        "Wi-Fi" => vec![
            Group { title: "", rows: vec![row("wifi", "Wi-Fi", Ctl::Toggle(st.wifi))] },
            Group {
                title: "Network",
                rows: vec![
                    info("Name", if app.stats.ssid.is_empty() { "Not connected".to_string() } else { app.stats.ssid.clone() }),
                    info("IP address", if app.stats.ip.is_empty() { "—".to_string() } else { app.stats.ip.clone() }),
                ],
            },
        ],
        "Bluetooth" => vec![
            Group { title: "", rows: vec![row("bluetooth", "Bluetooth", Ctl::Toggle(st.bluetooth))] },
            Group { title: "My devices", rows: vec![info("Connected", if out_kind == "bluetooth" { out_name.clone() } else { "None".into() })] },
        ],
        "Sound" => vec![
            Group { title: "Output", rows: vec![info("Playing through", out_name.clone())] },
            Group { title: "Volume", rows: vec![row("volume", "Volume", Ctl::Slider(st.volume(), 0, saranpod_hw::VOLUME_MAX))] },
            Group { title: "Side switch", rows: vec![info("Mute switch", if st.mute { "Muted" } else { "Sound on" })] },
        ],
        "Display" => vec![
            Group { title: "Brightness", rows: vec![row("brightness", "Brightness", Ctl::Slider(st.brightness, 0, saranpod_hw::BRIGHTNESS_MAX))] },
            Group {
                title: "Colour",
                rows: vec![
                    row("warmth", "Warmth", Ctl::Slider(st.colortemp, 0, saranpod_hw::COLORTEMP_MAX)),
                    row("contrast", "Contrast", Ctl::Slider(st.contrast, -4, 5)),
                    row("saturation", "Saturation", Ctl::Slider(st.saturation, -5, 5)),
                    row("exposure", "Exposure", Ctl::Slider(st.exposure, -4, 5)),
                ],
            },
        ],
        "Appearance" => {
            let fam = gfx::font_choice();
            let fi = gfx::FONT_FAMILIES.iter().position(|f| f.0 == fam).unwrap_or(0);
            vec![
                Group { title: "Text", rows: vec![row("font", "Font", Ctl::Popup(fi, gfx::FONT_FAMILIES.iter().map(|f| f.1).collect()))] },
                Group {
                    title: "Colour",
                    rows: vec![
                        row("accent", "Accent colour", Ctl::Popup(app.cfg.follow_theme as usize, ACCENTS.to_vec())),
                        row("wallpaper", "Theme wallpaper", Ctl::Toggle(app.cfg.wallpaper)),
                    ],
                },
                Group { title: "Clock", rows: vec![row("clock12", "12-hour clock", Ctl::Toggle(app.cfg.clock12))] },
            ]
        }
        "Battery" => {
            let (b, chg) = app.sys.battery();
            vec![Group { title: "", rows: vec![info("Battery level", format!("{b}%")), info("Power", if chg { "Charging" } else { "On battery" })] }]
        }
        _ => {
            let gb = |f: f64, t: f64| format!("{f:.1} GB free of {t:.0} GB");
            vec![
                Group { title: "", rows: vec![info("Name", "SaranPod"), info("Device", "TrimUI Brick"), info("Software", "SaranPod OS")] },
                Group { title: "Storage", rows: vec![info("Internal", gb(app.stats.int_free, app.stats.int_total)), info("SD card", gb(app.stats.sd_free, app.stats.sd_total))] },
            ]
        }
    }
}

/// The focusable rows (controls) of a page, in order: (group, row).
fn controls(groups: &[Group]) -> Vec<(usize, usize)> {
    let mut v = vec![];
    for (gi, g) in groups.iter().enumerate() {
        for (ri, r) in g.rows.iter().enumerate() {
            if !matches!(r.ctl, Ctl::Info(_)) {
                v.push((gi, ri));
            }
        }
    }
    v
}

fn focused<'a>(groups: &'a [Group], ui: &SetUi) -> Option<&'a SRow> {
    if !ui.right {
        return None;
    }
    controls(groups).get(ui.row).map(|&(g, r)| &groups[g].rows[r])
}

// ---------------------------------------------------------------- changing things

fn toggle(app: &mut App, key: &str) {
    match key {
        "wifi" | "bluetooth" => {
            let st = saranpod_hw::load();
            let on = if key == "wifi" { !st.wifi } else { !st.bluetooth };
            sysd(&[if key == "wifi" { "wifi" } else { "bt" }, if on { "on" } else { "off" }]);
            saranpod_hw::update(|x| if key == "wifi" { x.wifi = on } else { x.bluetooth = on });
        }
        "wallpaper" => {
            app.cfg.wallpaper = !app.cfg.wallpaper;
            app.cfg.save();
        }
        "clock12" => {
            app.cfg.clock12 = !app.cfg.clock12;
            saranpod_ui::set_12h(app.cfg.clock12);
            app.cfg.save();
        }
        _ => {}
    }
}

fn slide(app: &mut App, key: &str, d: i32) {
    match key {
        "brightness" => app.sys.set_brightness(app.sys.brightness() + d),
        "volume" => app.sys.set_volume(app.sys.volume() + d),
        "warmth" => {
            saranpod_hw::update(|s| s.colortemp = (s.colortemp + d * 2).clamp(0, saranpod_hw::COLORTEMP_MAX));
        }
        "contrast" => {
            saranpod_hw::update(|s| s.contrast = (s.contrast + d).clamp(-4, 5));
        }
        "saturation" => {
            saranpod_hw::update(|s| s.saturation = (s.saturation + d).clamp(-5, 5));
        }
        "exposure" => {
            saranpod_hw::update(|s| s.exposure = (s.exposure + d).clamp(-4, 5));
        }
        _ => {}
    }
}

fn choose(app: &mut App, key: &str, i: usize) {
    match key {
        "font" => {
            if let Some(f) = gfx::FONT_FAMILIES.get(i) {
                gfx::set_font_choice(f.0);
                app.font_reload = true;
            }
        }
        "accent" => {
            app.cfg.follow_theme = i == 1;
            app.cfg.save();
            app.theme = Theme::load(app.cfg.follow_theme);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- input

pub fn button(app: &mut App, b: u8) {
    let Some(mut ui) = app.set.take() else { return };
    let groups = page(app, ui.cat);
    let n_ctl = controls(&groups).len();
    // the focused control: (key, is a switch, pop-up's current choice)
    let cur = focused(&groups, &ui).map(|r| (r.key, matches!(r.ctl, Ctl::Toggle(_)), if let Ctl::Popup(i, _) = r.ctl { Some(i) } else { None }));
    let mut close = false;
    match (b, ui.popup) {
        (B_A, Some(sel)) => {
            if let Some((k, ..)) = cur {
                choose(app, k, sel);
            }
            ui.popup = None;
        }
        (B_B, Some(_)) => ui.popup = None,
        (B_A, None) if !ui.right => {
            if n_ctl > 0 {
                ui.right = true;
                ui.row = 0;
            }
        }
        (B_A, None) => match cur {
            Some((k, true, _)) => toggle(app, k),
            Some((_, _, Some(i))) => ui.popup = Some(i),
            _ => {}
        },
        (B_B, None) if ui.right => ui.right = false,
        (B_B, None) | (B_MENU, _) => close = true,
        (B_SELECT, _) => app.cc = Some(0),
        _ => {}
    }
    if !close {
        app.set = Some(ui);
    }
}

pub fn hat(app: &mut App, dx: i32, dy: i32) {
    let Some(mut ui) = app.set.take() else { return };
    let groups = page(app, ui.cat);
    let ctl = controls(&groups);
    if let Some(sel) = ui.popup {
        let n = match focused(&groups, &ui).map(|r| &r.ctl) {
            Some(Ctl::Popup(_, o)) => o.len(),
            _ => 1,
        };
        ui.popup = Some((sel as i32 + dy).clamp(0, n as i32 - 1) as usize);
    } else if !ui.right {
        if dy != 0 {
            ui.cat = (ui.cat as i32 + dy).clamp(0, CATS.len() as i32 - 1) as usize;
        }
        if dx > 0 && !ctl.is_empty() {
            ui.right = true;
            ui.row = 0;
        }
        if dx < 0 {
            return; // ← off the sidebar: back to Home
        }
    } else {
        if dy != 0 {
            ui.row = (ui.row as i32 + dy).clamp(0, ctl.len() as i32 - 1) as usize;
        }
        if dx != 0 {
            match focused(&groups, &ui) {
                Some(SRow { key, ctl: Ctl::Slider(..), .. }) => {
                    let k = *key;
                    slide(app, k, dx);
                }
                _ if dx < 0 => ui.right = false,
                _ => {}
            }
        }
    }
    app.set = Some(ui);
}

// ---------------------------------------------------------------- drawing

const GREEN: u32 = 0xff34c759;

/// Text colour on an accent fill: dark on light colours (like lime), white otherwise.
fn on_accent(c: u32) -> u32 {
    let (r, g, b) = (((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 170.0 {
        0xff1c1c1e
    } else {
        0xffffffff
    }
}

fn squircle(g: &mut Gfx, cx: f32, cy: f32, s: f32, colour: u32, glyph: &str) {
    g.pill(cx - s / 2.0, cy - s / 2.0, s, s, s * 0.27, colour);
    g.glyph(glyph, cx, cy, s * 0.56, 0xffffffff);
}

/// iOS switch: green when on, the white knob slides to the end.
fn switch(g: &mut Gfx, rx: f32, cy: f32, on: bool) {
    let (w, h) = (64.0, 34.0);
    let x = rx - w;
    g.pill(x, cy - h / 2.0, w, h, h / 2.0, if on { GREEN } else { 0x47787880 });
    let kx = if on { x + w - h / 2.0 } else { x + h / 2.0 };
    g.circle(kx, cy + 1.5, h / 2.0 - 2.0, 0x26000000);
    g.circle(kx, cy, h / 2.0 - 3.0, 0xffffffff);
}

fn slider(g: &mut Gfx, x0: f32, x1: f32, cy: f32, v: i32, lo: i32, hi: i32, accent: u32, on: bool) {
    let t = (v - lo) as f32 / (hi - lo).max(1) as f32;
    g.pill(x0, cy - 4.0, x1 - x0, 8.0, 4.0, 0x33ffffff);
    let kx = x0 + (x1 - x0) * t;
    if kx - x0 > 1.0 {
        g.pill(x0, cy - 4.0, kx - x0, 8.0, 4.0, accent);
    }
    g.circle(kx, cy + 1.5, 15.0, 0x33000000);
    g.circle(kx, cy, 14.0, 0xffffffff);
    if on {
        g.circle(kx, cy, 5.0, accent);
    }
}

/// macOS pop-up button: the value with small up/down chevrons. Returns its left edge.
fn popup_button(g: &mut Gfx, rx: f32, cy: f32, text: &str, on: bool, accent: u32) -> f32 {
    let tw = g.fonts.width(F::Med, 23.0, text);
    let w = tw + 64.0;
    let x = rx - w;
    g.pill(x, cy - 19.0, w, 38.0, 11.0, if on { 0x40ffffff } else { 0x24ffffff });
    g.text(F::Med, 23.0, text, x + 16.0, cy + 8.0, 0xffffffff, Align::Left);
    let cx = rx - 22.0;
    g.pill(cx - 13.0, cy - 13.0, 26.0, 26.0, 7.0, accent);
    g.glyph("up", cx, cy - 4.5, 11.0, on_accent(accent));
    g.glyph("down", cx, cy + 4.5, 11.0, on_accent(accent));
    x
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    let Some(ui) = app.set.as_ref() else { return };
    let (cat, right, row, popup) = (ui.cat, ui.right, ui.row, ui.popup);
    let accent = app.theme.accent;
    let wp = if app.cfg.wallpaper { app.theme.wallpaper(None) } else { None };
    wd::backdrop(g, wp.as_ref(), accent, 0x80000000);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);

    // ---- sidebar
    let (sx, sy, sw) = (28.0, 76.0, 296.0);
    let sh = H as f32 - sy - 72.0;
    g.glass(sx, sy, sw, sh, 30.0);
    g.text(F::Bold, 34.0, "Settings", sx + 24.0, sy + 50.0, 0xffffffff, Align::Left);
    let rh = 58.0;
    for (i, (name, glyph, colour)) in CATS.iter().enumerate() {
        let y = sy + 74.0 + i as f32 * rh;
        if i == cat {
            g.pill(sx + 10.0, y + 3.0, sw - 20.0, rh - 6.0, 14.0, if right { 0x26ffffff } else { accent });
        }
        squircle(g, sx + 42.0, y + rh / 2.0, 36.0, *colour, glyph);
        let fg = if i == cat && !right { on_accent(accent) } else { 0xffffffff };
        g.text(F::Semi, 25.0, name, sx + 76.0, y + rh / 2.0 + 9.0, fg, Align::Left);
    }

    // ---- page
    let groups = page(app, cat);
    let ctl = controls(&groups);
    let focus = if right { ctl.get(row).copied() } else { None };
    let (px, pw) = (sx + sw + 24.0, W as f32 - (sx + sw + 24.0) - 28.0);
    let (ptop, pbot) = (sy, sy + sh);
    let rh = 64.0;
    // lay out, then scroll so the focused row stays in view
    let mut y = 52.0;
    let mut pos = vec![]; // (group y, group h, title y)
    for gr in &groups {
        let ty = y;
        if !gr.title.is_empty() {
            y += 32.0;
        }
        let h = gr.rows.len() as f32 * rh;
        pos.push((y, h, ty));
        y += h + 22.0;
    }
    let content_h = y;
    let view_h = pbot - ptop;
    let scroll = match focus {
        Some((gi, ri)) => {
            let fy = pos[gi].0 + ri as f32 * rh;
            (fy - view_h * 0.45).clamp(0.0, (content_h - view_h).max(0.0))
        }
        None => 0.0,
    };
    let oy = ptop - scroll;
    g.text(F::Bold, 40.0, CATS[cat].0, px + 6.0, oy + 34.0, 0xffffffff, Align::Left);
    let mut popup_at = None;
    for (gi, gr) in groups.iter().enumerate() {
        let (gy, gh, ty) = pos[gi];
        let (gy, ty) = (oy + gy, oy + ty);
        if gy > pbot || gy + gh < ptop {
            continue;
        }
        if !gr.title.is_empty() {
            g.text(F::Semi, 20.0, gr.title, px + 18.0, ty + 22.0, 0x99ffffff, Align::Left);
        }
        g.glass(px, gy, pw, gh, 22.0);
        for (ri, r) in gr.rows.iter().enumerate() {
            let ry = gy + ri as f32 * rh;
            let cy = ry + rh / 2.0;
            let on = focus == Some((gi, ri));
            if ri > 0 {
                g.rect(px + 20.0, ry, pw - 40.0, 1.0, 0x1fffffff);
            }
            if on {
                g.pill(px + 6.0, ry + 5.0, pw - 12.0, rh - 10.0, 16.0, 0x29ffffff);
            }
            g.text(F::Med, 25.0, &r.label, px + 22.0, cy + 9.0, 0xffffffff, Align::Left);
            let rx = px + pw - 22.0;
            match &r.ctl {
                Ctl::Toggle(v) => switch(g, rx, cy, *v),
                Ctl::Slider(v, lo, hi) => {
                    let label = format!("{v}");
                    g.text(F::Semi, 22.0, &label, rx, cy + 8.0, 0x99ffffff, Align::Right);
                    slider(g, rx - 330.0, rx - 56.0, cy, *v, *lo, *hi, accent, on);
                }
                Ctl::Popup(i, opts) => {
                    let lx = popup_button(g, rx, cy, opts.get(*i).copied().unwrap_or(""), on, accent);
                    if on && popup.is_some() {
                        popup_at = Some((lx, rx, cy, *i, opts.clone()));
                    }
                }
                Ctl::Info(v) => {
                    let t = g.fit(F::Med, 23.0, v, pw * 0.55);
                    g.text(F::Med, 23.0, &t, rx, cy + 8.0, 0x99ffffff, Align::Right);
                }
            }
        }
    }

    // ---- pop-up menu (macOS style), under the button
    if let (Some((lx, rx, cy, cur, opts)), Some(sel)) = (popup_at, popup) {
        let ih = 50.0;
        let w = opts.iter().map(|o| g.fonts.width(F::Med, 24.0, o)).fold(0.0f32, f32::max) + 90.0;
        let w = w.max(rx - lx);
        let h = opts.len() as f32 * ih + 12.0;
        let x = (rx - w).max(px);
        let y = (cy + 24.0).min(H as f32 - 70.0 - h);
        g.pill(x - 1.0, y + 3.0, w + 2.0, h + 2.0, 17.0, 0x59000000);
        g.pill(x, y, w, h, 16.0, 0xff2a2a2e);
        for (i, o) in opts.iter().enumerate() {
            let iy = y + 6.0 + i as f32 * ih;
            if i == sel {
                g.pill(x + 6.0, iy, w - 12.0, ih, 11.0, accent);
            }
            let fg = if i == sel { on_accent(accent) } else { 0xffffffff };
            if i == cur {
                g.glyph("check", x + 30.0, iy + ih / 2.0, 20.0, fg);
            }
            g.text(F::Med, 24.0, o, x + 52.0, iy + ih / 2.0 + 8.0, fg, Align::Left);
        }
    }

    let a = match (popup.is_some(), right) {
        (true, _) => "Choose",
        (false, false) => "Open",
        (false, true) => "Change",
    };
    wd::hints(g, &[("MENU", "Home"), ("SELECT", "Control")], &[("B", "Back"), ("A", a)]);
}
