//! Device glue: NextUI's libmsettings (volume, brightness), battery and Wi-Fi.
use libloading::{Library, Symbol};

pub struct Sys {
    lib: Option<Library>,
    bt: std::cell::RefCell<(Option<std::time::Instant>, String)>,
}

fn read_int(p: &str) -> Option<i32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

impl Sys {
    pub fn new() -> Sys {
        let lib = unsafe { Library::new("/mnt/SDCARD/.system/tg5040/lib/libmsettings.so").or_else(|_| Library::new("libmsettings.so")).ok() };
        if let Some(l) = &lib {
            unsafe {
                if let Ok(f) = l.get::<unsafe extern "C" fn()>(b"InitSettings\0") {
                    f();
                }
            }
        }
        crate::log(&format!("libmsettings: {}", lib.is_some()));
        let s = Sys { lib, bt: Default::default() };
        // re-apply NextUI's volume so our ALSA stream uses the user's level
        s.set_volume(s.volume());
        s
    }
    fn get(&self, name: &[u8]) -> Option<i32> {
        let l = self.lib.as_ref()?;
        unsafe {
            let f: Symbol<unsafe extern "C" fn() -> i32> = l.get(name).ok()?;
            Some(f())
        }
    }
    fn set(&self, name: &[u8], v: i32) {
        if let Some(l) = &self.lib {
            unsafe {
                if let Ok(f) = l.get::<unsafe extern "C" fn(i32)>(name) {
                    f(v)
                }
            }
        }
    }
    /// NextUI volume 0..20
    pub fn volume(&self) -> i32 {
        self.get(b"GetVolume\0").unwrap_or(10)
    }
    pub fn set_volume(&self, v: i32) {
        self.set(b"SetVolume\0", v.clamp(0, 20));
    }
    /// Screen off keeps audio running (NextUI does the same before sleeping).
    pub fn backlight(&self, on: bool) {
        if on {
            self.set(b"SetRawBrightness\0", 8);
            let b = self.get(b"GetBrightness\0").unwrap_or(5);
            self.set(b"SetBrightness\0", b);
        } else {
            self.set(b"SetRawBrightness\0", 0);
        }
    }
    /// Where sound is going: (kind, name). kind: "speaker" | "headphones" | "bluetooth" | "usb".
    pub fn audio_out(&self) -> (&'static str, String) {
        // NextUI msettings: GetAudioSink 0 = device, 1 = Bluetooth, 2 = USB DAC; GetJack = headphones in
        match self.get(b"GetAudioSink\0").unwrap_or(0) {
            1 => ("bluetooth", self.bt_name()),
            2 => ("usb", "USB Audio".into()),
            _ if self.get(b"GetJack\0").unwrap_or(0) == 1 => ("headphones", "Headphones".into()),
            _ => ("speaker", "Brick Speaker".into()),
        }
    }

    /// Name of the connected Bluetooth audio device (cached for 10 s).
    fn bt_name(&self) -> String {
        let mut c = self.bt.borrow_mut();
        if c.0.map(|t| t.elapsed().as_secs() < 10).unwrap_or(false) {
            return c.1.clone();
        }
        let run = |cmd: &str, args: &[&str]| std::process::Command::new(cmd).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        // "> ACL 41:42:43:44:45:46 handle 1 state 1 lm MASTER"
        let mac = run("hcitool", &["con"]).split_whitespace().find(|w| w.len() == 17 && w.matches(':').count() == 5).map(String::from);
        let name = mac
            .and_then(|m| run("bluetoothctl", &["info", &m]).lines().find_map(|l| l.trim().strip_prefix("Name: ").map(String::from)))
            .unwrap_or_else(|| "Bluetooth".into());
        *c = (Some(std::time::Instant::now()), name.clone());
        name
    }

    /// NextUI brightness 0..10
    pub fn brightness(&self) -> i32 {
        self.get(b"GetBrightness\0").unwrap_or(5)
    }
    pub fn set_brightness(&self, v: i32) {
        self.set(b"SetBrightness\0", v.clamp(0, 10));
    }
    pub fn battery(&self) -> (u32, bool) {
        let pct = read_int("/sys/class/power_supply/axp2202-battery/capacity").unwrap_or(0).max(0) as u32;
        let chg = read_int("/sys/class/power_supply/axp2202-usb/online").unwrap_or(0) == 1;
        (pct, chg)
    }
    pub fn wifi(&self) -> bool {
        // connected = wlan0 is up with a carrier (the Brick has no /proc/net/wireless)
        let rd = |f: &str| std::fs::read_to_string(format!("/sys/class/net/wlan0/{f}")).unwrap_or_default();
        rd("operstate").trim() == "up" && rd("carrier").trim() == "1"
    }
    /// Keep the CPU moderate: enough for FLAC decode + UI.
    pub fn cpu(&self, min_khz: u32, max_khz: u32) {
        let p = "/sys/devices/system/cpu/cpu0/cpufreq";
        let _ = std::fs::write(format!("{p}/scaling_governor"), "ondemand");
        let _ = std::fs::write(format!("{p}/scaling_min_freq"), min_khz.to_string());
        let _ = std::fs::write(format!("{p}/scaling_max_freq"), max_khz.to_string());
    }
}
