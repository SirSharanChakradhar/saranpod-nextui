//! Drawing: tiny-skia shapes + fontdue text into one 1024x768 RGBA frame.
use fontdue::{Font, FontSettings};
use std::collections::HashMap;
use tiny_skia::*;

pub const W: u32 = 1024;
pub const H: u32 = 768;
pub const RED: u32 = 0xffc71432; // SaranPod red #C71432

pub fn col(argb: u32) -> Color {
    Color::from_rgba8((argb >> 16) as u8, (argb >> 8) as u8, argb as u8, (argb >> 24) as u8)
}

pub fn paint(argb: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(col(argb));
    p.anti_alias = true;
    p
}

pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let n = shape().smooth;
    // circles and capsules (r is half the short side) stay truly round
    if n > 2.05 && r > 1.0 && r < w.min(h) / 2.0 - 0.001 {
        return squircle_path(x, y, w, h, r, n);
    }
    let mut pb = PathBuilder::new();
    // circular-ish corners via cubic beziers (k = 0.5523)
    let k = r * 0.5523;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// A rounded rectangle whose corners are superellipses (|x|^n + |y|^n = r^n), like the
/// desktop's liquid-glass widgets: n = 2 is a circle, higher is smoother and squarer.
fn squircle_path(x: f32, y: f32, w: f32, h: f32, r: f32, n: f32) -> Option<Path> {
    const STEPS: usize = 12;
    let e = 2.0 / n;
    // one corner's points, from the end of the top edge round to the start of the side
    let pts: Vec<(f32, f32)> = (0..=STEPS)
        .map(|i| {
            let t = i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
            (t.cos().max(0.0).powf(e), t.sin().max(0.0).powf(e))
        })
        .collect();
    let mut pb = PathBuilder::new();
    // corner centres: top-right, bottom-right, bottom-left, top-left; (sx, sy) flip the corner
    let corners = [(x + w - r, y + r, 1.0, -1.0), (x + w - r, y + h - r, 1.0, 1.0), (x + r, y + h - r, -1.0, 1.0), (x + r, y + r, -1.0, -1.0)];
    let mut first = true;
    for (k, &(cx, cy, sx, sy)) in corners.iter().enumerate() {
        // walk each corner clockwise: top-right goes from the top (sin=1) to the side (cos=1)
        let it: Box<dyn Iterator<Item = &(f32, f32)>> = if k % 2 == 0 { Box::new(pts.iter().rev()) } else { Box::new(pts.iter()) };
        for &(c, s_) in it {
            let px = cx + sx * c * r;
            let py = cy + sy * s_ * r;
            if first {
                pb.move_to(px, py);
                first = false;
            } else {
                pb.line_to(px, py);
            }
        }
    }
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------- shape and liquid glass

/// Settings > Appearance > Shape (every look) and Liquid glass (the Liquid look). Each is
/// stored as a slider step; `Shape` holds them turned into real units.
#[derive(Clone, Copy)]
pub struct Shape {
    pub radius: f32,    // corner radius of cards, px
    pub smooth: f32,    // superellipse exponent: 2 = circular corners
    pub tint: f32,      // 0..1 darkening of the glass
    pub edge: f32,      // width of the bending band at the rim, px
    pub bend: f32,      // refraction strength (the desktop's refract-scale)
    pub fringe: f32,    // colour fringing 0..1
    pub shine: f32,     // edge highlight 0..1
    pub blur: i32,      // blur of what is behind, px
}

/// (key, label, min, max, default step). Defaults are the desktop widgets' own settings.
pub const SHAPE_KEYS: [(&str, &str, i32, i32, i32); 8] = [
    ("radius", "Corners", 0, 20, 12),
    ("smooth", "Smoothness", 4, 20, 15),
    ("tint", "Tint", 0, 20, 0),
    ("edge", "Edge", 0, 20, 7),
    ("bend", "Refraction", 0, 20, 20),
    ("fringe", "Colour fringe", 0, 20, 20),
    ("shine", "Highlight", 0, 20, 20),
    ("blur", "Blur", 0, 10, 0),
];

static SHAPE_STEPS: std::sync::Mutex<Option<[i32; 8]>> = std::sync::Mutex::new(None);

fn shape_file() -> String {
    font_choice_file().replace("/font", "/shape")
}

/// The stored step of each SHAPE_KEYS entry.
pub fn shape_steps() -> [i32; 8] {
    let mut g = SHAPE_STEPS.lock().unwrap();
    *g.get_or_insert_with(|| {
        let txt = std::fs::read_to_string(shape_file()).unwrap_or_default();
        let mut v = SHAPE_KEYS.map(|k| k.4);
        for l in txt.lines() {
            if let Some((k, val)) = l.split_once('=') {
                if let (Some(i), Ok(n)) = (SHAPE_KEYS.iter().position(|s| s.0 == k.trim()), val.trim().parse::<i32>()) {
                    v[i] = n.clamp(SHAPE_KEYS[i].2, SHAPE_KEYS[i].3);
                }
            }
        }
        v
    })
}

/// Move one setting by `d` steps and save.
pub fn shape_step(key: &str, d: i32) {
    let Some(i) = SHAPE_KEYS.iter().position(|s| s.0 == key) else { return };
    let mut v = shape_steps();
    v[i] = (v[i] + d).clamp(SHAPE_KEYS[i].2, SHAPE_KEYS[i].3);
    *SHAPE_STEPS.lock().unwrap() = Some(v);
    let txt: String = SHAPE_KEYS.iter().zip(v.iter()).map(|(k, n)| format!("{}={n}\n", k.0)).collect();
    let _ = std::fs::write(shape_file(), txt);
}

/// Put every shape and glass setting back to the desktop's values.
pub fn shape_reset() {
    *SHAPE_STEPS.lock().unwrap() = Some(SHAPE_KEYS.map(|k| k.4));
    let _ = std::fs::remove_file(shape_file());
}

/// How a step is shown in Settings.
pub fn shape_label(key: &str, step: i32) -> String {
    match key {
        "radius" => format!("{} px", step * 10),
        "smooth" => format!("{:.1}", step as f32 / 2.0),
        "edge" => format!("{} px", step * 2),
        "blur" if step == 0 => "Off".into(),
        "blur" => format!("{step} px"),
        "bend" => format!("{}%", step * 15),
        _ => format!("{}%", step * 5),
    }
}

pub fn shape() -> Shape {
    let v = shape_steps();
    Shape {
        radius: v[0] as f32 * 10.0,
        smooth: v[1] as f32 / 2.0,
        tint: v[2] as f32 * 0.05,
        edge: v[3] as f32 * 2.0,
        bend: v[4] as f32 * 15.0,
        fringe: v[5] as f32 * 0.05,
        shine: v[6] as f32 * 0.05,
        blur: v[7],
    }
}

/// The corner radius a card gets: the Shape setting, unless the card is meant to be round
/// (a circle or a capsule keeps its own).
pub fn card_radius(w: f32, h: f32, r: f32) -> f32 {
    let half = w.min(h) / 2.0;
    // a card is never made a capsule by a big radius: it keeps a squircle's corners
    if r >= half - 1.0 { half } else { shape().radius.min(half * 0.98) }
}

/// The desktop glass shader's squircle: (signed distance, outward normal) of point (px, py)
/// from the centre of a w x h shape.
fn sq_sdf(px: f32, py: f32, bx: f32, by: f32, r: f32, n: f32) -> (f32, f32, f32) {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let (d, mut nx, mut ny);
    if qx <= 0.0 && qy <= 0.0 {
        d = qx.max(qy) - r;
        if qx >= qy { nx = 1.0; ny = 0.0 } else { nx = 0.0; ny = 1.0 }
    } else if qx <= 0.0 {
        d = qy - r;
        nx = 0.0;
        ny = 1.0;
    } else if qy <= 0.0 {
        d = qx - r;
        nx = 1.0;
        ny = 0.0;
    } else {
        let arc = (qx.powf(n) + qy.powf(n)).powf(1.0 / n);
        let gx = (qx / arc).powf(n - 1.0);
        let gy = (qy / arc).powf(n - 1.0);
        let gl = (gx * gx + gy * gy).sqrt().max(1e-3);
        d = (arc - r) / gl;
        nx = gx / gl;
        ny = gy / gl;
    }
    if px < 0.0 { nx = -nx }
    if py < 0.0 { ny = -ny }
    (d, nx, ny)
}

pub struct Fonts {
    pub bold: Font,
    pub semi: Font,
    pub med: Font,
    cache: HashMap<(u8, char, u32), (fontdue::Metrics, Vec<u8>)>,
    dir: String,
    /// script fallbacks (Noto), loaded the first time a title needs them
    fallback: Vec<(u32, u32, &'static str, std::cell::OnceCell<Option<(Font, Font)>>)>,
}

/// Unicode ranges SF Pro doesn't cover → Noto font file prefix in res/fonts/fallback.
const FALLBACK: &[(u32, u32, &str)] = &[
    (0x0E00, 0x0E7F, "thai"),
    (0x0E80, 0x0EFF, "lao"),
    (0x1780, 0x17FF, "khmer"),
    (0x1000, 0x109F, "myanmar"),
    (0x0900, 0x097F, "devanagari"),
    (0x0B80, 0x0BFF, "tamil"),
    (0x0C00, 0x0C7F, "telugu"),
    (0x0C80, 0x0CFF, "kannada"),
    (0x1F000, 0x1FAFF, "emoji"),
    (0x2190, 0x21FF, "emoji"), // arrows
    (0x25A0, 0x25FF, "emoji"), // ▶ ◀ ▲ ▼ and other shapes
    (0x2600, 0x27BF, "emoji"),
    (0x0000, 0x2FFF, "latin"),
];

#[derive(Clone, Copy)]
pub enum F {
    Bold,
    Semi,
    Med,
}

/// Font families to choose from in Settings: (folder under the fonts dir, name). "sf" = the fonts dir itself.
pub const FONT_FAMILIES: [(&str, &str); 29] = [
    ("sf", "SF Pro"),
    ("boombrick", "Boombrick (Outfit + Figtree)"),
    ("figtree", "Figtree"),
    ("inter", "Inter"),
    ("jakarta", "Plus Jakarta Sans"),
    ("poppins", "Poppins"),
    ("manrope", "Manrope"),
    ("outfit", "Outfit"),
    ("dm-sans", "DM Sans"),
    ("nunito", "Nunito"),
    ("montserrat", "Montserrat"),
    ("lexend", "Lexend"),
    ("space-grotesk", "Space Grotesk"),
    ("sora", "Sora"),
    ("urbanist", "Urbanist"),
    ("rubik", "Rubik"),
    ("work-sans", "Work Sans"),
    ("quicksand", "Quicksand"),
    // from the Fontleroy pak's set (static weights from Google Fonts)
    ("atkinson-hyperlegible", "Atkinson Hyperlegible"),
    ("cabin", "Cabin"),
    ("exo-2", "Exo 2"),
    ("varela-round", "Varela Round"),
    ("rajdhani", "Rajdhani"),
    ("orbitron", "Orbitron"),
    ("jetbrains-mono", "JetBrains Mono"),
    ("space-mono", "Space Mono"),
    ("pixelify-sans", "Pixelify Sans"),
    ("press-start-2p", "Press Start 2P"),
    ("balsamiq-sans", "Balsamiq Sans"),
];

fn font_choice_file() -> &'static str {
    if std::path::Path::new("/usr/saranpod/data").is_dir() {
        "/usr/saranpod/data/font"
    } else {
        "/mnt/SDCARD/.userdata/tg5040/SaranPod/font"
    }
}

/// The chosen font family (a FONT_FAMILIES key).
pub fn font_choice() -> String {
    std::fs::read_to_string(font_choice_file()).map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "sf".into())
}

pub fn set_font_choice(key: &str) {
    let _ = std::fs::write(font_choice_file(), key);
}

// ---------------------------------------------------------------- look

/// Saran's looks: "glass" (frosted, colourful) or "noir" (black and white: near-black
/// cards with a thin bright rim, like light catching the edge).
pub const LOOKS: [(&str, &str); 3] = [("glass", "Glass"), ("noir", "Noir"), ("liquid", "Liquid")];
static NOIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Liquid: clear glass over the wallpaper that bends it at the rim (a port of the desktop's
/// liquid-glass widgets).
static LIQUID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NOIR_READ: std::sync::Once = std::sync::Once::new();

fn look_file() -> String {
    font_choice_file().replace("/font", "/look")
}

/// The chosen look's key.
pub fn look() -> &'static str {
    if noir() { "noir" } else if liquid() { "liquid" } else { "glass" }
}

pub fn liquid() -> bool {
    noir();
    LIQUID.load(std::sync::atomic::Ordering::Relaxed)
}

/// Noir is on (read from disk once, then kept in memory).
pub fn noir() -> bool {
    NOIR_READ.call_once(|| {
        let l = std::fs::read_to_string(look_file()).unwrap_or_default();
        NOIR.store(l.trim() == "noir", std::sync::atomic::Ordering::Relaxed);
        LIQUID.store(l.trim() == "liquid", std::sync::atomic::Ordering::Relaxed);
    });
    NOIR.load(std::sync::atomic::Ordering::Relaxed)
}

// ---------------------------------------------------------------- text size

/// Settings > Display > Text size: (name, scale). Big display text (over 60 px, like
/// the big clock) is already sized to its card and keeps its size.
pub const TEXT_SIZES: [(&str, f32); 4] = [("Small", 0.9), ("Default", 1.0), ("Large", 1.12), ("Larger", 1.25)];
static TEXT_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn text_size_file() -> String {
    font_choice_file().replace("/font", "/textsize")
}

/// The chosen text size, as an index into TEXT_SIZES.
pub fn text_size() -> usize {
    let s = text_scale_raw();
    TEXT_SIZES.iter().position(|t| (t.1 - s).abs() < 0.001).unwrap_or(1)
}

pub fn set_text_size(i: usize) {
    let scale = TEXT_SIZES.get(i).map(|t| t.1).unwrap_or(1.0);
    let _ = std::fs::write(text_size_file(), format!("{scale}"));
    TEXT_SCALE.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

fn text_scale_raw() -> f32 {
    let b = TEXT_SCALE.load(std::sync::atomic::Ordering::Relaxed);
    if b != 0 {
        return f32::from_bits(b);
    }
    let v = std::fs::read_to_string(text_size_file()).ok().and_then(|t| t.trim().parse::<f32>().ok()).filter(|v| (0.5..2.0).contains(v)).unwrap_or(1.0);
    TEXT_SCALE.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
    v
}

/// The size text is really drawn at.
pub fn scaled(size: f32) -> f32 {
    if size > 60.0 { size } else { size * text_scale_raw() }
}

pub fn set_look(key: &str) {
    noir();
    let _ = std::fs::write(look_file(), key);
    NOIR.store(key == "noir", std::sync::atomic::Ordering::Relaxed);
    LIQUID.store(key == "liquid", std::sync::atomic::Ordering::Relaxed);
}

impl Fonts {
    /// Fonts from `dir` (bold/semibold/medium.otf), or from the chosen family's folder inside it.
    /// Script fallbacks always come from `dir`/fallback.
    pub fn load(dir: &str) -> Fonts {
        let fam = font_choice();
        let has = |d: &str| ["otf", "ttf"].iter().any(|e| std::path::Path::new(&format!("{d}/bold.{e}")).exists());
        let fam_dir = format!("{dir}/{fam}");
        let main = if fam != "sf" && has(&fam_dir) { fam_dir } else { dir.to_string() };
        let ld = |n: &str| {
            let stem = n.trim_end_matches(".otf");
            let b = std::fs::read(format!("{main}/{stem}.otf"))
                .or_else(|_| std::fs::read(format!("{main}/{stem}.ttf")))
                .or_else(|_| std::fs::read(format!("{dir}/{stem}.otf")))
                .unwrap_or_else(|_| panic!("font {n}"));
            Font::from_bytes(b, FontSettings::default()).expect("font")
        };
        let fallback = FALLBACK.iter().map(|&(a, b, n)| (a, b, n, std::cell::OnceCell::new())).collect();
        Fonts { bold: ld("bold.otf"), semi: ld("semibold.otf"), med: ld("medium.otf"), cache: HashMap::new(), dir: dir.to_string(), fallback }
    }
    fn primary(&self, f: F) -> &Font {
        match f {
            F::Bold => &self.bold,
            F::Semi => &self.semi,
            F::Med => &self.med,
        }
    }
    /// The font that has a glyph for `c`: SF Pro, else a Noto fallback for its script.
    fn font_for(&self, f: F, c: char) -> &Font {
        let p = self.primary(f);
        if c.is_whitespace() || p.lookup_glyph_index(c) != 0 {
            return p;
        }
        let u = c as u32;
        for (a, b, name, cell) in &self.fallback {
            if u < *a || u > *b {
                continue;
            }
            let pair = cell.get_or_init(|| {
                let ld = |w: &str| {
                    let bytes = std::fs::read(format!("{}/fallback/{name}-{w}.ttf", self.dir)).ok()?;
                    Font::from_bytes(bytes, FontSettings::default()).ok()
                };
                // one weight only (emoji): it serves both
                let reg = ld("regular")?;
                let bold = ld("bold").or_else(|| ld("regular"))?;
                Some((reg, bold))
            });
            if let Some((reg, bold)) = pair {
                let font = if matches!(f, F::Med) { reg } else { bold };
                if font.lookup_glyph_index(c) != 0 {
                    return font;
                }
            }
        }
        p
    }
    pub fn width(&self, f: F, size: f32, s: &str) -> f32 {
        let size = scaled(size);
        s.chars().map(|c| self.font_for(f, c).metrics(c, size).advance_width).sum()
    }
    /// Truncate with an ellipsis to fit `w`.
    pub fn fit(&self, f: F, size: f32, s: &str, w: f32) -> String {
        if self.width(f, size, s) <= w {
            return s.to_string();
        }
        let k = scaled(size);
        let ell = self.primary(f).metrics('…', k).advance_width;
        let mut acc = 0.0;
        let mut out = String::new();
        for c in s.chars() {
            let a = self.font_for(f, c).metrics(c, k).advance_width;
            if acc + a + ell > w {
                break;
            }
            acc += a;
            out.push(c);
        }
        out.trim_end().to_string() + "…"
    }
}

static MARQUEE_LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MARQUEE_START: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> = std::sync::Mutex::new(None);

pub struct Gfx {
    pub px: Pixmap,
    pub fonts: Fonts,
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Gfx {
    pub fn new(fonts: Fonts) -> Gfx {
        Gfx { px: Pixmap::new(W, H).unwrap(), fonts }
    }

    pub fn fill(&mut self, argb: u32) {
        self.px.fill(col(argb));
    }

    pub fn pill(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, argb: u32) {
        if let Some(p) = rrect(x, y, w, h, r) {
            self.px.fill_path(&p, &paint(argb), FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, argb: u32) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            self.px.fill_path(&p, &paint(argb), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// A circle outline.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, argb: u32) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            self.px.stroke_path(&p, &paint(argb), &Stroke { width, ..Default::default() }, Transform::identity(), None);
        }
    }

    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
        for i in 1..=3 {
            let i = i as f32;
            self.pill(x - 2.0 * i, y + 4.0 * i, w + 4.0 * i, h + 4.0 * i, r + 3.0 * i, (((16.0 * a) as u32) << 24) & 0xff000000);
        }
    }

    /// iOS 27 "Liquid Glass" panel over an already blurred backdrop.
    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let r = card_radius(w, h, r);
        if noir() {
            return self.noir_card(x, y, w, h, r);
        }
        if liquid() {
            return self.liquid(x, y, w, h, r);
        }
        self.shadow(x, y, w, h, r, 1.0);
        let Some(path) = rrect(x, y, w, h, r) else { return };
        self.px.fill_path(&path, &paint(0x78161619), FillRule::Winding, Transform::identity(), None);
        // top sheen
        if let Some(sh) = LinearGradient::new(
            Point::from_xy(0.0, y),
            Point::from_xy(0.0, y + h),
            vec![GradientStop::new(0.0, col(0x1effffff)), GradientStop::new(0.35, col(0x05ffffff)), GradientStop::new(1.0, col(0x00ffffff))],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            p.anti_alias = true;
            self.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
        // specular rim, bright at the top-left
        if let (Some(rim), Some(rp)) = (
            LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x + w, y + h),
                vec![GradientStop::new(0.0, col(0x80ffffff)), GradientStop::new(0.45, col(0x1fffffff)), GradientStop::new(1.0, col(0x40ffffff))],
                SpreadMode::Pad,
                Transform::identity(),
            ),
            rrect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, r - 1.0),
        ) {
            let mut p = Paint::default();
            p.shader = rim;
            p.anti_alias = true;
            self.px.stroke_path(&rp, &p, &Stroke { width: 2.0, ..Default::default() }, Transform::identity(), None);
        }
    }

    /// A Noir card: near-black, a faint lift at the top, and a thin rim that is bright at
    /// the top-left and fades around the card.
    pub fn noir_card(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let r = card_radius(w, h, r);
        let Some(path) = rrect(x, y, w, h, r) else { return };
        self.px.fill_path(&path, &paint(0xeb070708), FillRule::Winding, Transform::identity(), None);
        if let Some(sh) = LinearGradient::new(
            Point::from_xy(0.0, y),
            Point::from_xy(0.0, y + h.min(220.0)),
            vec![GradientStop::new(0.0, col(0x0dffffff)), GradientStop::new(1.0, col(0x00ffffff))],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            p.anti_alias = true;
            self.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
        if let (Some(rim), Some(rp)) = (
            LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x + w * 0.6, y + h),
                vec![
                    GradientStop::new(0.0, col(0xb3ffffff)),
                    GradientStop::new(0.25, col(0x40ffffff)),
                    GradientStop::new(0.6, col(0x14ffffff)),
                    GradientStop::new(1.0, col(0x2effffff)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ),
            rrect(x + 0.75, y + 0.75, w - 1.5, h - 1.5, r - 0.75),
        ) {
            let mut p = Paint::default();
            p.shader = rim;
            p.anti_alias = true;
            self.px.stroke_path(&rp, &p, &Stroke { width: 1.5, ..Default::default() }, Transform::identity(), None);
        }
    }

    /// A Liquid card: what is already drawn behind it, seen through clear glass that bends
    /// it at the rim (Snell's law across a dome-shaped edge band), splits the colours a
    /// little there, and catches the light on its edge and at two opposite corners. The
    /// same maths as the desktop's liquidglass shader, done on the CPU.
    pub fn liquid(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let sh = shape();
        self.shadow(x, y, w, h, r, 0.6);
        let (x0, y0) = (x.floor().max(0.0) as i32, y.floor().max(0.0) as i32);
        let (x1, y1) = (((x + w).ceil() as i32).min(W as i32), ((y + h).ceil() as i32).min(H as i32));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (rw, rh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        // what is behind the card, copied (and blurred, if asked) so the card reads it
        let mut src = Pixmap::new(rw as u32, rh as u32).unwrap();
        {
            let sw = W as usize;
            let s = self.px.data();
            let d = src.data_mut();
            for row in 0..rh {
                let a = ((y0 as usize + row) * sw + x0 as usize) * 4;
                d[row * rw * 4..(row + 1) * rw * 4].copy_from_slice(&s[a..a + rw * 4]);
            }
        }
        if sh.blur > 0 {
            blur(&mut src, sh.blur);
        }
        let sd = src.data();
        let sample = |sx: f32, sy: f32, ch: usize| -> f32 {
            let ix = (sx.round() as i32).clamp(0, rw as i32 - 1) as usize;
            let iy = (sy.round() as i32).clamp(0, rh as i32 - 1) as usize;
            sd[(iy * rw + ix) * 4 + ch] as f32
        };
        let (bx, by) = (w / 2.0, h / 2.0);
        let (cx, cy) = (x + bx, y + by);
        let r = r.min(bx).min(by);
        let n = if r >= bx.min(by) - 0.001 { 2.0 } else { sh.smooth.max(2.0) };
        let ior = 4.0f32; // the desktop's refraction index
        let band = sh.edge.max(3.5);
        // light from the top-left; its echo at the bottom-right
        let (lx, ly) = (-bx * 1.2, -by * 1.2);
        let taper = w.max(h) * 0.7;
        let (ldx, ldy) = (-0.45f32 / 1.0062, -0.90f32 / 1.0062);
        let out = self.px.data_mut();
        for row in 0..rh {
            let py = (y0 as usize + row) as f32 + 0.5 - cy;
            for colm in 0..rw {
                let px = (x0 as usize + colm) as f32 + 0.5 - cx;
                // cheap test first: deep inside with nothing to do
                let qx = px.abs() - bx + r;
                let qy = py.abs() - by + r;
                if qx <= 0.0 && qy <= 0.0 && -(qx.max(qy) - r) > band && sh.tint <= 0.0 && sh.blur == 0 {
                    continue;
                }
                let (d, nx, ny) = sq_sdf(px, py, bx, by, r, n);
                if d > 1.5 {
                    continue;
                }
                let depth = -d;
                let (lu, lv) = (colm as f32, row as f32);
                let mut c = [0f32; 3];
                if sh.edge <= 0.0 || depth >= sh.edge {
                    for (k, v) in c.iter_mut().enumerate() {
                        *v = sample(lu, lv, k);
                    }
                } else {
                    let t = (depth / sh.edge).clamp(0.0, 1.0);
                    let sin_i = (1.0 - t) * (1.0 - t);
                    let ti = sin_i.clamp(0.0, 1.0).asin();
                    let tt = (sin_i / ior).clamp(0.0, 1.0).asin();
                    let mag = (ti - tt).tan();
                    // displacement in px (the shader's uv offset scale/size, times the size)
                    let (dx, dy) = (-nx * mag * sh.bend, -ny * mag * sh.bend);
                    let chroma = sh.fringe * sh.edge * 0.35 * (1.0 - t);
                    let (chx, chy) = (-nx * chroma, -ny * chroma);
                    c[0] = sample(lu + dx + chx, lv + dy + chy, 0);
                    c[1] = sample(lu + dx, lv + dy, 1);
                    c[2] = sample(lu + dx - chx, lv + dy - chy, 2);
                }
                // tint: towards black
                for v in c.iter_mut() {
                    *v *= 1.0 - sh.tint;
                }
                if sh.shine > 0.0 {
                    // the lip: a thin highlight right on the edge, brighter facing the light
                    let lip = 1.0 - smooth(0.0, 3.0, depth.max(0.0));
                    let facing = 0.35 + 0.65 * ((nx * ldx + ny * ldy) * 0.5 + 0.5).clamp(0.0, 1.0);
                    let mut add = lip * facing * sh.shine * 0.10;
                    // corner glints: a stroke that widens near the light and its echo
                    let p_att = (-((px - lx).powi(2) + (py - ly).powi(2)).sqrt() / taper).exp();
                    let s_att = (-((px + lx).powi(2) + (py + ly).powi(2)).sqrt() / taper).exp() * 0.65;
                    let tpx = p_att.max(s_att) * 3.0;
                    let stroke = 1.0 - smooth(tpx - 2.0, tpx, depth);
                    add += stroke * sh.shine * 0.55;
                    c[0] += 255.0 * add;
                    c[1] += 255.0 * add * 0.98;
                    c[2] += 255.0 * add * 0.94;
                }
                // ~1 px soft silhouette over what is there
                let mask = 1.0 - smooth(-0.5, 0.5, d);
                let o = (((y0 as usize + row) * W as usize) + x0 as usize + colm) * 4;
                for k in 0..3 {
                    let v = c[k].min(255.0) * mask + out[o + k] as f32 * (1.0 - mask);
                    out[o + k] = v as u8;
                }
            }
        }
    }

    /// Image scaled to fill the rect with rounded corners (aspect: cover).
    pub fn image(&mut self, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, alpha: f32) {
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let s = (w / iw).max(h / ih);
        let tx = x + (w - iw * s) / 2.0;
        let ty = y + (h - ih * s) / 2.0;
        let shader = Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, alpha, Transform::from_row(s, 0.0, 0.0, s, tx, ty));
        let mut p = Paint::default();
        p.shader = shader;
        p.anti_alias = true;
        if let Some(path) = rrect(x, y, w, h, r) {
            self.px.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn blit(&mut self, img: &Pixmap) {
        self.px.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            self.px.fill_rect(r, &paint(argb), Transform::identity(), None);
        }
    }

    /// Draw text with baseline at y. Returns the advance width.
    pub fn text(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, argb: u32, align: Align) -> f32 {
        self.text_in(f, size, s, x, y, argb, align, None)
    }

    /// Text that fits in w is drawn as usual; longer text scrolls sideways (a marquee),
    /// pausing at the start each time round. Returns the width used.
    pub fn marquee(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, w: f32, argb: u32, align: Align) -> f32 {
        let tw = self.fonts.width(f, size, s);
        if tw <= w {
            return self.text(f, size, s, x, y, argb, align);
        }
        let left = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        // each title starts from the beginning when it first appears
        let started = {
            let mut m = MARQUEE_START.lock().unwrap();
            let m = m.get_or_insert_with(std::collections::HashMap::new);
            if m.len() > 32 {
                m.clear();
            }
            *m.entry(s.to_string()).or_insert_with(std::time::Instant::now)
        };
        let gap = size * 2.0;
        let period = tw + gap;
        let (pause, speed) = (2.0f32, 45.0f32);
        let cycle = pause + period / speed;
        let ph = started.elapsed().as_secs_f32() % cycle;
        let off = if ph < pause { 0.0 } else { (ph - pause) * speed };
        MARQUEE_LIVE.store(true, std::sync::atomic::Ordering::Relaxed);
        let clip = Some((left, left + w));
        self.text_in(f, size, s, left - off, y, argb, Align::Left, clip);
        self.text_in(f, size, s, left - off + period, y, argb, Align::Left, clip);
        w
    }

    /// True if a marquee was drawn since the last `marquee_reset` (keep redrawing).
    pub fn marquee_live() -> bool {
        MARQUEE_LIVE.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn marquee_reset() {
        MARQUEE_LIVE.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    /// Text, optionally clipped to x0..x1 with soft faded edges.
    #[allow(clippy::too_many_arguments)]
    fn text_in(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, argb: u32, align: Align, clip: Option<(f32, f32)>) -> f32 {
        let w = self.fonts.width(f, size, s);
        let (cx0, cx1) = clip.map(|(a, b)| (a.round() as i32, b.round() as i32)).unwrap_or((i32::MIN, i32::MAX));
        let fade = 18i32;
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let (cr, cg, cb, ca) = ((argb >> 16) & 255, (argb >> 8) & 255, argb & 255, argb >> 24);
        let pw = self.px.width() as i32;
        let ph = self.px.height() as i32;
        let key_f = f as u8;
        let rsize = scaled(size);
        let sz = (rsize * 4.0) as u32;
        for c in s.chars() {
            let key = (key_f, c, sz);
            if !self.fonts.cache.contains_key(&key) {
                let g = self.fonts.font_for(f, c).rasterize(c, rsize);
                self.fonts.cache.insert(key, g);
            }
            let (m, cov) = &self.fonts.cache[&key];
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (y - m.height as f32 - m.ymin as f32).round() as i32;
            let data = self.px.data_mut();
            for row in 0..m.height as i32 {
                let py = gy + row;
                if py < 0 || py >= ph {
                    continue;
                }
                for colx in 0..m.width as i32 {
                    let pxx = gx + colx;
                    if pxx < 0 || pxx >= pw || pxx < cx0 || pxx >= cx1 {
                        continue;
                    }
                    let mut a = cov[(row * m.width as i32 + colx) as usize] as u32 * ca / 255;
                    if clip.is_some() {
                        let edge = (pxx - cx0).min(cx1 - 1 - pxx);
                        if edge < fade {
                            a = a * edge.max(0) as u32 / fade as u32;
                        }
                    }
                    if a == 0 {
                        continue;
                    }
                    let i = ((py * pw + pxx) * 4) as usize;
                    let ia = 255 - a;
                    // premultiplied source-over
                    data[i] = ((cr * a + data[i] as u32 * ia) / 255) as u8;
                    data[i + 1] = ((cg * a + data[i + 1] as u32 * ia) / 255) as u8;
                    data[i + 2] = ((cb * a + data[i + 2] as u32 * ia) / 255) as u8;
                    data[i + 3] = (a + data[i + 3] as u32 * ia / 255) as u8;
                }
            }
            pen += m.advance_width;
        }
        w
    }

    /// Screenshot support: `touch /tmp/saranpod_shot` and the next frame is saved
    /// to /tmp/saranpod_shot.png (for previews over SSH).
    pub fn maybe_shot(&self) -> bool {
        if std::fs::remove_file("/tmp/saranpod_shot").is_err() {
            return false;
        }
        let mut buf = self.px.data().to_vec();
        for p in buf.chunks_exact_mut(4) {
            p[3] = 255;
        }
        if let Some(img) = image::RgbaImage::from_raw(self.px.width(), self.px.height(), buf) {
            let _ = img.save_with_format("/tmp/saranpod_shot.png", image::ImageFormat::Png);
        }
        true
    }

    pub fn shot_pending() -> bool {
        std::path::Path::new("/tmp/saranpod_shot").exists()
    }

    pub fn fit(&self, f: F, size: f32, s: &str, w: f32) -> String {
        self.fonts.fit(f, size, s, w)
    }

    // ---- icons (vector, drawn at centre cx, cy with size s)

    /// Apple-style focus: a soft white halo plus a crisp white outline around a rounded rect.
    /// The focus outline for a glass card: the same corners as the card (Shape settings).
    pub fn focus_card(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let r = card_radius(w, h, r);
        self.focus(x, y, w, h, r);
    }

    pub fn focus(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        for (k, a) in [(10.0f32, 0x0cu32), (6.0, 0x14), (3.0, 0x22)] {
            if let Some(p) = rrect(x - k, y - k, w + 2.0 * k, h + 2.0 * k, r + k) {
                self.px.fill_path(&p, &paint(a << 24 | 0xffffff), FillRule::Winding, Transform::identity(), None);
            }
        }
        if let Some(p) = rrect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, r + 2.0) {
            self.px.stroke_path(&p, &paint(0xf2ffffff), &Stroke { width: 3.0, ..Default::default() }, Transform::identity(), None);
        }
    }

    fn fill_path(&mut self, pb: PathBuilder, argb: u32) {
        if let Some(p) = pb.finish() {
            self.px.fill_path(&p, &paint(argb), FillRule::Winding, Transform::identity(), None);
        }
    }
    fn stroke(&mut self, pb: PathBuilder, w: f32, argb: u32) {
        if let Some(p) = pb.finish() {
            let st = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.px.stroke_path(&p, &paint(argb), &st, Transform::identity(), None);
        }
    }

    pub fn play(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        let mut pb = PathBuilder::new();
        let h = s * 0.5;
        pb.move_to(cx - h * 0.75, cy - h);
        pb.line_to(cx + h, cy);
        pb.line_to(cx - h * 0.75, cy + h);
        pb.close();
        self.fill_path(pb, c);
    }
    pub fn pause(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        let w = s * 0.26;
        self.pill(cx - s * 0.36, cy - s / 2.0, w, s, w * 0.3, c);
        self.pill(cx + s * 0.1, cy - s / 2.0, w, s, w * 0.3, c);
    }
    pub fn skip(&mut self, cx: f32, cy: f32, s: f32, c: u32, fwd: bool) {
        let d = if fwd { 1.0 } else { -1.0 };
        for k in [0.0, 1.0] {
            let ox = cx + d * (k * s * 0.5 - s * 0.25);
            let mut pb = PathBuilder::new();
            pb.move_to(ox - d * s * 0.25, cy - s * 0.32);
            pb.line_to(ox + d * s * 0.25, cy);
            pb.line_to(ox - d * s * 0.25, cy + s * 0.32);
            pb.close();
            self.fill_path(pb, c);
        }
    }
    /// Open arrowhead pointing "up", "down", "left" or "right", `s` = size.
    pub fn arrow(&mut self, cx: f32, cy: f32, s: f32, c: u32, dir: &str) {
        let (ax, ay) = match dir {
            "up" => (0.0, -1.0),
            "down" => (0.0, 1.0),
            "left" => (-1.0, 0.0),
            _ => (1.0, 0.0),
        };
        // tip at +dir, arms back and to the sides
        let (px, py) = (-ay, ax);
        let h = s * 0.45;
        let mut pb = PathBuilder::new();
        pb.move_to(cx - ax * h * 0.6 + px * h, cy - ay * h * 0.6 + py * h);
        pb.line_to(cx + ax * h * 0.6, cy + ay * h * 0.6);
        pb.line_to(cx - ax * h * 0.6 - px * h, cy - ay * h * 0.6 - py * h);
        self.stroke(pb, (s * 0.16).max(2.5), c);
    }

    pub fn chevron(&mut self, cx: f32, cy: f32, c: u32) {
        let mut pb = PathBuilder::new();
        pb.move_to(cx - 4.0, cy - 9.0);
        pb.line_to(cx + 4.0, cy);
        pb.line_to(cx - 4.0, cy + 9.0);
        self.stroke(pb, 3.5, c);
    }
    pub fn note(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        let mut pb = PathBuilder::new();
        pb.move_to(cx - s * 0.18, cy + s * 0.28);
        pb.line_to(cx - s * 0.18, cy - s * 0.38);
        pb.line_to(cx + s * 0.32, cy - s * 0.48);
        pb.line_to(cx + s * 0.32, cy + s * 0.2);
        self.stroke(pb, s * 0.09, c);
        self.circle(cx - s * 0.3, cy + s * 0.3, s * 0.14, c);
        self.circle(cx + s * 0.2, cy + s * 0.22, s * 0.14, c);
    }
    pub fn heart(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        let mut pb = PathBuilder::new();
        let r = s * 0.25;
        pb.move_to(cx, cy + s * 0.42);
        pb.cubic_to(cx - s * 0.6, cy, cx - s * 0.5, cy - s * 0.45, cx - r * 0.2, cy - s * 0.3);
        pb.line_to(cx, cy - s * 0.18);
        pb.line_to(cx + r * 0.2, cy - s * 0.3);
        pb.cubic_to(cx + s * 0.5, cy - s * 0.45, cx + s * 0.6, cy, cx, cy + s * 0.42);
        pb.close();
        self.fill_path(pb, c);
    }
    pub fn glyph(&mut self, name: &str, cx: f32, cy: f32, s: f32, c: u32) {
        match name {
            "playlist" => {
                for i in 0..3 {
                    let y = cy - s * 0.3 + i as f32 * s * 0.28;
                    self.pill(cx - s * 0.42, y - s * 0.045, s * (if i == 2 { 0.45 } else { 0.7 }), s * 0.09, s * 0.045, c);
                }
                self.note(cx + s * 0.25, cy + s * 0.18, s * 0.55, c);
            }
            "artist" => {
                self.circle(cx, cy - s * 0.18, s * 0.2, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.38, cy + s * 0.42);
                pb.cubic_to(cx - s * 0.38, cy + s * 0.05, cx + s * 0.38, cy + s * 0.05, cx + s * 0.38, cy + s * 0.42);
                pb.close();
                self.fill_path(pb, c);
            }
            "album" => {
                let r = s * 0.42;
                if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
                    let st = Stroke { width: s * 0.08, ..Default::default() };
                    self.px.stroke_path(&p, &paint(c), &st, Transform::identity(), None);
                }
                self.circle(cx, cy, s * 0.1, c);
            }
            "recent" => {
                if let Some(p) = PathBuilder::from_circle(cx, cy, s * 0.4) {
                    let st = Stroke { width: s * 0.08, ..Default::default() };
                    self.px.stroke_path(&p, &paint(c), &st, Transform::identity(), None);
                }
                let mut pb = PathBuilder::new();
                pb.move_to(cx, cy - s * 0.22);
                pb.line_to(cx, cy);
                pb.line_to(cx + s * 0.16, cy + s * 0.12);
                self.stroke(pb, s * 0.08, c);
            }
            "heart" => self.heart(cx, cy, s * 0.9, c),
            "shuffle" => {
                let w = s * 0.08;
                let mut a = PathBuilder::new();
                a.move_to(cx - s * 0.42, cy - s * 0.22);
                a.cubic_to(cx - s * 0.05, cy - s * 0.22, cx + s * 0.05, cy + s * 0.22, cx + s * 0.38, cy + s * 0.22);
                self.stroke(a, w, c);
                let mut b = PathBuilder::new();
                b.move_to(cx - s * 0.42, cy + s * 0.22);
                b.cubic_to(cx - s * 0.05, cy + s * 0.22, cx + s * 0.05, cy - s * 0.22, cx + s * 0.38, cy - s * 0.22);
                self.stroke(b, w, c);
                for sy in [-1.0f32, 1.0] {
                    let mut t = PathBuilder::new();
                    t.move_to(cx + s * 0.3, cy + sy * s * 0.22 - s * 0.1);
                    t.line_to(cx + s * 0.44, cy + sy * s * 0.22);
                    t.line_to(cx + s * 0.3, cy + sy * s * 0.22 + s * 0.1);
                    self.stroke(t, w, c);
                }
            }
            "now" => {
                for (i, h) in [0.5f32, 0.9, 0.65, 0.35].iter().enumerate() {
                    let x = cx - s * 0.36 + i as f32 * s * 0.24;
                    self.pill(x - s * 0.06, cy - s * h / 2.0, s * 0.12, s * h, s * 0.06, c);
                }
            }
            "speaker" => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.4, cy - s * 0.14);
                pb.line_to(cx - s * 0.2, cy - s * 0.14);
                pb.line_to(cx + s * 0.05, cy - s * 0.38);
                pb.line_to(cx + s * 0.05, cy + s * 0.38);
                pb.line_to(cx - s * 0.2, cy + s * 0.14);
                pb.line_to(cx - s * 0.4, cy + s * 0.14);
                pb.close();
                self.fill_path(pb, c);
            }
            "apps" => {
                for k in 0..4 {
                    let (ox, oy) = ((k % 2) as f32, (k / 2) as f32);
                    self.pill(cx - s * 0.42 + ox * s * 0.46, cy - s * 0.42 + oy * s * 0.46, s * 0.38, s * 0.38, s * 0.1, c);
                }
            }
            "games" => {
                self.pill(cx - s * 0.48, cy - s * 0.26, s * 0.96, s * 0.52, s * 0.26, c);
                let bg = 0xff1c1c20;
                self.pill(cx - s * 0.32, cy - s * 0.04, s * 0.22, s * 0.08, s * 0.03, bg);
                self.pill(cx - s * 0.25, cy - s * 0.11, s * 0.08, s * 0.22, s * 0.03, bg);
                self.circle(cx + s * 0.2, cy - s * 0.06, s * 0.055, bg);
                self.circle(cx + s * 0.3, cy + s * 0.06, s * 0.055, bg);
            }
            "power" | "restart" => {
                let r = s * 0.36;
                let mut pb = PathBuilder::new();
                let (a0, a1) = (-1.1f32 - std::f32::consts::FRAC_PI_2 + 0.0, 4.25f32 - std::f32::consts::FRAC_PI_2);
                let a0 = if name == "power" { -std::f32::consts::FRAC_PI_2 + 0.55 } else { a0 + 1.2 };
                let a1 = if name == "power" { 3.0 * std::f32::consts::FRAC_PI_2 - 0.55 } else { a1 + 0.9 };
                pb.move_to(cx + r * a0.cos(), cy + r * a0.sin());
                for k in 1..=20 {
                    let a = a0 + (a1 - a0) * k as f32 / 20.0;
                    pb.line_to(cx + r * a.cos(), cy + r * a.sin());
                }
                self.stroke(pb, s * 0.09, c);
                if name == "power" {
                    let mut l = PathBuilder::new();
                    l.move_to(cx, cy - s * 0.46);
                    l.line_to(cx, cy - s * 0.08);
                    self.stroke(l, s * 0.09, c);
                } else {
                    let (ex, ey) = (cx + r * a1.cos(), cy + r * a1.sin());
                    self.circle(ex, ey, s * 0.09, c);
                }
            }
            "gear" => {
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::TAU / 8.0;
                    let (dx, dy) = (a.cos(), a.sin());
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx + dx * s * 0.28, cy + dy * s * 0.28);
                    pb.line_to(cx + dx * s * 0.46, cy + dy * s * 0.46);
                    self.stroke(pb, s * 0.14, c);
                }
                self.circle(cx, cy, s * 0.32, c);
                self.circle(cx, cy, s * 0.12, 0xff1c1c20);
            }
            "sliders" => {
                for (k, kx) in [(-1.0f32, 0.15f32), (1.0, -0.15)] {
                    let y = cy + k * s * 0.2;
                    self.pill(cx - s * 0.44, y - s * 0.05, s * 0.88, s * 0.1, s * 0.05, c);
                    self.circle(cx + kx * s * 1.6, y, s * 0.14, c);
                }
            }
            "sun" => {
                self.circle(cx, cy, s * 0.2, c);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::TAU / 8.0;
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx + a.cos() * s * 0.32, cy + a.sin() * s * 0.32);
                    pb.line_to(cx + a.cos() * s * 0.44, cy + a.sin() * s * 0.44);
                    self.stroke(pb, s * 0.08, c);
                }
            }
            "wifi" => self.wifi(cx, cy + s * 0.12, true, c),
            "bolt" => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx + s * 0.08, cy - s * 0.46);
                pb.line_to(cx - s * 0.26, cy + s * 0.06);
                pb.line_to(cx - s * 0.02, cy + s * 0.06);
                pb.line_to(cx - s * 0.1, cy + s * 0.46);
                pb.line_to(cx + s * 0.26, cy - s * 0.08);
                pb.line_to(cx + s * 0.02, cy - s * 0.08);
                pb.close();
                self.fill_path(pb, c);
            }
            "palette" => {
                self.circle(cx, cy, s * 0.42, c);
                for (dx, dy) in [(-0.18f32, -0.14f32), (0.06, -0.24), (0.24, -0.06), (-0.22, 0.1)] {
                    self.circle(cx + dx * s, cy + dy * s, s * 0.07, 0xff1c1c20);
                }
            }
            "photo" => {
                self.pill(cx - s * 0.44, cy - s * 0.34, s * 0.88, s * 0.68, s * 0.12, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.36, cy + s * 0.26);
                pb.line_to(cx - s * 0.08, cy - s * 0.06);
                pb.line_to(cx + s * 0.08, cy + s * 0.1);
                pb.line_to(cx + s * 0.18, cy);
                pb.line_to(cx + s * 0.36, cy + s * 0.26);
                pb.close();
                self.fill_path(pb, 0xff1c1c20);
                self.circle(cx + s * 0.2, cy - s * 0.16, s * 0.07, 0xff1c1c20);
            }
            "search" => {
                self.arc(cx - s * 0.08, cy - s * 0.08, s * 0.26, 0.0, std::f32::consts::TAU, s * 0.1, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx + s * 0.12, cy + s * 0.12);
                pb.line_to(cx + s * 0.36, cy + s * 0.36);
                self.stroke(pb, s * 0.11, c);
            }
            "plus" => {
                self.pill(cx - s * 0.32, cy - s * 0.05, s * 0.64, s * 0.1, s * 0.05, c);
                self.pill(cx - s * 0.05, cy - s * 0.32, s * 0.1, s * 0.64, s * 0.05, c);
            }
            "moon" => {
                // crescent: a disc with a second disc cut out of it
                let sz = s.ceil() as u32 + 4;
                if let Some(mut pm) = Pixmap::new(sz, sz) {
                    let o = sz as f32 / 2.0;
                    let mut p = paint(c);
                    if let Some(path) = PathBuilder::from_circle(o, o, s * 0.36) {
                        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
                    }
                    p.blend_mode = BlendMode::Clear;
                    if let Some(path) = PathBuilder::from_circle(o + s * 0.2, o - s * 0.16, s * 0.3) {
                        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
                    }
                    self.px.draw_pixmap((cx - o) as i32, (cy - o) as i32, pm.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                }
            }
            "earbuds" => {
                // two buds: a round head with a stem, mirrored
                for side in [-1.0f32, 1.0] {
                    let bx = cx + side * s * 0.2;
                    self.circle(bx, cy - s * 0.12, s * 0.15, c);
                    self.pill(bx - s * 0.05 + side * s * 0.04, cy - s * 0.1, s * 0.1, s * 0.42, s * 0.05, c);
                }
            }
            "car" => {
                // body, cabin and two wheels
                self.pill(cx - s * 0.42, cy - s * 0.04, s * 0.84, s * 0.26, s * 0.08, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.28, cy - s * 0.02);
                pb.line_to(cx - s * 0.18, cy - s * 0.24);
                pb.line_to(cx + s * 0.18, cy - s * 0.24);
                pb.line_to(cx + s * 0.28, cy - s * 0.02);
                pb.close();
                self.fill_path(pb, c);
                for wx in [-0.24f32, 0.24] {
                    self.circle(cx + s * wx, cy + s * 0.24, s * 0.1, c);
                }
            }
            "headphones" => {
                let mut pb = PathBuilder::new();
                let r = s * 0.36;
                let n = 16;
                for k in 0..=n {
                    let a = std::f32::consts::PI + std::f32::consts::PI * k as f32 / n as f32;
                    let (px, py) = (cx + r * a.cos(), cy + s * 0.04 + r * a.sin());
                    if k == 0 { pb.move_to(px, py) } else { pb.line_to(px, py) }
                }
                self.stroke(pb, s * 0.09, c);
                self.pill(cx - r - s * 0.07, cy, s * 0.2, s * 0.34, s * 0.07, c);
                self.pill(cx + r - s * 0.13, cy, s * 0.2, s * 0.34, s * 0.07, c);
            }
            "bluetooth" => {
                let mut pb = PathBuilder::new();
                let (u, v) = (s * 0.2, s * 0.42);
                pb.move_to(cx - u, cy - v * 0.5);
                pb.line_to(cx + u, cy + v * 0.5);
                pb.line_to(cx, cy + v);
                pb.line_to(cx, cy - v);
                pb.line_to(cx + u, cy - v * 0.5);
                pb.line_to(cx - u, cy + v * 0.5);
                self.stroke(pb, s * 0.09, c);
            }
            "usb" => {
                self.pill(cx - s * 0.05, cy - s * 0.4, s * 0.1, s * 0.75, s * 0.05, c);
                self.circle(cx, cy + s * 0.38, s * 0.1, c);
                self.pill(cx - s * 0.3, cy - s * 0.1, s * 0.6, s * 0.09, s * 0.045, c);
            }
            "info" => {
                self.circle(cx, cy, s * 0.42, c);
                self.pill(cx - s * 0.05, cy - s * 0.06, s * 0.1, s * 0.3, s * 0.05, 0xff1c1c20);
                self.circle(cx, cy - s * 0.2, s * 0.06, 0xff1c1c20);
            }
            "dot" => self.circle(cx, cy, s * 0.22, c),
            "tv" => {
                let (w, h) = (s * 0.9, s * 0.58);
                let mut pb = PathBuilder::new();
                pb.push_rect(Rect::from_xywh(cx - w / 2.0, cy - h / 2.0 - s * 0.06, w, h).unwrap_or(Rect::from_xywh(0.0, 0.0, 1.0, 1.0).unwrap()));
                self.stroke(pb, s * 0.09, c);
                self.pill(cx - s * 0.22, cy + h / 2.0 + s * 0.04, s * 0.44, s * 0.08, s * 0.04, c);
            }
            "phone" => {
                let (w, h) = (s * 0.48, s * 0.86);
                if let Some(p) = rrect(cx - w / 2.0, cy - h / 2.0, w, h, s * 0.1) {
                    self.px.stroke_path(&p, &paint(c), &Stroke { width: s * 0.09, ..Default::default() }, Transform::identity(), None);
                }
                self.pill(cx - s * 0.08, cy - h / 2.0 + s * 0.1, s * 0.16, s * 0.05, s * 0.025, c);
            }
            "laptop" => {
                let (w, h) = (s * 0.72, s * 0.46);
                if let Some(p) = rrect(cx - w / 2.0, cy - h / 2.0 - s * 0.1, w, h, s * 0.06) {
                    self.px.stroke_path(&p, &paint(c), &Stroke { width: s * 0.09, ..Default::default() }, Transform::identity(), None);
                }
                self.pill(cx - s * 0.48, cy + h / 2.0 - s * 0.02, s * 0.96, s * 0.1, s * 0.05, c);
            }
            "book" => {
                for d in [-1.0f32, 1.0] {
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx, cy - s * 0.3);
                    pb.quad_to(cx + d * s * 0.2, cy - s * 0.4, cx + d * s * 0.44, cy - s * 0.34);
                    pb.line_to(cx + d * s * 0.44, cy + s * 0.32);
                    pb.quad_to(cx + d * s * 0.2, cy + s * 0.26, cx, cy + s * 0.36);
                    pb.close();
                    self.fill_path(pb, c);
                }
            }
            "server" => {
                for i in 0..3 {
                    let y = cy - s * 0.36 + i as f32 * s * 0.26;
                    self.pill(cx - s * 0.4, y, s * 0.8, s * 0.2, s * 0.06, c);
                    self.circle(cx + s * 0.26, y + s * 0.1, s * 0.035, 0xff1c1c20);
                }
            }
            "gamepad" => {
                self.pill(cx - s * 0.46, cy - s * 0.22, s * 0.92, s * 0.48, s * 0.22, c);
                self.pill(cx - s * 0.32, cy - s * 0.03, s * 0.2, s * 0.06, s * 0.03, 0xff1c1c20);
                self.pill(cx - s * 0.25, cy - s * 0.1, s * 0.06, s * 0.2, s * 0.03, 0xff1c1c20);
                self.circle(cx + s * 0.18, cy - s * 0.02, s * 0.05, 0xff1c1c20);
                self.circle(cx + s * 0.29, cy + s * 0.07, s * 0.05, 0xff1c1c20);
            }
            "remote" => {
                let (w, h) = (s * 0.42, s * 0.9);
                self.pill(cx - w / 2.0, cy - h / 2.0, w, h, w / 2.0, c);
                self.circle(cx, cy - s * 0.2, s * 0.12, 0xff1c1c20);
                self.circle(cx, cy - s * 0.2, s * 0.05, c);
                self.circle(cx, cy + s * 0.08, s * 0.04, 0xff1c1c20);
                self.circle(cx, cy + s * 0.22, s * 0.04, 0xff1c1c20);
            }
            "memo" => {
                let (w, h) = (s * 0.7, s * 0.82);
                self.pill(cx - w / 2.0, cy - h / 2.0, w, h, s * 0.12, c);
                for i in 0..3 {
                    let lw = if i == 2 { w * 0.4 } else { w * 0.64 };
                    self.pill(cx - w * 0.32, cy - h * 0.22 + i as f32 * h * 0.22, lw, s * 0.07, s * 0.035, 0xff1c1c20);
                }
            }
            "sparkle" => {
                // eight soft rays (used for the AI assistant app)
                for k in 0..8 {
                    let th = std::f32::consts::TAU * k as f32 / 8.0 + 0.2;
                    let len = if k % 2 == 0 { s * 0.46 } else { s * 0.34 };
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx, cy);
                    pb.line_to(cx + th.cos() * len, cy + th.sin() * len);
                    self.stroke(pb, s * 0.13, c);
                }
            }
            "check" => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.3, cy);
                pb.line_to(cx - s * 0.08, cy + s * 0.24);
                pb.line_to(cx + s * 0.32, cy - s * 0.24);
                self.stroke(pb, s * 0.13, c);
            }
            "xmark" => {
                for d in [-1.0f32, 1.0] {
                    let mut pb = PathBuilder::new();
                    pb.move_to(cx - s * 0.26, cy - d * s * 0.26);
                    pb.line_to(cx + s * 0.26, cy + d * s * 0.26);
                    self.stroke(pb, s * 0.13, c);
                }
            }
            "down" | "up" => {
                let d = if name == "down" { 1.0 } else { -1.0 };
                self.pill(cx - s * 0.05, cy - s * 0.32, s * 0.1, s * 0.6, s * 0.05, c);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - s * 0.26, cy + d * s * 0.06);
                pb.line_to(cx, cy + d * s * 0.34);
                pb.line_to(cx + s * 0.26, cy + d * s * 0.06);
                self.stroke(pb, s * 0.1, c);
            }
            _ => self.note(cx, cy, s, c),
        }
    }

    /// Arc from angle a0 to a1 (radians, 0 = 3 o'clock, clockwise).
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, w: f32, c: u32) {
        let mut pb = PathBuilder::new();
        let n = (((a1 - a0).abs() * r / 6.0) as usize).max(8);
        pb.move_to(cx + r * a0.cos(), cy + r * a0.sin());
        for k in 1..=n {
            let a = a0 + (a1 - a0) * k as f32 / n as f32;
            pb.line_to(cx + r * a.cos(), cy + r * a.sin());
        }
        self.stroke(pb, w, c);
    }

    // ---- status: wifi + battery
    /// iOS Wi-Fi: a pie wedge and two curved bands, filled. (cx, cy) = centre of the glyph.
    pub fn wifi(&mut self, cx: f32, cy: f32, on: bool, c: u32) {
        let dim = (c & 0x00ffffff) | 0x55000000;
        let col = if on { c } else { dim };
        let ay = cy + 10.0; // apex
        let (a0, a1) = (-2.36f32, -0.785f32);
        let arc = |pb: &mut PathBuilder, r: f32, from: f32, to: f32| {
            let n = 14;
            for k in 0..=n {
                let a = from + (to - from) * k as f32 / n as f32;
                pb.line_to(cx + r * a.cos(), ay + r * a.sin());
            }
        };
        // pie
        let mut pb = PathBuilder::new();
        pb.move_to(cx, ay);
        arc(&mut pb, 7.0, a0, a1);
        pb.close();
        self.fill_path(pb, col);
        for (r0, r1) in [(10.0f32, 14.5f32), (17.5, 22.0)] {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r1 * a0.cos(), ay + r1 * a0.sin());
            arc(&mut pb, r1, a0, a1);
            arc(&mut pb, r0, a1, a0);
            pb.close();
            self.fill_path(pb, col);
        }
    }

    /// iOS battery with the percentage inside. x = left edge, cy = vertical centre.
    pub fn battery(&mut self, x: f32, cy: f32, pct: u32, charging: bool, c: u32) {
        let (w, h) = (50.0f32, 24.0f32);
        let y = cy - h / 2.0;
        self.pill(x, y, w, h, 7.5, (c & 0x00ffffff) | 0x59000000);
        let fill = if charging { 0xff34c759 } else if pct <= 20 { 0xffff3b30 } else { c };
        let fw = (w * pct.min(100) as f32 / 100.0).max(8.0);
        if let Some(p) = rrect(x, y, w, h, 7.5) {
            // clip the level to the battery shape
            let mut mask = Mask::new(self.px.width(), self.px.height()).unwrap();
            mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
            if let Some(r) = Rect::from_xywh(x, y, fw, h) {
                self.px.fill_rect(r, &paint(fill), Transform::identity(), Some(&mask));
            }
        }
        self.pill(x + w + 2.5, cy - 4.5, 3.5, 9.0, 1.75, (c & 0x00ffffff) | 0x66000000);
        // digits like iOS: dark over the filled part, white over the empty part
        let t = pct.min(100).to_string();
        let on_fill = if !charging && pct <= 20 { 0xffffffff } else { 0xff000000 };
        let tw = self.fonts.width(F::Bold, 17.0, &t);
        let bolt = if charging { 9.0 } else { 0.0 };
        let tx = x + w / 2.0 - (tw + bolt) / 2.0;
        let draw = |g: &mut Gfx, tc: u32| {
            g.text(F::Bold, 17.0, &t, tx, cy + 6.0, tc, Align::Left);
            if charging {
                g.glyph("bolt", tx + tw + 5.0, cy, 13.0, tc);
            }
        };
        draw(self, c);
        let (pw, ph) = (self.px.width() as i32, self.px.height() as i32);
        let (rx0, ry0, rx1, ry1) = ((x as i32).max(0), (y as i32).max(0), ((x + w) as i32 + 1).min(pw), ((y + h) as i32 + 1).min(ph));
        let saved: Vec<u8> = (ry0..ry1).flat_map(|yy| self.px.data()[((yy * pw + rx0) * 4) as usize..((yy * pw + rx1) * 4) as usize].to_vec()).collect();
        draw(self, on_fill);
        let split = (x + fw) as i32;
        let row = ((rx1 - rx0) * 4) as usize;
        for (k, yy) in (ry0..ry1).enumerate() {
            for xx in split.max(rx0)..rx1 {
                let di = ((yy * pw + xx) * 4) as usize;
                let si = k * row + ((xx - rx0) * 4) as usize;
                self.px.data_mut()[di..di + 4].copy_from_slice(&saved[si..si + 4]);
            }
        }
    }

    /// Vertical gradient rectangle (top colour → bottom colour), smooth.
    pub fn vgradient(&mut self, x: f32, y: f32, w: f32, h: f32, top: u32, bottom: u32) {
        if let (Some(r), Some(sh)) = (
            Rect::from_xywh(x, y, w, h),
            LinearGradient::new(Point::from_xy(x, y), Point::from_xy(x, y + h), vec![GradientStop::new(0.0, col(top)), GradientStop::new(1.0, col(bottom))], SpreadMode::Pad, Transform::identity()),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            self.px.fill_rect(r, &p, Transform::identity(), None);
        }
    }

    pub fn hgradient(&mut self, x: f32, y: f32, w: f32, h: f32, left: u32, right: u32) {
        if let (Some(r), Some(sh)) = (
            Rect::from_xywh(x, y, w, h),
            LinearGradient::new(Point::from_xy(x, y), Point::from_xy(x + w, y), vec![GradientStop::new(0.0, col(left)), GradientStop::new(1.0, col(right))], SpreadMode::Pad, Transform::identity()),
        ) {
            let mut p = Paint::default();
            p.shader = sh;
            self.px.fill_rect(r, &p, Transform::identity(), None);
        }
    }

    /// Open polyline (round caps).
    pub fn line(&mut self, pts: &[(f32, f32)], w: f32, c: u32) {
        let mut pb = PathBuilder::new();
        for (k, (x, y)) in pts.iter().enumerate() {
            if k == 0 { pb.move_to(*x, *y) } else { pb.line_to(*x, *y) }
        }
        self.stroke(pb, w, c);
    }

    /// Filled polygon.
    pub fn polygon(&mut self, pts: &[(f32, f32)], c: u32) {
        let mut pb = PathBuilder::new();
        for (k, (x, y)) in pts.iter().enumerate() {
            if k == 0 { pb.move_to(*x, *y) } else { pb.line_to(*x, *y) }
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let mut pt = paint(c);
            pt.anti_alias = true;
            self.px.fill_path(&path, &pt, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Square artwork that melts into the background: fades out over the right `fr`
    /// and bottom `fb` fractions (and a little at the top), like the iPod "Saran" screen.
    pub fn faded_art(&mut self, img: &Pixmap, x: f32, y: f32, s: f32, fr: f32, fb: f32) {
        let n = s.max(1.0) as u32;
        let Some(mut tmp) = Pixmap::new(n, n) else { return };
        let k = s / (img.width() as f32).min(img.height() as f32);
        let ox = (s - img.width() as f32 * k) / 2.0;
        let oy = (s - img.height() as f32 * k) / 2.0;
        let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        tmp.draw_pixmap(0, 0, img.as_ref(), &pp, Transform::from_row(k, 0.0, 0.0, k, ox, oy), None);
        let fade = |tmp: &mut Pixmap, a: Point, b: Point, stops: Vec<GradientStop>| {
            if let (Some(r), Some(sh)) = (Rect::from_xywh(0.0, 0.0, s, s), LinearGradient::new(a, b, stops, SpreadMode::Pad, Transform::identity())) {
                let mut p = Paint::default();
                p.shader = sh;
                p.blend_mode = tiny_skia::BlendMode::DestinationIn;
                tmp.fill_rect(r, &p, Transform::identity(), None);
            }
        };
        let o = col(0xffffffff);
        let z = col(0x00ffffff);
        fade(&mut tmp, Point::from_xy(0.0, 0.0), Point::from_xy(s, 0.0), vec![GradientStop::new(0.0, o), GradientStop::new(1.0 - fr, o), GradientStop::new(1.0, z)]);
        fade(&mut tmp, Point::from_xy(0.0, 0.0), Point::from_xy(0.0, s), vec![GradientStop::new(0.0, z), GradientStop::new(0.08, o), GradientStop::new(1.0 - fb, o), GradientStop::new(1.0, z)]);
        self.px.draw_pixmap(x as i32, y as i32, tmp.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    /// The new Apple Music style app icon: pink→red squircle, glassy sheen, white notes.
    pub fn music_app_icon(&mut self, x: f32, y: f32, s: f32) {
        let r = s * 0.23;
        if let Some(p) = rrect(x, y, s, s, r) {
            if let Some(sh) = LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x, y + s),
                vec![GradientStop::new(0.0, col(0xffff6482)), GradientStop::new(1.0, col(0xfff5243f))],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut pt = Paint::default();
                pt.shader = sh;
                pt.anti_alias = true;
                self.px.fill_path(&p, &pt, FillRule::Winding, Transform::identity(), None);
            }
            // glass sheen on the top half + rim
            if let Some(sh) = LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x, y + s * 0.6),
                vec![GradientStop::new(0.0, col(0x4dffffff)), GradientStop::new(1.0, col(0x00ffffff))],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut pt = Paint::default();
                pt.shader = sh;
                pt.anti_alias = true;
                self.px.fill_path(&p, &pt, FillRule::Winding, Transform::identity(), None);
            }
            self.px.stroke_path(&p, &paint(0x40ffffff), &Stroke { width: 1.5, ..Default::default() }, Transform::identity(), None);
        }
        // beamed eighth notes
        let wc = 0xffffffff;
        let (h1, h2) = ((x + s * 0.33, y + s * 0.70), (x + s * 0.67, y + s * 0.62));
        let hr = s * 0.105;
        let sw = s * 0.065;
        let (t1, t2) = (y + s * 0.27, y + s * 0.19);
        self.pill(h1.0 + hr - sw, t1, sw, h1.1 - t1, sw / 2.0, wc);
        self.pill(h2.0 + hr - sw, t2, sw, h2.1 - t2, sw / 2.0, wc);
        let mut pb = PathBuilder::new();
        pb.move_to(h1.0 + hr - sw, t1);
        pb.line_to(h2.0 + hr, t2);
        pb.line_to(h2.0 + hr, t2 + s * 0.12);
        pb.line_to(h1.0 + hr - sw, t1 + s * 0.12);
        pb.close();
        self.fill_path(pb, wc);
        self.circle(h1.0, h1.1, hr, wc);
        self.circle(h2.0, h2.1, hr, wc);
    }

    /// iOS 27 Liquid Glass text: see-through fill with a bright bevelled rim (like the
    /// lock-screen clock). Returns the text width.
    pub fn glass_text(&mut self, f: F, size: f32, s: &str, x: f32, y: f32, tint: u32, align: Align) -> f32 {
        if noir() {
            // Noir: plain white; big numbers in a lighter weight, like a watch face
            return self.text(if size > 80.0 { F::Med } else { f }, size, s, x, y, tint, align);
        }
        let w = self.fonts.width(f, size, s);
        let left = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let pad = 6.0;
        let (lw, lh) = ((w + 2.0 * pad).ceil() as u32, (scaled(size) * 1.4).ceil() as u32);
        let (ox, oy) = ((left - pad).floor() as i32, (y - scaled(size) * 1.1).floor() as i32);
        let Some(layer) = Pixmap::new(lw.max(1), lh.max(1)) else { return w };
        // draw the text alone into a layer to get its shape
        let saved = std::mem::replace(&mut self.px, layer);
        self.text(f, size, s, left - ox as f32, y - oy as f32, 0xffffffff, Align::Left);
        let layer = std::mem::replace(&mut self.px, saved);
        let a = |xx: i32, yy: i32| -> f32 {
            if xx < 0 || yy < 0 || xx >= lw as i32 || yy >= lh as i32 { 0.0 } else { layer.data()[((yy * lw as i32 + xx) * 4 + 3) as usize] as f32 / 255.0 }
        };
        let d = (scaled(size) / 40.0).round().max(1.0) as i32; // bevel depth
        let (tr, tg, tb) = (((tint >> 16) & 255) as f32, ((tint >> 8) & 255) as f32, (tint & 255) as f32);
        let (pw, ph) = (self.px.width() as i32, self.px.height() as i32);
        let data = self.px.data_mut();
        for yy in 0..lh as i32 {
            let vy = yy as f32 / lh as f32; // 0 top → 1 bottom
            for xx in 0..lw as i32 {
                let c = a(xx, yy);
                if c <= 0.0 {
                    continue;
                }
                let (px_, py_) = (ox + xx, oy + yy);
                if px_ < 0 || py_ < 0 || px_ >= pw || py_ >= ph {
                    continue;
                }
                let rim = (c - a(xx - d, yy - d)).max(0.0); // lit top-left edges
                let shade = (c - a(xx + d, yy + d)).max(0.0); // bottom-right edges
                let body = 0.42 + 0.3 * (1.0 - vy); // brighter at the top
                let i = ((py_ * pw + px_) * 4) as usize;
                let (dr, dg, db) = (data[i] as f32, data[i + 1] as f32, data[i + 2] as f32);
                // tinted translucent body
                let ab = body * c;
                let mut r = dr + (tr - dr) * ab;
                let mut g_ = dg + (tg - dg) * ab;
                let mut b = db + (tb - db) * ab;
                // bright rim and a soft inner shadow
                let ar = (rim * 0.85).min(1.0);
                r += (255.0 - r) * ar;
                g_ += (255.0 - g_) * ar;
                b += (255.0 - b) * ar;
                let as_ = shade * 0.2;
                r *= 1.0 - as_;
                g_ *= 1.0 - as_;
                b *= 1.0 - as_;
                data[i] = r.clamp(0.0, 255.0) as u8;
                data[i + 1] = g_.clamp(0.0, 255.0) as u8;
                data[i + 2] = b.clamp(0.0, 255.0) as u8;
            }
        }
        w
    }
}

/// Fast box blur on a small pixmap (3 passes ≈ gaussian), used for backdrops.
/// A bright, busy little scene for previewing Liquid glass in Settings: a sunset with a
/// sun, coloured balls and white stripes, so the bending at the rim is easy to see.
pub fn preview_scene(w: u32, h: u32) -> Pixmap {
    let mut px = Pixmap::new(w, h).unwrap();
    let (fw, fh) = (w as f32, h as f32);
    if let (Some(r), Some(sh)) = (
        Rect::from_xywh(0.0, 0.0, fw, fh),
        LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(fw * 0.3, fh),
            vec![GradientStop::new(0.0, col(0xff3a7bd5)), GradientStop::new(0.45, col(0xffd96c8c)), GradientStop::new(0.75, col(0xffffa45c)), GradientStop::new(1.0, col(0xff2b1a3d))],
            SpreadMode::Pad,
            Transform::identity(),
        ),
    ) {
        let mut p = Paint::default();
        p.shader = sh;
        px.fill_rect(r, &p, Transform::identity(), None);
    }
    // white diagonal stripes
    for i in 0..14 {
        let x = -fh + i as f32 * 60.0;
        let mut pb = PathBuilder::new();
        pb.move_to(x, fh);
        pb.line_to(x + fh, 0.0);
        if let Some(path) = pb.finish() {
            px.stroke_path(&path, &paint(0x40ffffff), &Stroke { width: 6.0, ..Default::default() }, Transform::identity(), None);
        }
    }
    let balls = [(0.72, 0.16, 0.14, 0xffffe066), (0.2, 0.42, 0.09, 0xff34c759), (0.8, 0.55, 0.11, 0xff0a84ff), (0.35, 0.8, 0.12, 0xffff3b30), (0.75, 0.88, 0.07, 0xffffffff)];
    for (bx, by, br, c) in balls {
        if let Some(path) = PathBuilder::from_circle(fw * bx, fh * by, fw * br) {
            px.fill_path(&path, &paint(c), FillRule::Winding, Transform::identity(), None);
        }
    }
    px
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn blur(img: &mut Pixmap, r: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let mut tmp = img.data().to_vec();
    for _ in 0..3 {
        for pass in 0..2 {
            let src = img.data().to_vec();
            let (outer, inner) = if pass == 0 { (h, w) } else { (w, h) };
            for o in 0..outer {
                for ch in 0..4 {
                    let idx = |i: i32| -> usize {
                        let i = i.clamp(0, inner - 1);
                        (if pass == 0 { (o * w + i) * 4 } else { (i * w + o) * 4 }) as usize + ch
                    };
                    let mut acc: i32 = (-r..=r).map(|k| src[idx(k)] as i32).sum();
                    for i in 0..inner {
                        tmp[idx(i)] = (acc / (2 * r + 1)) as u8;
                        acc += src[idx(i + r + 1)] as i32 - src[idx(i - r)] as i32;
                    }
                }
            }
            img.data_mut().copy_from_slice(&tmp);
        }
    }
}

/// Decode JPEG/PNG bytes into a premultiplied pixmap, scaled to fit `max`.
pub fn decode(bytes: &[u8], max: u32) -> Option<Pixmap> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut px = Pixmap::new(w, h)?;
    for (d, s) in px.data_mut().chunks_exact_mut(4).zip(rgba.as_raw().chunks_exact(4)) {
        let a = s[3] as u32;
        d[0] = (s[0] as u32 * a / 255) as u8;
        d[1] = (s[1] as u32 * a / 255) as u8;
        d[2] = (s[2] as u32 * a / 255) as u8;
        d[3] = s[3];
    }
    Some(px)
}

/// Full-screen blurred, darkened backdrop from a cover.
pub fn backdrop(cover: &Pixmap) -> Pixmap {
    let mut small = Pixmap::new(64, 48).unwrap();
    let s = (64.0 / cover.width() as f32).max(48.0 / cover.height() as f32);
    let tx = (64.0 - cover.width() as f32 * s) / 2.0;
    let ty = (48.0 - cover.height() as f32 * s) / 2.0;
    small.draw_pixmap(0, 0, cover.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(s, 0.0, 0.0, s, tx, ty), None);
    blur(&mut small, 4);
    let mut big = Pixmap::new(W, H).unwrap();
    let k = W as f32 / 64.0;
    big.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, H as f32 / 48.0), None);
    big.fill_rect(Rect::from_xywh(0.0, 0.0, W as f32, H as f32).unwrap(), &paint(0x73000000), Transform::identity(), None);
    big
}

/// The album art stretched over the whole screen, softly blurred and only lightly faded
/// (the "Saran" Now Playing background).
pub fn soft_backdrop(cover: &Pixmap) -> Pixmap {
    let (sw, sh) = (160u32, 120u32);
    let mut small = Pixmap::new(sw, sh).unwrap();
    let s = (sw as f32 / cover.width() as f32).max(sh as f32 / cover.height() as f32);
    let tx = (sw as f32 - cover.width() as f32 * s) / 2.0;
    let ty = (sh as f32 - cover.height() as f32 * s) / 2.0;
    small.draw_pixmap(0, 0, cover.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(s, 0.0, 0.0, s, tx, ty), None);
    blur(&mut small, 3);
    let mut big = Pixmap::new(W, H).unwrap();
    big.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(W as f32 / sw as f32, H as f32 / sh as f32), None);
    big.fill_rect(Rect::from_xywh(0.0, 0.0, W as f32, H as f32).unwrap(), &paint(0x2e000000), Transform::identity(), None);
    big
}

/// Average colour of an image (for backgrounds that match the artwork).
pub fn avg_color(img: &Pixmap) -> u32 {
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for p in img.pixels().iter().step_by(7) {
        r += p.red() as u64;
        g += p.green() as u64;
        b += p.blue() as u64;
        n += 1;
    }
    let n = n.max(1);
    0xff000000 | ((r / n) as u32) << 16 | ((g / n) as u32) << 8 | (b / n) as u32
}

/// Scale an ARGB colour's brightness (keeps alpha).
pub fn shade(c: u32, k: f32) -> u32 {
    let f = |v: u32| ((v as f32 * k).clamp(0.0, 255.0)) as u32;
    (c & 0xff000000) | f((c >> 16) & 255) << 16 | f((c >> 8) & 255) << 8 | f(c & 255)
}
