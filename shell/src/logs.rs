//! Logs: every log Saran and its apps write, listed newest first, and a full-screen
//! viewer (Settings > Logs). Errors are red and warnings orange, so a problem stands out.
use saranpod_ui::gfx::{Align, Gfx, F, H, W};
use saranpod_ui::widgets as wd;
use std::time::SystemTime;

const APP_LOGS: &str = "/mnt/SDCARD/.userdata/tg5040/logs";
const MAX_LINES: usize = 2000; // the end of a long log is what matters

#[derive(Clone)]
pub struct Log {
    pub name: String,
    pub path: String, // "" for the kernel log (read from dmesg)
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl Log {
    /// "12 KB · 5 min ago"
    pub fn info(&self) -> String {
        let size = if self.path.is_empty() {
            "kernel".to_string()
        } else if self.size < 1024 {
            format!("{} B", self.size)
        } else if self.size < 1024 * 1024 {
            format!("{} KB", self.size / 1024)
        } else {
            format!("{:.1} MB", self.size as f64 / 1048576.0)
        };
        match self.modified.and_then(|m| m.elapsed().ok()) {
            Some(d) => format!("{size} · {}", ago(d.as_secs())),
            None => size,
        }
    }
}

fn ago(s: u64) -> String {
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86399 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86400),
    }
}

/// All logs, newest first; the kernel log last.
pub fn list() -> Vec<Log> {
    let mut v = vec![];
    let mut add = |name: String, path: String| {
        if let Ok(m) = std::fs::metadata(&path) {
            if m.len() > 0 {
                v.push(Log { name, path, size: m.len(), modified: m.modified().ok() });
            }
        }
    };
    if let Ok(rd) = std::fs::read_dir(APP_LOGS) {
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = f.strip_suffix(".txt").or_else(|| f.strip_suffix(".log")) {
                let name = match stem.strip_suffix(".crash") {
                    Some(app) => format!("{app} (crash)"),
                    None => stem.to_string(),
                };
                add(name, e.path().to_string_lossy().into_owned());
            }
        }
    }
    add("Saran start-up".into(), "/tmp/saranpod-boot.log".into());
    add("System log".into(), "/var/log/messages".into());
    v.sort_by(|a, b| b.modified.cmp(&a.modified));
    v.push(Log { name: "Kernel".into(), path: String::new(), size: 0, modified: None });
    v
}

fn read(log: &Log) -> Vec<String> {
    let text = if log.path.is_empty() {
        std::process::Command::new("dmesg").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    } else {
        // only the end of a big file
        use std::io::{Read, Seek, SeekFrom};
        let mut s = String::new();
        if let Ok(mut f) = std::fs::File::open(&log.path) {
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            let _ = f.seek(SeekFrom::Start(len.saturating_sub(256 * 1024)));
            let mut b = vec![];
            let _ = f.read_to_end(&mut b);
            s = String::from_utf8_lossy(&b).into_owned();
        }
        s
    };
    let lines: Vec<String> = text.lines().map(|l| l.replace('\t', "    ")).collect();
    let skip = lines.len().saturating_sub(MAX_LINES);
    lines[skip..].to_vec()
}

/// Red for errors, orange for warnings, grey otherwise.
fn colour(line: &str) -> u32 {
    let l = line.to_ascii_lowercase();
    if ["error", "panic", "fatal", "fail", "segfault", "crash", "level=err"].iter().any(|k| l.contains(k)) {
        0xffff6961
    } else if ["warn", "level=warn", "timeout", "timed out"].iter().any(|k| l.contains(k)) {
        0xffffb340
    } else {
        0xd9ffffff
    }
}

pub struct Viewer {
    log: Log,
    lines: Vec<String>, // already wrapped to the screen width
    top: usize,
    confirm_clear: bool,
    loaded: bool, // read and wrapped on the next frame
}

const LH: f32 = 26.0; // line height
const X0: f32 = 40.0;

impl Viewer {
    pub fn open(log: &Log) -> Viewer {
        Viewer { log: log.clone(), lines: vec![], top: 0, confirm_clear: false, loaded: false }
    }

    fn load(&mut self, g: &mut Gfx) {
        let width = W as f32 - 2.0 * X0;
        let mut out = vec![];
        for l in read(&self.log) {
            // wrap long lines by width, char by char
            let mut cur = String::new();
            for c in l.chars() {
                cur.push(c);
                if g.fonts.width(F::Med, 18.0, &cur) > width {
                    let last = cur.pop().unwrap();
                    out.push(std::mem::take(&mut cur));
                    cur.push(last);
                }
            }
            out.push(cur);
        }
        self.lines = out;
        // start at the end: the newest lines
        self.top = self.lines.len().saturating_sub(Self::rows());
        self.loaded = true;
    }

    fn rows() -> usize {
        ((H as f32 - 190.0) / LH) as usize
    }

    /// Up/down a line, left/right a page.
    pub fn hat(&mut self, dx: i32, dy: i32) {
        let step = if dx != 0 { dx * Self::rows() as i32 } else { dy };
        let max = self.lines.len().saturating_sub(Self::rows()) as i32;
        self.top = (self.top as i32 + step).clamp(0, max) as usize;
        self.confirm_clear = false;
    }

    /// X: clear the log (press twice).
    pub fn clear(&mut self) -> bool {
        if self.log.path.is_empty() {
            return false;
        }
        if !self.confirm_clear {
            self.confirm_clear = true;
            return false;
        }
        let _ = std::fs::write(&self.log.path, "");
        self.confirm_clear = false;
        self.loaded = false;
        true
    }

    pub fn reload(&mut self) {
        self.loaded = false;
    }

    pub fn draw(&mut self, g: &mut Gfx, sys: &saranpod_ui::sys::Sys) {
        if !self.loaded {
            self.load(g);
        }
        g.fill(0xff000000);
        wd::status(g, sys, 48.0, W as f32 - 48.0);
        g.text(F::Bold, 34.0, &self.log.name, X0, 104.0, 0xffffffff, Align::Left);
        let n = self.lines.len();
        let shown = format!("{} lines · {}", n, self.log.info());
        g.text(F::Med, 19.0, &shown, W as f32 - X0, 104.0, 0x80ffffff, Align::Right);
        let y0 = 140.0;
        if n == 0 {
            g.text(F::Med, 22.0, "This log is empty", W as f32 / 2.0, H as f32 / 2.0, 0x80ffffff, Align::Center);
        }
        for (i, l) in self.lines.iter().skip(self.top).take(Self::rows()).enumerate() {
            g.text(F::Med, 18.0, l, X0, y0 + (i as f32 + 1.0) * LH - 6.0, colour(l), Align::Left);
        }
        // where we are in the log
        if n > Self::rows() {
            let track = H as f32 - y0 - 70.0;
            let th = (track * Self::rows() as f32 / n as f32).max(24.0);
            let ty = y0 + (track - th) * self.top as f32 / (n - Self::rows()).max(1) as f32;
            g.pill(W as f32 - 16.0, ty, 5.0, th, 2.5, 0x66ffffff);
        }
        let x = if self.log.path.is_empty() { None } else if self.confirm_clear { Some("Press again to clear") } else { Some("Clear") };
        let left: &[(&str, &str)] = &[("↕", "Scroll"), ("↔", "Page")];
        match x {
            Some(x) => wd::hints(g, left, &[("B", "Back"), ("Y", "Reload"), ("X", x)]),
            None => wd::hints(g, left, &[("B", "Back"), ("Y", "Reload")]),
        }
    }
}
