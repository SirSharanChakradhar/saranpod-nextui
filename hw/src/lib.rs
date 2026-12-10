//! TrimUI Brick hardware for SaranPod: one settings file, and the calls that put
//! volume, backlight and display colour onto the hardware.
//!
//! Every process (home screen, Music, sysd) goes through `update`, which holds a
//! file lock while it reads, changes, saves and applies, so they never fight.

use std::fs;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::process::{Command, Stdio};

/// Where sound goes.
pub const SINK_DEVICE: i32 = 0; // built-in speaker, or wired headphones when the jack is in
pub const SINK_BLUETOOTH: i32 = 1;
pub const SINK_USB: i32 = 2;

pub const VOLUME_MAX: i32 = 20;
pub const BRIGHTNESS_MAX: i32 = 10;
pub const COLORTEMP_MAX: i32 = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub brightness: i32, // 0..=10
    pub colortemp: i32,  // 0..=40, 20 = neutral
    pub speaker: i32,    // 0..=20
    pub headphones: i32, // 0..=20
    pub contrast: i32,   // -4..=5
    pub saturation: i32, // -5..=5
    pub exposure: i32,   // -4..=5
    pub mute_volume: i32, // volume while the side switch is on (0 = silent)
    pub cal: (bool, i32, i32, i32), // display colour calibration: on, red/green/blue gain in %
    pub wifi: bool,
    pub bluetooth: bool,
    // live state, set by sysd
    pub mute: bool,
    pub jack: bool,
    pub sink: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            brightness: 5,
            colortemp: 20,
            speaker: 8,
            headphones: 4,
            contrast: 0,
            saturation: 0,
            exposure: 0,
            mute_volume: 0,
            // the Brick panel is blue-heavy; these gains make white look white
            cal: (true, 100, 92, 58),
            wifi: true,
            bluetooth: true,
            mute: false,
            jack: false,
            sink: SINK_DEVICE,
        }
    }
}

impl Settings {
    /// The volume that is in use now (speaker or headphones/Bluetooth/USB).
    pub fn volume(&self) -> i32 {
        if self.jack || self.sink != SINK_DEVICE {
            self.headphones
        } else {
            self.speaker
        }
    }
    fn volume_mut(&mut self) -> &mut i32 {
        if self.jack || self.sink != SINK_DEVICE {
            &mut self.headphones
        } else {
            &mut self.speaker
        }
    }
    pub fn set_volume(&mut self, v: i32) {
        *self.volume_mut() = v.clamp(0, VOLUME_MAX);
    }

    pub fn to_text(&self) -> String {
        let b = |v: bool| v as i32;
        format!(
            "brightness={}\ncolortemp={}\nspeaker={}\nheadphones={}\ncontrast={}\nsaturation={}\nexposure={}\nmute_volume={}\ncal={},{},{},{}\nwifi={}\nbluetooth={}\nmute={}\njack={}\nsink={}\n",
            self.brightness, self.colortemp, self.speaker, self.headphones, self.contrast, self.saturation, self.exposure,
            self.mute_volume, b(self.cal.0), self.cal.1, self.cal.2, self.cal.3, b(self.wifi), b(self.bluetooth),
            b(self.mute), b(self.jack), self.sink
        )
    }
    fn from_text(t: &str) -> Settings {
        let mut s = Settings::default();
        for line in t.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let n = |d: i32| v.trim().parse().unwrap_or(d);
            match k.trim() {
                "brightness" => s.brightness = n(s.brightness),
                "colortemp" => s.colortemp = n(s.colortemp),
                "speaker" => s.speaker = n(s.speaker),
                "headphones" => s.headphones = n(s.headphones),
                "contrast" => s.contrast = n(s.contrast),
                "saturation" => s.saturation = n(s.saturation),
                "exposure" => s.exposure = n(s.exposure),
                "mute_volume" => s.mute_volume = n(s.mute_volume),
                "wifi" => s.wifi = n(1) != 0,
                "bluetooth" => s.bluetooth = n(1) != 0,
                "mute" => s.mute = n(0) != 0,
                "jack" => s.jack = n(0) != 0,
                "sink" => s.sink = n(0),
                "cal" => {
                    let p: Vec<i32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if p.len() == 4 {
                        s.cal = (p[0] != 0, p[1], p[2], p[3]);
                    }
                }
                _ => {}
            }
        }
        s
    }
}

/// The settings file: on internal memory when SaranPod runs from there.
pub fn path() -> &'static str {
    if std::path::Path::new("/usr/saranpod/data").is_dir() {
        "/usr/saranpod/data/hw.cfg"
    } else {
        "/mnt/SDCARD/.userdata/tg5040/SaranPod/hw.cfg"
    }
}

struct Lock(fs::File);
impl Lock {
    fn take() -> Option<Lock> {
        let f = fs::OpenOptions::new().create(true).truncate(false).write(true).open("/tmp/saranpod-hw.lock").ok()?;
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
        Some(Lock(f))
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// Settings from the previous system's save file, used once if ours doesn't exist yet.
fn seed() -> Settings {
    let mut s = Settings::default();
    if let Ok(b) = fs::read("/mnt/SDCARD/.userdata/tg5040/msettings.bin") {
        let i = |n: usize| b.get(n * 4..n * 4 + 4).map(|x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]));
        if i(0) == Some(11) {
            let g = |n: usize, d: i32| i(n).unwrap_or(d);
            s.brightness = g(1, s.brightness);
            s.colortemp = g(2, s.colortemp);
            s.headphones = g(3, s.headphones);
            s.speaker = g(4, s.speaker);
            s.contrast = g(6, s.contrast);
            s.saturation = g(7, s.saturation);
            s.exposure = g(8, s.exposure);
            s.mute_volume = g(14, 0).max(0);
            s.cal = (g(29, 1) != 0, g(30, 100), g(31, 92), g(32, 58));
        }
    }
    s
}

pub fn load() -> Settings {
    match fs::read_to_string(path()) {
        Ok(t) => Settings::from_text(&t),
        Err(_) => seed(),
    }
}

fn save(s: &Settings) {
    let p = path();
    let tmp = format!("{p}.tmp");
    if let Ok(mut f) = fs::File::create(&tmp) {
        let _ = f.write_all(s.to_text().as_bytes());
        let _ = f.sync_all();
        let _ = fs::rename(&tmp, p);
    }
}

/// Change settings under the lock, save, and put whatever changed onto the hardware.
pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
    let _l = Lock::take();
    let old = load();
    let mut s = old.clone();
    f(&mut s);
    if s != old {
        save(&s);
    }
    if s.volume() != old.volume() || s.mute != old.mute || s.sink != old.sink || s.jack != old.jack || s.mute_volume != old.mute_volume {
        apply_volume(&s);
    }
    if s.brightness != old.brightness {
        set_raw_brightness(brightness_raw(s.brightness));
    }
    if s.colortemp != old.colortemp || s.contrast != old.contrast || s.saturation != old.saturation || s.exposure != old.exposure || s.cal != old.cal {
        apply_colour(&s);
    } else if brightness_dim(s.brightness) != brightness_dim(old.brightness) {
        apply_calibration(s.cal, brightness_dim(s.brightness));
    }
    s
}

/// Put every setting onto the hardware (start-up).
pub fn apply_all() -> Settings {
    let _l = Lock::take();
    let s = load();
    save(&s);
    apply_volume(&s);
    set_raw_brightness(brightness_raw(s.brightness));
    apply_colour(&s);
    s
}

// ---------------------------------------------------------------- display

const DISP_LCD_SET_BRIGHTNESS: libc::c_ulong = 0x102;
const DISP_LCD_SET_GAMMA_TABLE: libc::c_ulong = 0x10b;
const DISP_LCD_GAMMA_ENABLE: libc::c_ulong = 0x10c;
const DISP_LCD_GAMMA_DISABLE: libc::c_ulong = 0x10d;

fn disp_ioctl(req: libc::c_ulong, mut args: [libc::c_ulong; 4]) -> bool {
    let Ok(f) = fs::OpenOptions::new().read(true).write(true).open("/dev/disp") else { return false };
    unsafe { libc::ioctl(f.as_raw_fd(), req as _, args.as_mut_ptr()) >= 0 }
}

/// Brightness steps 0..=10 as (backlight 1..=255, picture level).
/// The panel's backlight still glows noticeably at its minimum, so the lowest steps keep
/// the backlight at 1 and darken the picture itself through the display's colour table.
const STEPS: [(i32, f64); 11] = [
    (1, 0.22),
    (1, 0.40),
    (1, 0.65),
    (1, 1.0),
    (12, 1.0),
    (28, 1.0),
    (52, 1.0),
    (88, 1.0),
    (136, 1.0),
    (192, 1.0),
    (255, 1.0),
];
pub fn brightness_raw(level: i32) -> i32 {
    STEPS[level.clamp(0, 10) as usize].0
}
fn brightness_dim(level: i32) -> f64 {
    STEPS[level.clamp(0, 10) as usize].1
}

/// 0 turns the backlight off (screen sleep) without touching the saved level.
pub fn set_raw_brightness(raw: i32) {
    disp_ioctl(DISP_LCD_SET_BRIGHTNESS, [0, raw.clamp(0, 255) as libc::c_ulong, 0, 0]);
}

/// Backlight back on at the saved level, or off.
/// From fully off the panel needs a nudge (8) before a very low level, or it stays dark.
pub fn backlight(on: bool) {
    if on {
        set_raw_brightness(8);
        std::thread::sleep(std::time::Duration::from_millis(30));
        set_raw_brightness(brightness_raw(load().brightness));
    } else {
        set_raw_brightness(0);
    }
}

fn put(path: &str, v: i32) {
    let _ = fs::write(path, v.to_string());
}

fn apply_colour(s: &Settings) {
    let a = "/sys/class/disp/disp/attr";
    put(&format!("{a}/color_temperature"), (s.colortemp.clamp(0, COLORTEMP_MAX) - 20) * 10);
    put(&format!("{a}/enhance_contrast"), 50 + s.contrast.clamp(-4, 5) * 10);
    put(&format!("{a}/enhance_saturation"), 50 + s.saturation.clamp(-5, 5) * 10);
    put(&format!("{a}/enhance_bright"), 50 + s.exposure.clamp(-4, 5) * 10);
    apply_calibration(s.cal, brightness_dim(s.brightness));
}

/// Per-channel gain applied in linear light, loaded into the panel's gamma table;
/// `dim` (0..1) darkens the whole picture for the lowest brightness steps.
fn apply_calibration((on, r, g, b): (bool, i32, i32, i32), dim: f64) {
    let (r, g, b) = if on { (r, g, b) } else { (100, 100, 100) };
    if !on && dim >= 1.0 {
        disp_ioctl(DISP_LCD_GAMMA_DISABLE, [0; 4]);
        return;
    }
    let to_lin = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let to_srgb = |c: f64| {
        if c <= 0.0 {
            0.0
        } else if c <= 0.0031308 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let dim = dim.clamp(0.02, 1.0);
    let ch = |lin: f64, gain: i32| -> u32 { (to_srgb(lin * dim * gain.clamp(0, 200) as f64 / 100.0) * 255.0).round().clamp(0.0, 255.0) as u32 };
    let mut table = [0u32; 256];
    for (i, e) in table.iter_mut().enumerate() {
        let lin = to_lin(i as f64 / 255.0);
        *e = (ch(lin, r) << 16) | (ch(lin, g) << 8) | ch(lin, b);
    }
    if disp_ioctl(DISP_LCD_SET_GAMMA_TABLE, [0, table.as_ptr() as libc::c_ulong, (table.len() * 4) as libc::c_ulong, 0]) {
        disp_ioctl(DISP_LCD_GAMMA_ENABLE, [0; 4]);
    }
}

// ---------------------------------------------------------------- sound

fn amixer(args: &[&str]) -> String {
    Command::new("amixer")
        .args(args)
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Card number of the built-in codec, or of the first other (USB) card.
pub fn sound_card(builtin: bool) -> Option<u32> {
    let cards = fs::read_to_string("/proc/asound/cards").ok()?;
    cards.lines().find_map(|l| {
        let n: u32 = l.split_whitespace().next()?.parse().ok()?;
        (l.contains("audiocodec") == builtin).then_some(n)
    })
}

/// The built-in codec's mixer, set the way volume is controlled: everything else at full,
/// level through 'digital volume'; 'DAC Swap' off or left and right are swapped.
pub fn audio_defaults() {
    let c = sound_card(true).unwrap_or(0).to_string();
    amixer(&["-c", &c, "-q", "sset", "Headphone", "0"]);
    amixer(&["-c", &c, "-q", "sset", "digital volume", "0"]);
    amixer(&["-c", &c, "-q", "sset", "DAC Swap", "Off"]);
}

fn apply_volume(s: &Settings) {
    let level = if s.mute { s.mute_volume } else { s.volume() };
    let pct = level.clamp(0, VOLUME_MAX) * 5; // 0..=100
    match s.sink {
        SINK_BLUETOOTH => {
            let ctl = amixer(&["-D", "bluealsa", "scontrols"])
                .lines()
                .find_map(|l| l.split('\'').nth(1).filter(|n| n.contains("A2DP")).map(String::from));
            if let Some(ctl) = ctl {
                amixer(&["-D", "bluealsa", "-q", "-M", "sset", &ctl, &format!("{pct}%")]);
            }
        }
        SINK_USB => {
            if let Some(c) = sound_card(false) {
                let c = c.to_string();
                let ctl = amixer(&["-c", &c, "scontrols"]).lines().find_map(|l| l.split('\'').nth(1).map(String::from));
                if let Some(ctl) = ctl {
                    amixer(&["-c", &c, "-q", "-M", "sset", &ctl, &format!("{pct}%")]);
                }
            }
        }
        _ => {
            let c = sound_card(true).unwrap_or(0).to_string();
            // 'digital volume' is an attenuator: 0 = full, 63 = quietest
            let att = (63 * (100 - pct) + 50) / 100;
            amixer(&["-c", &c, "-q", "sset", "digital volume", &att.to_string()]);
            // it never quite reaches silence, so also close the DAC and mute the amplifier at 0
            amixer(&["-c", &c, "-q", "sset", "DAC volume", if pct == 0 { "0" } else { "160" }]);
            put("/sys/class/speaker/mute", (pct == 0) as i32);
        }
    }
}

// ---------------------------------------------------------------- battery

/// (percent, charging)
pub fn battery() -> (u32, bool) {
    let rd = |p: &str| fs::read_to_string(p).ok().and_then(|t| t.trim().parse::<i32>().ok());
    let pct = rd("/sys/class/power_supply/axp2202-battery/capacity").unwrap_or(0).max(0) as u32;
    let chg = rd("/sys/class/power_supply/axp2202-usb/online") == Some(1);
    (pct, chg)
}
