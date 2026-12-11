//! show2.elf (NextUI's loading / progress screen) and say (MinUI's one-line message), in Saran style.
//!
//! show2.elf --mode=simple --image=<png> --text="Done" --timeout=2
//! show2.elf --mode=daemon ...   then lines into /tmp/show2.fifo: TEXT:<t>  PROGRESS:<0-100>  QUIT
use crate::{Args, Ui};
use saranpod_ui::gfx::{Align, F, H, W};
use saranpod_ui::widgets as wd;
use std::io::Read as _;
use std::time::{Duration, Instant};

const FIFO: &str = "/tmp/show2.fifo";

pub fn show2(a: Args) -> i32 {
    let mut text = a.or("text", "").to_string();
    let mut progress: Option<i32> = a.get("progress").and_then(|s| s.parse().ok());
    let daemon = a.or("mode", "simple") == "daemon";
    let timeout: f32 = a.get("timeout").and_then(|s| s.parse().ok()).unwrap_or(if daemon { 0.0 } else { 3.0 });
    let mut fifo = None;
    if daemon {
        let _ = std::fs::remove_file(FIFO);
        unsafe { libc::mkfifo(crate::cstr(FIFO).as_ptr(), 0o666) };
        // non-blocking, so the screen keeps going while nobody writes
        fifo = std::fs::OpenOptions::new().read(true).custom_flags_nb().open(FIFO).ok();
    }
    let mut ui = Ui::new();
    let t0 = Instant::now();
    let mut dirty = true;
    let mut buf = String::new();
    loop {
        if let Some(c) = crate::signalled() {
            let _ = std::fs::remove_file(FIFO);
            return c;
        }
        if timeout > 0.0 && t0.elapsed().as_secs_f32() >= timeout {
            return 0;
        }
        if let Some(f) = fifo.as_mut() {
            let mut b = [0u8; 1024];
            if let Ok(n) = f.read(&mut b) {
                buf.push_str(&String::from_utf8_lossy(&b[..n]));
            }
            while let Some(i) = buf.find('\n') {
                let line: String = buf.drain(..=i).collect();
                let line = line.trim();
                if let Some(t) = line.strip_prefix("TEXT:") {
                    text = t.to_string();
                } else if let Some(p) = line.strip_prefix("PROGRESS:") {
                    progress = p.trim().parse().ok();
                } else if line == "QUIT" {
                    let _ = std::fs::remove_file(FIFO);
                    return 0;
                }
                dirty = true;
            }
        }
        dirty |= saranpod_ui::gfx::Gfx::shot_pending();
        if dirty {
            card(&mut ui, &text, progress);
            ui.present();
            dirty = false;
        }
        let _ = ui.keys(Duration::from_millis(100)); // buttons do nothing here
    }
}

/// MinUI's say: put a message on screen and return straight away.
pub fn say(args: &[String]) -> i32 {
    let text = args.join(" ");
    let mut ui = Ui::new();
    card(&mut ui, &text, None);
    ui.present();
    std::thread::sleep(Duration::from_millis(60));
    ui.present();
    0
}

/// minui-power-control: Saran's system service already handles the power button, so just stay
/// out of the way until the pak stops us.
pub fn power_control() -> i32 {
    crate::install_signals();
    loop {
        if let Some(c) = crate::signalled() {
            return c;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn card(ui: &mut Ui, text: &str, progress: Option<i32>) {
    let accent = ui.accent;
    ui.backdrop(false, 0x80000000);
    let g = &mut ui.g;
    let lines = if text.trim().is_empty() { vec![] } else { wd::wrap(g, F::Semi, 32.0, text, 700.0, 6) };
    let lh = 42.0;
    let bar = progress.is_some();
    let bw = 560.0f32.max(lines.iter().map(|l| g.fonts.width(F::Semi, 32.0, l)).fold(0.0, f32::max) + 96.0);
    let bh = 60.0 + lines.len() as f32 * lh + if bar { 44.0 } else { 0.0 } + if lines.is_empty() && !bar { 40.0 } else { 0.0 };
    let (bx, by) = ((W as f32 - bw) / 2.0, (H as f32 - bh) / 2.0);
    g.shadow(bx, by, bw, bh, 34.0, 1.2);
    g.glass(bx, by, bw, bh, 34.0);
    for (i, l) in lines.iter().enumerate() {
        g.text(F::Semi, 32.0, l, W as f32 / 2.0, by + 30.0 + i as f32 * lh + 31.0, wd::FG, Align::Center);
    }
    if let Some(p) = progress {
        let (px, pw, py) = (bx + 48.0, bw - 96.0, by + bh - 50.0);
        g.pill(px, py, pw, 10.0, 5.0, 0x33ffffff);
        let f = pw * (p.clamp(0, 100) as f32 / 100.0);
        if f > 1.0 {
            g.pill(px, py, f.max(10.0), 10.0, 5.0, accent);
        }
    }
}

trait NonBlock {
    fn custom_flags_nb(&mut self) -> &mut Self;
}
impl NonBlock for std::fs::OpenOptions {
    fn custom_flags_nb(&mut self) -> &mut Self {
        use std::os::unix::fs::OpenOptionsExt;
        self.custom_flags(libc::O_NONBLOCK)
    }
}
