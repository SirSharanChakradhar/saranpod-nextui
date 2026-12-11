//! SaranPod design kit shared by SaranPod Music and the SaranPod theme (shell).
pub mod claude;
pub mod gfx;
pub mod ipc;
pub mod island;
pub mod keyboard;
pub mod media;
pub mod nowplaying;
pub mod sys;
pub mod theme;
pub mod widgets;

use std::io::Write as _;
use std::sync::OnceLock;

static LOG: OnceLock<String> = OnceLock::new();

/// Log to /mnt/SDCARD/.userdata/tg5040/logs/<name>.txt (truncated on start).
pub fn init_log(name: &str) {
    let dir = "/mnt/SDCARD/.userdata/tg5040/logs";
    let _ = std::fs::create_dir_all(dir);
    let p = format!("{dir}/{name}.txt");
    let _ = std::fs::write(&p, "");
    let _ = LOG.set(p);
}

pub fn log(msg: &str) {
    if let Some(p) = LOG.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{msg}");
        }
    }
    eprintln!("{msg}");
}

static CLOCK12: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Use a 12-hour clock (iOS style, no AM/PM in the status bar).
pub fn set_12h(on: bool) {
    CLOCK12.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn clock() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let h = if CLOCK12.load(std::sync::atomic::Ordering::Relaxed) { (tm.tm_hour + 11) % 12 + 1 } else { tm.tm_hour };
        format!("{}:{:02}", h, tm.tm_min)
    }
}

/// "AM"/"PM" when the 12-hour clock is on, else "".
pub fn ampm() -> &'static str {
    if !CLOCK12.load(std::sync::atomic::Ordering::Relaxed) {
        return "";
    }
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        if tm.tm_hour < 12 { "AM" } else { "PM" }
    }
}

/// The year, e.g. 2026.
pub fn year() -> i32 {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm.tm_year + 1900
    }
}

/// (weekday 0=Sun, day of month, month 0..11)
pub fn date() -> (i32, i32, i32) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_wday, tm.tm_mday, tm.tm_mon)
    }
}

pub fn mmss(t: f32) -> String {
    let t = t.max(0.0) as u32;
    format!("{}:{:02}", t / 60, t % 60)
}

pub fn shuffle<T>(v: &mut [T]) {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64 | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}
