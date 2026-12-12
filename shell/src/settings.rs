//! Settings, in the style of macOS System Settings / iOS 27: a sidebar of categories on the
//! left, and on the right grouped glass panels of rows with switches, sliders and pop-up buttons.
use super::{DATE_FORMATS, default_music_app, pak_launch, set_default_music_app, sysd, App, Theme, B_A, B_B, B_MENU, B_L1, B_R1, B_SELECT, B_START, B_X, B_Y, MUSIC_APPS};
use saranpod_ui::keyboard::{Kb, Keyboard};
use saranpod_ui::gfx::{self, Align, Gfx, F, H, W};
use saranpod_ui::nowplaying::{self, STYLES, WIDGET_STYLES};
use saranpod_ui::theme::{accent_choice, set_accent_choice, ACCENTS};
use saranpod_ui::widgets as wd;
use tiny_skia::Pixmap;

/// (name, glyph, icon colour) — iOS Settings colours.
const CATS: [(&str, &str, u32); 10] = [
    ("Wi-Fi", "wifi", 0xff0a84ff),
    ("Bluetooth", "bluetooth", 0xff0a84ff),
    ("Sound", "speaker", 0xffff375f),
    ("Display", "sun", 0xff5e5ce6),
    ("Appearance", "palette", 0xff48484a),
    ("Home Screen", "apps", 0xffff9f0a),
    ("Battery", "bolt", 0xff30d158),
    ("Sharing", "laptop", 0xff0a84ff),
    ("System", "sliders", 0xff636366),
    ("About", "info", 0xff8e8e93),
];

enum Ctl {
    Toggle(bool),
    Slider(i32, i32, i32),                     // value, min, max
    Popup(usize, Vec<&'static str>, Vec<u32>), // choice, options, colour dots (or none)
    Info(String),
    Button(String), // a row that does something on A; the text is shown on the right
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

impl SetUi {
    /// Settings opened on one section (by its name in CATS), with the focus in it.
    pub fn at(name: &str) -> SetUi {
        SetUi { cat: CATS.iter().position(|c| c.0 == name).unwrap_or(0), right: true, ..Default::default() }
    }
}

#[derive(Default)]
pub struct SetUi {
    cat: usize,
    right: bool,         // focus in the right pane
    row: usize,          // focused control (index among controls, not info rows)
    popup: Option<usize>, // open pop-up menu: highlighted option
    preview: Option<(String, Pixmap)>, // style preview picture, and what it shows
    kb: Option<(&'static str, Keyboard)>, // the on-screen keyboard, and the setting it writes
    viewer: Option<crate::logs::Viewer>,  // a log open full screen
    confirm: Option<(String, std::time::Instant)>, // a task waiting for a second A
}

/// A row key for a log: "log:<path>", made once per path.
fn log_key(path: &str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static KEYS: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut k = KEYS.lock().unwrap();
    k.entry(path.to_string()).or_insert_with(|| Box::leak(format!("log:{path}").into_boxed_str()))
}

/// Present while Remote Login is turned off (saranpod-sshd waits for it to go).
const SSH_OFF: &str = "/usr/saranpod/data/ssh-off";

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
        "System" => {
            use crate::tasks::Kind;
            let confirm = app.set.as_ref().and_then(|u| u.confirm.clone()).filter(|(_, t)| t.elapsed().as_secs() < 3).map(|(k, _)| k);
            let running = crate::tasks::list()
                .into_iter()
                .map(|t| {
                    let ctl = match t.kind {
                        Kind::App | Kind::Service if confirm.as_deref() == Some(t.key.as_str()) => {
                            Ctl::Button(if t.kind == Kind::App { "Press A again to stop".into() } else { "Press A again to restart".into() })
                        }
                        Kind::App | Kind::Service => Ctl::Button(t.info()),
                        _ => Ctl::Info(t.info()),
                    };
                    row(log_key(&t.key), t.name, ctl)
                })
                .collect();
            let logs = crate::logs::list().into_iter().map(|l| row(log_key(&l.path), l.name.clone(), Ctl::Button(l.info()))).collect();
            vec![
                Group {
                    title: "Buttons",
                    rows: vec![
                        row("led1", "Left light button", Ctl::Popup(app.cfg.led[0], crate::LED_ACTIONS.to_vec(), vec![])),
                        row("led2", "Right light button", Ctl::Popup(app.cfg.led[1], crate::LED_ACTIONS.to_vec(), vec![])),
                    ],
                },
                Group { title: "Running · A stops an app or restarts a service", rows: running },
                Group { title: "Logs · newest first", rows: logs },
            ]
        }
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
        "Bluetooth" => {
            let _ = &out_kind;
            let mut groups = vec![Group { title: "", rows: vec![row("bluetooth", "Bluetooth", Ctl::Toggle(st.bluetooth))] }];
            if st.bluetooth {
                bt::watch();
                let b = bt::STATE.lock().unwrap();
                let mine: Vec<SRow> = b.devs.iter().filter(|d| d.paired).map(|d| row(bt::key(&d.mac), d.label(), Ctl::Button(d.status(&b.busy)))).collect();
                groups.push(Group { title: "My devices", rows: if mine.is_empty() { vec![info("None yet", "")] } else { mine } });
                // the icon each device shows everywhere (status bar, Now Playing, Home, Control Centre)
                let icons: Vec<SRow> = b
                    .devs
                    .iter()
                    .filter(|d| d.paired)
                    .map(|d| {
                        let cur = saranpod_ui::sys::bt_icon(&d.mac);
                        let i = saranpod_ui::sys::BT_ICONS.iter().position(|k| k.0 == cur).unwrap_or(0);
                        row(log_key(&format!("bticon:{}", d.mac)), d.label(), Ctl::Popup(i, saranpod_ui::sys::BT_ICONS.iter().map(|k| k.1).collect(), vec![]))
                    })
                    .collect();
                if !icons.is_empty() {
                    groups.push(Group { title: "Device icons", rows: icons });
                }
                let mut other: Vec<SRow> = vec![row("bt-scan", "Search for devices", Ctl::Button(if b.scanning { "Searching…".into() } else { "Search".into() }))];
                other.extend(b.devs.iter().filter(|d| !d.paired && d.named()).map(|d| row(bt::key(&d.mac), d.label(), Ctl::Button(d.status(&b.busy)))));
                groups.push(Group { title: "Other devices", rows: other });
                groups.push(Group { title: "", rows: vec![info("Tip", "A: connect · X: forget")] });
            }
            groups
        }
        "Sound" => vec![
            Group { title: "Output", rows: vec![info("Playing through", out_name.clone())] },
            Group { title: "Music", rows: vec![row("musicapp", "Music app", Ctl::Popup(music_app_index(), music_apps(), vec![]))] },
            Group { title: "Volume", rows: vec![row("volume", "Volume", Ctl::Slider(st.volume(), 0, saranpod_hw::VOLUME_MAX))] },
            Group { title: "Side switch", rows: vec![info("Mute switch", if st.mute { "Muted" } else { "Sound on" })] },
        ],
        "Display" => vec![
            Group { title: "Brightness", rows: vec![row("brightness", "Brightness", Ctl::Slider(st.brightness, 0, saranpod_hw::BRIGHTNESS_MAX))] },
            Group { title: "Text", rows: vec![row("textsize", "Text size", Ctl::Popup(gfx::text_size(), gfx::TEXT_SIZES.iter().map(|t| t.0).collect(), vec![]))] },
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
            let key = accent_choice().unwrap_or_else(|| if app.cfg.follow_theme { "theme".into() } else { "red".into() });
            let ai = ACCENTS.iter().position(|a| a.0 == key).unwrap_or(0);
            let dots = ACCENTS.iter().map(|a| if a.2 == 0 { app.theme.nextui_accent.unwrap_or(gfx::RED) } else { a.2 }).collect();
            let steps = gfx::shape_steps();
            let srow = |i: usize| {
                let (k, label, lo, hi, _) = gfx::SHAPE_KEYS[i];
                row(k, label, Ctl::Slider(steps[i], lo, hi))
            };
            let mut groups = vec![
                Group {
                    title: "Look",
                    rows: vec![row("look", "Style", Ctl::Popup(gfx::LOOKS.iter().position(|l| l.0 == gfx::look()).unwrap_or(0), gfx::LOOKS.iter().map(|l| l.1).collect(), vec![]))],
                },
                Group { title: "Shape · every style", rows: vec![srow(0), srow(1)] },
            ];
            if gfx::liquid() {
                let mut rows: Vec<SRow> = (2..gfx::SHAPE_KEYS.len()).map(srow).collect();
                rows.push(row("shapereset", "Reset to the desktop's glass", Ctl::Button(String::new())));
                groups.push(Group { title: "Liquid glass", rows });
            }
            groups.extend(vec![
                Group { title: "Text", rows: vec![row("font", "Font", Ctl::Popup(fi, gfx::FONT_FAMILIES.iter().map(|f| f.1).collect(), vec![]))] },
                Group {
                    title: "Colour",
                    rows: vec![
                        row("accent", "Accent colour", Ctl::Popup(ai, ACCENTS.iter().map(|a| a.1).collect(), dots)),
                        row("wallpaper", "Theme wallpaper", Ctl::Toggle(app.cfg.wallpaper)),
                    ],
                },
            ]);
            groups
        }
        "Home Screen" => {
            let hidden = crate::hidden_apps();
            let mut groups = vec![
            Group {
                title: "Menu",
                rows: vec![
                    row("hometitle", "Title", Ctl::Button(app.cfg.title.clone())),
                    row("menustyle", "Menu style", Ctl::Popup(app.cfg.tiles as usize, vec!["List", "Tiles"], vec![])),
                ],
            },
            Group {
                title: "Music",
                rows: vec![
                    row("widget", "Music widget", Ctl::Popup(app.widget_style, WIDGET_STYLES.to_vec(), vec![])),
                    row("player", "Now Playing", Ctl::Popup(app.np_style, STYLES.to_vec(), vec![])),
                ],
            },
            Group {
                title: "Clock",
                rows: vec![
                    row("clock12", "12-hour clock", Ctl::Toggle(app.cfg.clock12)),
                    row("datefmt", "Date format", Ctl::Popup(app.cfg.datefmt, DATE_FORMATS.to_vec(), vec![])),
                    row("clocks", "Clock widgets", Ctl::Toggle(app.cfg.clocks)),
                ],
            },
            ];
            if !hidden.is_empty() {
                let rows = hidden.iter().map(|h| row(log_key(&format!("hid:{h}")), crate::pak_name(h), Ctl::Button("Show".into()))).collect();
                groups.push(Group { title: "Hidden apps · A shows it again", rows });
            }
            groups
        }
        "Sharing" => {
            let on = !std::path::Path::new(SSH_OFF).exists();
            let listening = std::fs::read_to_string("/proc/net/tcp").map(|t| t.contains(":0016 00000000:0000 0A")).unwrap_or(false);
            let ip = if app.stats.ip.is_empty() { "<Brick's IP>".to_string() } else { app.stats.ip.clone() };
            vec![
                Group { title: "", rows: vec![row("ssh", "Remote Login (SSH)", Ctl::Toggle(on))] },
                Group {
                    title: "Connect from a computer",
                    rows: vec![
                        info("Command", format!("ssh root@{ip}")),
                        info("Status", match (on, listening) {
                            (true, true) => "On · port 22",
                            (true, false) => "Starting…",
                            (false, _) => "Off",
                        }),
                        info("Sign-in", "SSH key only"),
                        info("Also", "SFTP and scp"),
                    ],
                },
            ]
        }
        "Battery" => {
            let (b, chg) = app.sys.battery();
            vec![Group { title: "", rows: vec![info("Battery level", format!("{b}%")), info("Power", if chg { "Charging" } else { "On battery" })] }]
        }
        _ => {
            let gb = |f: f64, t: f64| format!("{f:.1} GB free of {t:.0} GB");
            vec![
                Group { title: "", rows: vec![info("Name", "SaranPod"), info("Device", "TrimUI Brick"), info("Software", "Saran")] },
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
        "ssh" => {
            // off: saranpod-sshd is stopped and waits (boot.sh restarts it) until this file is gone
            if std::path::Path::new(SSH_OFF).exists() {
                let _ = std::fs::remove_file(SSH_OFF);
            } else {
                let _ = std::fs::write(SSH_OFF, "");
                let _ = std::process::Command::new("killall").arg("saranpod-sshd").status();
            }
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
        "clocks" => {
            app.cfg.clocks = !app.cfg.clocks;
            app.wscroll = 0;
            app.cfg.save();
        }
        _ => {}
    }
}

/// Text typed on the keyboard, for the setting `key`.
fn typed(app: &mut App, key: &str, text: String) {
    if key == "hometitle" {
        app.cfg.title = if text.is_empty() { "SaranPod".into() } else { text };
        app.cfg.save();
    }
}

/// A on a button row.
fn press(app: &mut App, key: &str) {
    if key == "bt-scan" {
        bt::scan();
        app.toast("Put your device in pairing mode");
    } else if let Some(mac) = bt::mac_of(key) {
        let b = bt::STATE.lock().unwrap();
        let cmd = match b.devs.iter().find(|d| d.mac == mac) {
            Some(d) if d.connected => "bt-disconnect",
            Some(d) if d.paired => "bt-connect",
            _ => "bt-pair",
        };
        drop(b);
        bt::act(cmd, &mac);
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
        k if gfx::SHAPE_KEYS.iter().any(|s| s.0 == k) => gfx::shape_step(k, d),
        _ => {}
    }
}

/// The music apps that are installed, Saran Music first.
fn music_apps() -> Vec<&'static str> {
    MUSIC_APPS.iter().copied().filter(|a| *a == "Saran Music" || pak_launch(a).is_some()).collect()
}

fn music_app_index() -> usize {
    let cur = default_music_app().unwrap_or_else(|| "Saran Music".into());
    music_apps().iter().position(|a| *a == cur).unwrap_or(0)
}

fn choose(app: &mut App, key: &str, i: usize) {
    if let Some(mac) = key.strip_prefix("log:bticon:") {
        if let Some(ic) = saranpod_ui::sys::BT_ICONS.get(i) {
            saranpod_ui::sys::set_bt_icon(mac, ic.0);
            app.toast(&format!("Icon: {}", ic.1));
        }
        return;
    }
    match key {
        "led1" | "led2" => {
            app.cfg.led[if key == "led1" { 0 } else { 1 }] = i.min(crate::LED_ACTIONS.len() - 1);
            app.cfg.save();
        }
        "datefmt" => {
            app.cfg.datefmt = i;
            app.cfg.save();
        }
        "menustyle" => {
            app.cfg.tiles = i == 1;
            app.menu_sel = 0;
            app.cfg.save();
        }
        "musicapp" => {
            if let Some(a) = music_apps().get(i) {
                set_default_music_app(a);
                app.toast(&format!("Music opens {a}"));
            }
        }
        "textsize" => {
            gfx::set_text_size(i);
            app.toast(&format!("Text size: {}", gfx::TEXT_SIZES.get(i).map(|t| t.0).unwrap_or("Default")));
        }
        "look" => {
            if let Some(l) = gfx::LOOKS.get(i) {
                gfx::set_look(l.0);
                app.theme = Theme::load(app.cfg.follow_theme);
            }
        }
        "font" => {
            if let Some(f) = gfx::FONT_FAMILIES.get(i) {
                gfx::set_font_choice(f.0);
                app.font_reload = true;
            }
        }
        "accent" => {
            if let Some(a) = ACCENTS.get(i) {
                set_accent_choice(a.0);
                app.cfg.follow_theme = a.0 == "theme";
                app.cfg.save();
                app.theme = Theme::load(app.cfg.follow_theme);
            }
        }
        "widget" if i < WIDGET_STYLES.len() => {
            app.widget_style = i;
            nowplaying::save(app.np_style, app.widget_style);
        }
        "player" if i < STYLES.len() => {
            app.np_style = i;
            nowplaying::save(app.np_style, app.widget_style);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- input

pub fn button(app: &mut App, b: u8) {
    let Some(mut ui) = app.set.take() else { return };
    if let Some(v) = ui.viewer.as_mut() {
        match b {
            B_B | B_MENU => ui.viewer = None,
            B_X => {
                if v.clear() {
                    app.toast("Log cleared");
                }
            }
            B_Y => v.reload(),
            _ => {}
        }
        app.set = Some(ui);
        return;
    }
    if let Some((key, kb)) = ui.kb.as_mut() {
        let key: &'static str = key;
        let mut cancel = false;
        let r = match b {
            B_A => kb.press(),
            B_B => { kb.backspace(); Kb::Typing }
            B_X => { kb.space(); Kb::Typing }
            B_Y => { kb.shift(); Kb::Typing }
            B_L1 => { kb.left(); Kb::Typing }
            B_R1 => { kb.right(); Kb::Typing }
            B_START => kb.done(),
            B_MENU => { cancel = true; Kb::Typing }
            _ => Kb::Typing,
        };
        if let Kb::Done(text) = r {
            typed(app, key, text);
            cancel = true;
        }
        if cancel {
            ui.kb = None;
        }
        app.set = Some(ui);
        return;
    }
    let groups = page(app, ui.cat);
    let n_ctl = controls(&groups).len();
    // the focused control: (key, is a switch, pop-up's current choice)
    let cur = focused(&groups, &ui).map(|r| (r.key, matches!(r.ctl, Ctl::Toggle(_)), if let Ctl::Popup(i, ..) = r.ctl { Some(i) } else { None }));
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
            Some((k, false, None)) if k.starts_with("log:app:") || k.starts_with("log:svc:") => {
                let key = &k[4..];
                let again = ui.confirm.as_ref().is_some_and(|(c, t)| c == key && t.elapsed().as_secs() < 3);
                if again {
                    ui.confirm = None;
                    if let Some(m) = crate::tasks::act(key) {
                        app.toast(&m);
                    }
                } else {
                    ui.confirm = Some((key.to_string(), std::time::Instant::now()));
                }
            }
            Some((k, false, None)) if k == "shapereset" => {
                gfx::shape_reset();
                app.toast("Shape and glass are back to the desktop's settings");
            }
            Some((k, false, None)) if k.starts_with("log:hid:") => {
                let launch = &k["log:hid:".len()..];
                let mut h = crate::hidden_apps();
                h.retain(|x| x != launch);
                crate::set_hidden_apps(&h);
                app.toast(&format!("{} is back in the App Library", crate::pak_name(launch)));
                if ui.row > 0 {
                    ui.row -= 1;
                }
            }
            Some((k, false, None)) if k.starts_with("log:") => {
                let path = &k[4..];
                if let Some(l) = crate::logs::list().into_iter().find(|l| l.path == path) {
                    ui.viewer = Some(crate::logs::Viewer::open(&l));
                }
            }
            Some(("hometitle", false, None)) => ui.kb = Some(("hometitle", Keyboard::new("Home title", &app.cfg.title, 24))),
            Some((k, false, None)) => press(app, k),
            _ => {}
        },
        (B_X, None) if ui.right => {
            if let Some((k, ..)) = cur {
                if let Some(mac) = bt::mac_of(k) {
                    bt::act("bt-forget", &mac);
                    app.toast("Forgetting device");
                }
            }
        }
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
    if let Some(v) = ui.viewer.as_mut() {
        v.hat(dx, dy);
        app.set = Some(ui);
        return;
    }
    if let Some((_, kb)) = ui.kb.as_mut() {
        kb.hat(dx, dy);
        app.set = Some(ui);
        return;
    }
    let groups = page(app, ui.cat);
    let ctl = controls(&groups);
    if let Some(sel) = ui.popup {
        let n = match focused(&groups, &ui).map(|r| &r.ctl) {
            Some(Ctl::Popup(_, o, _)) => o.len(),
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
    // Noir: no colour, a dark tile with a white symbol
    let colour = if gfx::noir() { 0xff2c2c2e } else { colour };
    g.pill(cx - s / 2.0, cy - s / 2.0, s, s, s * 0.27, colour);
    g.glyph(glyph, cx, cy, s * 0.56, 0xffffffff);
}

/// iOS switch: green when on, the white knob slides to the end.
fn switch(g: &mut Gfx, rx: f32, cy: f32, on: bool) {
    let (w, h) = (64.0, 34.0);
    let x = rx - w;
    let noir = gfx::noir();
    // Noir: white track and a black knob when on; a dim track and a white knob when off
    g.pill(x, cy - h / 2.0, w, h, h / 2.0, if on { if noir { 0xffffffff } else { GREEN } } else if noir { 0x33ffffff } else { 0x47787880 });
    let kx = if on { x + w - h / 2.0 } else { x + h / 2.0 };
    g.circle(kx, cy + 1.5, h / 2.0 - 2.0, 0x26000000);
    g.circle(kx, cy, h / 2.0 - 3.0, if on && noir { 0xff000000 } else { 0xffffffff });
}

fn slider(g: &mut Gfx, x0: f32, x1: f32, cy: f32, v: i32, lo: i32, hi: i32, accent: u32, on: bool) {
    let t = (v - lo) as f32 / (hi - lo).max(1) as f32;
    let noir = gfx::noir();
    let th = if noir { 6.0 } else { 8.0 };
    g.pill(x0, cy - th / 2.0, x1 - x0, th, th / 2.0, 0x33ffffff);
    let kx = x0 + (x1 - x0) * t;
    if kx - x0 > 1.0 {
        g.pill(x0, cy - th / 2.0, kx - x0, th, th / 2.0, if noir { 0xffffffff } else { accent });
    }
    if noir {
        // a wide white pill for the thumb, like the desktop's sliders
        g.pill(kx - 22.0, cy - 13.0 + 1.5, 44.0, 26.0, 13.0, 0x33000000);
        g.pill(kx - 22.0, cy - 13.0, 44.0, 26.0, 13.0, 0xffffffff);
        return;
    }
    g.circle(kx, cy + 1.5, 15.0, 0x33000000);
    g.circle(kx, cy, 14.0, 0xffffffff);
    if on {
        g.circle(kx, cy, 5.0, accent);
    }
}

/// macOS pop-up button: the value with small up/down chevrons. Returns its left edge.
fn popup_button(g: &mut Gfx, rx: f32, cy: f32, text: &str, dot: Option<u32>, on: bool, accent: u32) -> f32 {
    let tw = g.fonts.width(F::Med, 23.0, text);
    let dw = if dot.is_some() { 28.0 } else { 0.0 };
    let w = tw + 64.0 + dw;
    let x = rx - w;
    g.pill(x, cy - 19.0, w, 38.0, 11.0, if on { 0x40ffffff } else { 0x24ffffff });
    if let Some(c) = dot {
        g.circle(x + 26.0, cy, 9.0, c);
    }
    g.text(F::Med, 23.0, text, x + 16.0 + dw, cy + 8.0, 0xffffffff, Align::Left);
    let cx = rx - 22.0;
    g.pill(cx - 13.0, cy - 13.0, 26.0, 26.0, 7.0, accent);
    g.glyph("up", cx, cy - 4.5, 11.0, on_accent(accent));
    g.glyph("down", cx, cy + 4.5, 11.0, on_accent(accent));
    x
}

/// The section list on the left.
fn sidebar(g: &mut Gfx, sx: f32, sy: f32, sw: f32, sh: f32, cat: usize, right: bool, accent: u32) {
    g.glass(sx, sy, sw, sh, 30.0);
    g.text(F::Bold, 34.0, "Settings", sx + 24.0, sy + 50.0, 0xffffffff, Align::Left);
    let rh = 54.0;
    for (i, (name, glyph, colour)) in CATS.iter().enumerate() {
        let y = sy + 74.0 + i as f32 * rh;
        if i == cat {
            let sel = if right { 0x26ffffff } else if gfx::noir() { 0xffffffff } else { accent };
            g.pill(sx + 10.0, y + 3.0, sw - 20.0, rh - 6.0, 14.0, sel);
        }
        squircle(g, sx + 42.0, y + rh / 2.0, 36.0, *colour, glyph);
        let fg = if i == cat && !right { if gfx::noir() { 0xff000000 } else { on_accent(accent) } } else { 0xffffffff };
        g.text(F::Semi, 25.0, name, sx + 76.0, y + rh / 2.0 + 9.0, fg, Align::Left);
    }

}

/// A live preview of the shape and glass settings: glass cards over a bright scene.
fn glass_preview(g: &mut Gfx, sx: f32, sy: f32, sw: f32, sh: f32) {
    thread_local! {
        static SCENE: std::cell::OnceCell<tiny_skia::Pixmap> = const { std::cell::OnceCell::new() };
    }
    SCENE.with(|c| {
        let scene = c.get_or_init(|| gfx::preview_scene(sw as u32, sh as u32));
        g.image(scene, sx, sy, sw, sh, gfx::card_radius(sw, sh, 30.0), 1.0);
    });
    g.text(F::Bold, 26.0, "Preview", sx + 22.0, sy + 40.0, 0xffffffff, Align::Left);
    // a square widget, a wide one, a round button and a capsule, like Home
    let (x, w) = (sx + 20.0, sw - 40.0);
    let sq = 120.0;
    g.glass(x, sy + 64.0, sq, sq, 30.0);
    g.text(F::Bold, 40.0, &saranpod_ui::clock(), x + sq / 2.0, sy + 64.0 + sq / 2.0 + 14.0, 0xffffffff, Align::Center);
    g.glass(x + sq + 16.0, sy + 64.0, w - sq - 16.0, sq, 30.0);
    g.glyph("headphones", x + sq + 16.0 + (w - sq - 16.0) / 2.0, sy + 64.0 + sq / 2.0, 44.0, 0xffffffff);
    g.glass(x, sy + 204.0, w, 170.0, 30.0);
    g.text(F::Semi, 24.0, "Liquid glass", x + 24.0, sy + 252.0, 0xffffffff, Align::Left);
    g.text(F::Med, 19.0, "bends what is behind", x + 24.0, sy + 282.0, 0xccffffff, Align::Left);
    g.text(F::Med, 19.0, "it at the rim", x + 24.0, sy + 306.0, 0xccffffff, Align::Left);
    let by = sy + 394.0;
    g.glass(x, by, 96.0, 96.0, 48.0);
    g.glyph("now", x + 48.0, by + 48.0, 40.0, 0xffffffff);
    g.glass(x + 112.0, by + 8.0, w - 112.0, 80.0, 40.0);
    let cw = w - 112.0;
    for i in 0..3 {
        g.circle(x + 112.0 + cw * (i as f32 + 1.0) / 4.0, by + 48.0, 12.0, 0xccffffff);
    }
}

pub fn draw(g: &mut Gfx, app: &mut App) {
    if let Some(mut ui) = app.set.take() {
        if let Some(v) = ui.viewer.as_mut() {
            v.draw(g, &app.sys);
            app.set = Some(ui);
            return;
        }
        app.set = Some(ui);
    }
    let Some(ui) = app.set.as_ref() else { return };
    let (cat, right, row, popup) = (ui.cat, ui.right, ui.row, ui.popup);
    let accent = app.theme.accent;
    let wp = if app.cfg.wallpaper { app.theme.wallpaper(None) } else { None };
    wd::backdrop(g, wp.as_ref(), accent, 0x80000000);
    wd::status(g, &app.sys, 48.0, W as f32 - 48.0);

    // ---- sidebar (or, while a shape or glass slider is focused, a live preview)
    let (sx, sy, sw) = (28.0, 76.0, 296.0);
    let sh = H as f32 - sy - 72.0;
    let groups = page(app, cat);
    let ctl = controls(&groups);
    let focus = if right { ctl.get(row).copied() } else { None };
    let fkey = focus.and_then(|(gi, ri)| groups.get(gi)?.rows.get(ri)).map(|r| r.key).unwrap_or("");
    if gfx::SHAPE_KEYS.iter().any(|k| k.0 == fkey) || fkey == "shapereset" {
        glass_preview(g, sx, sy, sw, sh);
    } else {
        sidebar(g, sx, sy, sw, sh, cat, right, accent);
    }

    // ---- page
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
    // scrolled up: what has left the top is not drawn (it would cover the status bar)
    if oy >= ptop - 2.0 {
        g.text(F::Bold, 40.0, CATS[cat].0, px + 6.0, oy + 34.0, 0xffffffff, Align::Left);
    }
    let mut popup_at = None;
    for (gi, gr) in groups.iter().enumerate() {
        let (gy, gh, ty) = pos[gi];
        let (gy, ty) = (oy + gy, oy + ty);
        if gy > pbot || gy + gh < ptop || (gr.title.is_empty() && gy < ptop - 2.0) || (!gr.title.is_empty() && ty < ptop - 2.0) {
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
            // Bluetooth devices show their chosen icon before the name
            let icon = r.key.strip_prefix("log:bticon:").or_else(|| r.key.strip_prefix("bt:")).map(saranpod_ui::sys::bt_icon);
            let lx0 = match icon {
                Some(ic) => {
                    g.glyph(ic, px + 40.0, cy, 28.0, 0xffffffff);
                    px + 66.0
                }
                None => px + 22.0,
            };
            g.text(F::Med, 25.0, &r.label, lx0, cy + 9.0, 0xffffffff, Align::Left);
            let rx = px + pw - 22.0;
            match &r.ctl {
                Ctl::Toggle(v) => switch(g, rx, cy, *v),
                Ctl::Slider(v, lo, hi) => {
                    // shape and glass sliders show their real value (120 px, 35%); others the step
                    let shape = gfx::SHAPE_KEYS.iter().any(|k| k.0 == r.key);
                    let label = if shape { gfx::shape_label(r.key, *v) } else { format!("{v}") };
                    g.text(F::Semi, 22.0, &label, rx, cy + 8.0, 0x99ffffff, Align::Right);
                    let (sx0, sx1) = if shape { (rx - 270.0, rx - 96.0) } else { (rx - 330.0, rx - 56.0) };
                    slider(g, sx0, sx1, cy, *v, *lo, *hi, accent, on);
                }
                Ctl::Popup(i, opts, dots) => {
                    let lx = popup_button(g, rx, cy, opts.get(*i).copied().unwrap_or(""), dots.get(*i).copied(), on, accent);
                    if r.key.starts_with("log:bticon:") {
                        // the icon on the button too
                        if let Some(ic) = saranpod_ui::sys::BT_ICONS.get(*i) {
                            g.glyph(ic.0, lx - 24.0, cy, 26.0, 0xffffffff);
                        }
                    }
                    if on && popup.is_some() {
                        popup_at = Some((lx, rx, cy, *i, opts.clone(), dots.clone(), r.key));
                    }
                }
                Ctl::Info(v) => {
                    let t = g.fit(F::Med, 23.0, v, pw * 0.55);
                    g.text(F::Med, 23.0, &t, rx, cy + 8.0, 0x99ffffff, Align::Right);
                }
                Ctl::Button(v) => {
                    let col = if v == "Connected" { GREEN } else if on { accent } else { 0x99ffffff };
                    let v = g.fit(F::Semi, 23.0, v, pw * 0.5);
                    g.text(F::Semi, 23.0, &v, rx - 26.0, cy + 8.0, col, Align::Right);
                    g.chevron(rx - 6.0, cy, 0x66ffffff);
                }
            }
        }
    }

    // ---- pop-up menu (macOS style), under the button; long lists show a window that follows the highlight
    if let (Some((lx, rx, cy, cur, opts, dots, key)), Some(sel)) = (popup_at, popup) {
        let ih = 50.0;
        let n = opts.len();
        let vis = n.min(9);
        let first = sel.saturating_sub(vis / 2).min(n - vis);
        let icons = key.starts_with("log:bticon:");
        let dw = if icons { 46.0 } else if dots.is_empty() { 0.0 } else { 30.0 };
        let w = opts.iter().map(|o| g.fonts.width(F::Med, 24.0, o)).fold(0.0f32, f32::max) + 90.0 + dw;
        let w = w.max(rx - lx);
        let h = vis as f32 * ih + 12.0;
        let x = (rx - w).max(px);
        let y = (cy + 24.0).min(H as f32 - 70.0 - h).max(sy);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x66000000); // dim the page behind the menu
        // the styles: a live picture of the highlighted one, beside the menu
        if key == "player" || key == "widget" {
            let pic = preview(g, app, key, sel);
            let (pw2, ph2) = (x - px - 20.0, (x - px - 20.0) * 0.75);
            let (vx, vy) = (px, (y + h / 2.0 - ph2 / 2.0).clamp(sy, H as f32 - 70.0 - ph2));
            g.pill(vx - 2.0, vy - 2.0, pw2 + 4.0, ph2 + 4.0, 20.0, 0x59ffffff);
            g.image(&pic, vx, vy, pw2, ph2, 18.0, 1.0);
            let name = if key == "player" { STYLES[sel] } else { WIDGET_STYLES[sel] };
            g.pill(vx + 12.0, vy + 12.0, g.fonts.width(F::Semi, 20.0, name) + 28.0, 34.0, 17.0, 0xcc1c1c1e);
            g.text(F::Semi, 20.0, name, vx + 26.0, vy + 36.0, 0xffffffff, Align::Left);
        }
        g.pill(x - 1.0, y + 3.0, w + 2.0, h + 2.0, 17.0, 0x59000000);
        g.pill(x, y, w, h, 16.0, 0xff2a2a2e);
        for i in first..first + vis {
            let iy = y + 6.0 + (i - first) as f32 * ih;
            if i == sel {
                g.pill(x + 6.0, iy, w - 12.0, ih, 11.0, accent);
            }
            let fg = if i == sel { on_accent(accent) } else { 0xffffffff };
            if i == cur {
                g.glyph("check", x + 30.0, iy + ih / 2.0, 20.0, fg);
            }
            if let Some(&c) = dots.get(i) {
                g.circle(x + 64.0, iy + ih / 2.0, 10.0, c);
            }
            if icons {
                if let Some(ic) = saranpod_ui::sys::BT_ICONS.get(i) {
                    g.glyph(ic.0, x + 66.0, iy + ih / 2.0, 26.0, fg);
                }
            }
            g.text(F::Med, 24.0, opts[i], x + 52.0 + dw, iy + ih / 2.0 + 8.0, fg, Align::Left);
        }
        // more above / below
        if first > 0 {
            g.glyph("up", x + w / 2.0, y + 4.0, 12.0, 0x99ffffff);
        }
        if first + vis < n {
            g.glyph("down", x + w / 2.0, y + h - 4.0, 12.0, 0x99ffffff);
        }
    }

    let a = match (popup.is_some(), right) {
        (true, _) => "Choose",
        (false, false) => "Open",
        (false, true) => "Change",
    };
    wd::hints(g, &[("MENU", "Home"), ("SELECT", "Control")], &[("B", "Back"), ("A", a)]);
    if let Some((_, kb)) = app.set.as_ref().and_then(|u| u.kb.as_ref()) {
        kb.draw(g, accent);
    }
}

/// A picture of a music style (Now Playing or the Home widget), drawn off-screen at full size.
/// Kept until the highlighted style or the song changes.
fn preview(g: &mut Gfx, app: &mut App, key: &str, style: usize) -> Pixmap {
    let tag = format!("{key}/{style}/{}", app.music.song.as_ref().map(|s| s.title.as_str()).unwrap_or(""));
    if let Some((t, p)) = app.set.as_ref().and_then(|u| u.preview.as_ref()) {
        if *t == tag {
            return p.clone();
        }
    }
    let saved = std::mem::replace(&mut g.px, Pixmap::new(W, H).unwrap());
    if key == "player" {
        let st = app.music.clone();
        let np = nowplaying::Np { st: &st, art: app.art.as_ref(), bg: app.art_bg.as_ref(), accent: app.theme.accent, badge: String::new() };
        nowplaying::draw(g, &app.sys, style, &np);
    } else {
        let (old_style, old_set, old_zone) = (app.widget_style, app.set.take(), app.zone);
        app.widget_style = style;
        app.zone = super::Zone::Music;
        super::draw_home(g, app);
        app.widget_style = old_style;
        app.zone = old_zone;
        app.set = old_set;
    }
    let pic = std::mem::replace(&mut g.px, saved);
    Gfx::marquee_reset(); // a scrolling title in the picture doesn't need redraws here
    if let Some(u) = app.set.as_mut() {
        u.preview = Some((tag, pic.clone()));
    }
    pic
}

/// Bluetooth devices: listed, searched for and paired through saranpod-sysd, on threads,
/// so the Settings screen never waits on Bluetooth.
mod bt {
    use std::collections::HashMap;
    use std::process::Command;
    use std::sync::{LazyLock, Mutex};
    use std::time::{Duration, Instant};

    pub struct Dev {
        pub mac: String,
        pub name: String,
        pub paired: bool,
        pub connected: bool,
        pub icon: String,
    }

    impl Dev {
        /// A real name, not just the address with dashes.
        pub fn named(&self) -> bool {
            !self.name.is_empty() && self.name.replace('-', ":") != self.mac
        }
        pub fn label(&self) -> String {
            if self.named() { self.name.clone() } else { self.mac.clone() }
        }
        pub fn status(&self, busy: &Option<(String, String)>) -> String {
            match busy {
                Some((m, what)) if *m == self.mac => what.clone(),
                _ if self.connected => "Connected".into(),
                _ if self.paired => "Not connected".into(),
                _ => "Pair".into(),
            }
        }
    }

    #[derive(Default)]
    pub struct Bt {
        pub devs: Vec<Dev>,
        pub busy: Option<(String, String)>, // (MAC, "Pairing…")
        pub scanning: bool,
        seen: Option<Instant>, // last time the page was drawn
        polling: bool,
    }

    pub static STATE: LazyLock<Mutex<Bt>> = LazyLock::new(|| Mutex::new(Bt::default()));
    /// Row keys are &'static str: one leaked string per device address, made once.
    static KEYS: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

    pub fn key(mac: &str) -> &'static str {
        let mut k = KEYS.lock().unwrap();
        k.entry(mac.to_string()).or_insert_with(|| Box::leak(format!("bt:{mac}").into_boxed_str()))
    }

    pub fn mac_of(key: &str) -> Option<String> {
        key.strip_prefix("bt:").map(String::from)
    }

    fn sysd_out(args: &[&str]) -> String {
        Command::new("/usr/saranpod/bin/saranpod-sysd").args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }

    fn refresh() {
        let devs: Vec<Dev> = sysd_out(&["bt-devices"])
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('|').collect();
                (f.len() >= 5).then(|| Dev { mac: f[0].into(), name: f[1].into(), paired: f[2] == "true", connected: f[3] == "true", icon: f[4].into() })
            })
            .collect();
        let mut s = STATE.lock().unwrap();
        s.devs = devs;
        // connected and paired first, then by name
        s.devs.sort_by_key(|d| (!d.connected, !d.paired, d.name.to_lowercase()));
    }

    /// Keep the list fresh while the Bluetooth page is on screen.
    pub fn watch() {
        let mut s = STATE.lock().unwrap();
        s.seen = Some(Instant::now());
        if s.polling {
            return;
        }
        s.polling = true;
        drop(s);
        std::thread::spawn(|| loop {
            refresh();
            std::thread::sleep(Duration::from_secs(2));
            let mut s = STATE.lock().unwrap();
            if s.seen.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                s.polling = false;
                return;
            }
        });
    }

    pub fn scan() {
        let mut s = STATE.lock().unwrap();
        if s.scanning {
            return;
        }
        s.scanning = true;
        drop(s);
        std::thread::spawn(|| {
            sysd_out(&["bt-scan", "20"]);
            STATE.lock().unwrap().scanning = false;
            refresh();
        });
    }

    pub fn act(cmd: &'static str, mac: &str) {
        let what = match cmd {
            "bt-pair" => "Pairing…",
            "bt-connect" => "Connecting…",
            "bt-disconnect" => "Disconnecting…",
            _ => "Forgetting…",
        };
        STATE.lock().unwrap().busy = Some((mac.to_string(), what.into()));
        let mac = mac.to_string();
        std::thread::spawn(move || {
            sysd_out(&[cmd, &mac]);
            STATE.lock().unwrap().busy = None;
            refresh();
        });
    }
}
