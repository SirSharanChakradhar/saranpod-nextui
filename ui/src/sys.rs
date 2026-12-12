//! Device glue: volume, backlight, audio output, battery and Wi-Fi, through saranpod-hw.
use saranpod_hw as hw;

pub struct Sys {
    bt: std::cell::RefCell<(Option<std::time::Instant>, String, String)>, // (when, name, MAC)
}

impl Sys {
    pub fn new() -> Sys {
        Sys { bt: Default::default() }
    }
    /// Volume 0..20 of the output in use
    pub fn volume(&self) -> i32 {
        hw::load().volume()
    }
    pub fn set_volume(&self, v: i32) {
        hw::update(|s| s.set_volume(v));
    }
    /// Screen off keeps audio running.
    pub fn backlight(&self, on: bool) {
        hw::backlight(on);
    }
    /// Where sound is going: (kind, name). kind: "speaker" | "headphones" | "bluetooth" | "usb".
    pub fn audio_out(&self) -> (&'static str, String) {
        let s = hw::load();
        match s.sink {
            hw::SINK_BLUETOOTH => ("bluetooth", self.bt_name()),
            hw::SINK_USB => ("headphones", "USB Headphones".into()),
            _ if s.jack => ("headphones", "Headphones".into()),
            _ => ("speaker", "Brick Speaker".into()),
        }
    }

    /// The icon of what is playing the sound: for Bluetooth, the one chosen for that device
    /// in Settings > Bluetooth (headphones until one is chosen).
    pub fn audio_icon(&self) -> &'static str {
        let s = hw::load();
        match s.sink {
            hw::SINK_BLUETOOTH => {
                self.bt_name();
                let mac = self.bt.borrow().2.clone();
                bt_icon(&mac)
            }
            hw::SINK_USB => "headphones",
            _ if s.jack => "headphones",
            _ => "speaker",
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
            .as_ref()
            .and_then(|m| run("bluetoothctl", &["info", m]).lines().find_map(|l| l.trim().strip_prefix("Name: ").map(String::from)))
            .unwrap_or_else(|| "Bluetooth".into());
        *c = (Some(std::time::Instant::now()), name.clone(), mac.unwrap_or_default());
        name
    }

    /// Brightness 0..10
    pub fn brightness(&self) -> i32 {
        hw::load().brightness
    }
    pub fn set_brightness(&self, v: i32) {
        hw::update(|s| s.brightness = v.clamp(0, hw::BRIGHTNESS_MAX));
    }
    pub fn battery(&self) -> (u32, bool) {
        hw::battery()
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

/// Icons a Bluetooth device can have: (glyph, shown as).
pub const BT_ICONS: [(&str, &str); 6] = [("headphones", "Headphones"), ("earbuds", "Earbuds"), ("speaker", "Speaker"), ("car", "Car"), ("tv", "TV"), ("bluetooth", "Other")];

const BT_ICON_FILE: &str = "/usr/saranpod/data/bt-icons";

/// The icon chosen for a device (MAC), headphones if none.
pub fn bt_icon(mac: &str) -> &'static str {
    let txt = std::fs::read_to_string(BT_ICON_FILE).unwrap_or_default();
    txt.lines()
        .find_map(|l| l.split_once('=').filter(|(m, _)| m.eq_ignore_ascii_case(mac)).map(|(_, k)| k.trim().to_string()))
        .and_then(|k| BT_ICONS.iter().find(|i| i.0 == k).map(|i| i.0))
        .unwrap_or("headphones")
}

pub fn set_bt_icon(mac: &str, icon: &str) {
    let txt = std::fs::read_to_string(BT_ICON_FILE).unwrap_or_default();
    let mut lines: Vec<String> = txt.lines().filter(|l| !l.split_once('=').is_some_and(|(m, _)| m.eq_ignore_ascii_case(mac))).map(String::from).collect();
    lines.push(format!("{mac}={icon}"));
    let _ = std::fs::write(BT_ICON_FILE, lines.join("\n"));
}
