//! saranpod-sysd: the one background helper Saran (the OS) needs on the TrimUI Brick.
//!
//!   saranpod-sysd init                 hardware set-up at power-on (fast, then returns)
//!   saranpod-sysd                      the daemon: volume keys, side switch, headphone jack,
//!                                      audio output, Wi-Fi / Bluetooth at start
//!   saranpod-sysd status
//!   saranpod-sysd vol <0-20|+|->       saranpod-sysd bright <0-10|+|->
//!   saranpod-sysd cpu <auto|performance|powersave>
//!   saranpod-sysd wifi <on|off>        saranpod-sysd bt <on|off>
//!   saranpod-sysd poweroff|reboot

use saranpod_hw as hw;
use std::fs;
use std::os::fd::AsRawFd;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

fn log(m: &str) {
    eprintln!("sysd: {m}");
}

fn put(path: &str, v: &str) {
    let _ = fs::write(path, v);
}
fn get(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

/// Run a stock tool and wait for it.
fn run(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}
/// Start a stock daemon and leave it running.
fn spawn(cmd: &str, args: &[&str]) {
    let _ = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// PIDs whose process name is `name`.
fn pids(name: &str) -> Vec<i32> {
    let mut v = vec![];
    if let Ok(d) = fs::read_dir("/proc") {
        for e in d.flatten() {
            if let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() {
                if get(&format!("/proc/{pid}/comm")) == name {
                    v.push(pid);
                }
            }
        }
    }
    v
}
fn running(name: &str) -> bool {
    !pids(name).is_empty()
}
fn kill_all(name: &str) {
    for p in pids(name) {
        unsafe { libc::kill(p, libc::SIGTERM) };
    }
}

// ---------------------------------------------------------------- start-up

fn gpio(n: u32, out: Option<u8>) {
    let d = format!("/sys/class/gpio/gpio{n}");
    if !std::path::Path::new(&d).exists() {
        put("/sys/class/gpio/export", &n.to_string());
    }
    match out {
        Some(v) => {
            put(&format!("{d}/direction"), "out");
            put(&format!("{d}/value"), &v.to_string());
        }
        None => put(&format!("{d}/direction"), "in"),
    }
}

fn leds_off() {
    let l = "/sys/class/led_anim";
    for k in ["l", "r", "m", "lr", "f1", "f2"] {
        put(&format!("{l}/effect_{k}"), "0");
    }
    put(&format!("{l}/effect_enable"), "0");
    put(&format!("{l}/anim_frames_enable"), "0");
    put(&format!("{l}/frame_hex"), "000000 000000 000000 000000 000000 000000 000000");
    for k in ["max_scale", "max_scale_lr", "max_scale_f1f2"] {
        put(&format!("{l}/{k}"), "0");
    }
}

/// CPU policy: auto = schedutil up to one step below max; performance = flat out;
/// powersave = conservative up to the middle step.
fn cpu(mode: &str) {
    let p = "/sys/devices/system/cpu/cpufreq/policy0";
    let mut f: Vec<u32> = get(&format!("{p}/scaling_available_frequencies")).split_whitespace().filter_map(|x| x.parse().ok()).collect();
    f.sort();
    if f.is_empty() {
        return;
    }
    let (gov, max) = match mode {
        "performance" => ("performance", f[f.len() - 1]),
        "powersave" => ("conservative", f[(f.len() - 1) / 2]),
        _ => ("schedutil", f[f.len().saturating_sub(2)]),
    };
    put(&format!("{p}/scaling_governor"), gov);
    put(&format!("{p}/scaling_min_freq"), &f[0].to_string());
    put(&format!("{p}/scaling_max_freq"), &max.to_string());
}

fn init() {
    gpio(107, Some(1)); // 5 V rail on
    gpio(227, Some(0)); // rumble motor off
    gpio(243, None); // side switch
    leds_off();
    cpu("auto");
    hw::audio_defaults();
    let jack = jack_in();
    hw::update(|s| {
        s.jack = jack;
        s.sink = hw::SINK_DEVICE;
        s.mute = SWITCH_ENABLED && get("/sys/class/gpio/gpio243/value") == "1";
    });
    hw::apply_all();
    let _ = fs::remove_file(asoundrc());
}

// ---------------------------------------------------------------- Wi-Fi / Bluetooth

fn rfkill(kind: &str, on: bool) {
    if let Ok(d) = fs::read_dir("/sys/class/rfkill") {
        for e in d.flatten() {
            let p = e.path();
            if get(&format!("{}/type", p.display())) == kind {
                put(&format!("{}/soft", p.display()), if on { "0" } else { "1" });
            }
        }
    }
}

fn wifi(on: bool) {
    if on {
        rfkill("wlan", true);
        if !running("wpa_supplicant") {
            run("/etc/init.d/wpa_supplicant", &["start"]);
        }
        if !running("udhcpc") {
            run("udhcpc", &["-i", "wlan0", "-b"]);
        }
    } else {
        run("/etc/init.d/wpa_supplicant", &["stop"]);
        kill_all("udhcpc");
        rfkill("wlan", false);
    }
}

fn bluetooth(on: bool) {
    if on {
        rfkill("bluetooth", true);
        if !std::path::Path::new("/sys/class/bluetooth/hci0").exists() {
            kill_all("hciattach");
            put("/proc/bluetooth/sleep/btwrite", "1");
            // power-cycle the radio, then attach it on its UART
            put("/sys/class/rfkill/rfkill0/state", "0");
            sleep(Duration::from_secs(1));
            put("/sys/class/rfkill/rfkill0/state", "1");
            sleep(Duration::from_secs(1));
            spawn("hciattach", &["-n", "ttyS1", "xradio"]);
            let t = Instant::now();
            while !std::path::Path::new("/sys/class/bluetooth/hci0").exists() {
                if t.elapsed() > Duration::from_secs(7) {
                    log("Bluetooth radio did not come up");
                    return;
                }
                sleep(Duration::from_millis(100));
            }
        }
        if !running("bluetoothd") {
            run("/etc/bluetooth/bluetoothd", &["start"]);
            sleep(Duration::from_secs(1));
        }
        if !running("bluealsa") {
            spawn("bluealsa", &["-p", "a2dp-source"]);
            sleep(Duration::from_secs(1));
            run("bluetoothctl", &["power", "on"]);
            run("bluetoothctl", &["pairable", "on"]);
            run("bluetoothctl", &["agent", "NoInputNoOutput"]);
            run("bluetoothctl", &["default-agent"]);
            run("bluetoothctl", &["system-alias", "SaranPod"]);
        }
    } else {
        kill_all("bluealsa");
        if running("bluetoothd") {
            run("bluetoothctl", &["power", "off"]);
            kill_all("bluetoothd");
            sleep(Duration::from_secs(1));
        }
        run("hciconfig", &["hci0", "down"]);
        kill_all("hciattach");
        put("/proc/bluetooth/sleep/btwrite", "0");
        put("/sys/class/rfkill/rfkill0/state", "0");
    }
}

// ---------------------------------------------------------------- audio output

fn asoundrc() -> String {
    format!("{}/.asoundrc", std::env::var("HOME").unwrap_or_else(|_| "/root".into()))
}

/// Address of connected Bluetooth headphones/speakers, if any. Other connected devices
/// (a phone, a TV, a controller) must not take the sound away from the Brick.
fn bt_connected() -> Option<String> {
    // the kernel adds hci0:<handle> for each live connection; checking that is far cheaper
    // than asking the Bluetooth tools every few seconds
    let any = fs::read_dir("/sys/class/bluetooth").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().contains(':'))).unwrap_or(false);
    if !any || !running("bluealsa") {
        return None;
    }
    run("hcitool", &["con"])
        .split_whitespace()
        .filter(|w| w.len() == 17 && w.matches(':').count() == 5)
        .find(|mac| {
            let info = run("bluetoothctl", &["info", mac]);
            info.contains("Connected: yes") && info.contains("Audio Sink")
        })
        .map(String::from)
}

/// Headphones can be connected (their buttons work) without the audio link BlueALSA plays
/// through: then every app fails with "PCM not found". Ask for the profiles again when
/// that has lasted a few checks (detect_sink runs every 3 s).
fn bt_heal_audio(mac: &str) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static MISSING: AtomicU32 = AtomicU32::new(0);
    let path = format!("/org/bluealsa/hci0/dev_{}/a2dpsrc", mac.replace(':', "_"));
    let objs = run("dbus-send", &["--system", "--print-reply", "--dest=org.bluealsa", "/org/bluealsa", "org.freedesktop.DBus.ObjectManager.GetManagedObjects"]);
    if objs.contains(&path) {
        MISSING.store(0, Ordering::Relaxed);
        return;
    }
    if MISSING.fetch_add(1, Ordering::Relaxed) + 1 >= 3 {
        MISSING.store(0, Ordering::Relaxed);
        log(&format!("{mac} is connected without its audio link: connecting it again"));
        let mac = mac.to_string();
        std::thread::spawn(move || {
            run("bluetoothctl", &["disconnect", &mac]);
            sleep(Duration::from_secs(2));
            run("bluetoothctl", &["--timeout", "15", "connect", &mac]);
        });
    }
}

/// Pick the output: USB DAC, else Bluetooth headphones, else the Brick itself.
/// Returns (sink, contents of ~/.asoundrc).
fn detect_sink() -> (i32, String) {
    if let Some(c) = hw::sound_card(false) {
        return (hw::SINK_USB, format!("pcm.!default {{\n    type hw\n    card {c}\n}}\nctl.!default {{\n    type hw\n    card {c}\n}}\n"));
    }
    if let Some(mac) = bt_connected() {
        bt_heal_audio(&mac);
        return (
            hw::SINK_BLUETOOTH,
            format!(
                "defaults.bluealsa.device \"{mac}\"\n\npcm.!default {{\n    type plug\n    slave.pcm {{\n        type bluealsa\n        device \"{mac}\"\n        profile \"a2dp\"\n        delay 0\n    }}\n}}\nctl.!default {{\n    type bluealsa\n}}\n"
            ),
        );
    }
    (hw::SINK_DEVICE, String::new())
}

// ---------------------------------------------------------------- input

const EV_KEY: u16 = 1;
const EV_SW: u16 = 5;
const SW_HEADPHONE: u16 = 2;
const KEY_VOLDOWN: u16 = 114;
const KEY_VOLUP: u16 = 115;
// headphone buttons: Bluetooth (AVRCP, a uinput device bluetoothd adds) and the wired jack
const KEY_NEXTSONG: u16 = 163;
const KEY_PLAYPAUSE: u16 = 164;
const KEY_PREVIOUSSONG: u16 = 165;
const KEY_STOPCD: u16 = 166;
const KEY_PLAYCD: u16 = 200;
const KEY_PAUSECD: u16 = 201;
const KEY_MEDIA: u16 = 226;

const BTN_THUMBL: u16 = 317; // the Brick's two light buttons
const BTN_THUMBR: u16 = 318;

/// Every process with its parent, from /proc.
fn proc_tree() -> Vec<(i32, i32, String)> {
    let mut v = vec![];
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let ppid = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0);
            let cmd = fs::read(format!("/proc/{pid}/cmdline")).map(|b| String::from_utf8_lossy(&b).replace('\0', " ")).unwrap_or_default();
            v.push((pid, ppid, cmd));
        }
    }
    v
}

/// A light button pressed while an app (not Saran's Home, not a game) has the screen.
/// Play/pause goes to the player; the others close the app, and Home opens on the
/// matching screen (it reads the "led" line of /tmp/saranpod_resume when it starts).
fn led_in_app(which: usize) {
    let tree = proc_tree();
    if !pids("saranpod-shell").is_empty() {
        return; // Home has the screen: it handles the button itself
    }
    // the app: a pak run through saranpod-paks (games run an emulator and are left alone)
    let Some(root) = tree.iter().find(|(_, _, c)| c.contains("saranpod-paks run")).map(|t| t.0) else { return };
    let cfg = fs::read_to_string("/mnt/SDCARD/.userdata/tg5040/SaranPod/theme.cfg").unwrap_or_default();
    let acts: Vec<usize> = cfg.lines().find_map(|l| l.strip_prefix("led=")).unwrap_or("0,1").split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let act = acts.get(which).copied().unwrap_or(which);
    match act {
        3 => media_key(KEY_PLAYPAUSE),
        5 => {}
        _ => {
            log(&format!("light button {}: closing the app for Home", which + 1));
            let mut r = fs::read_to_string("/tmp/saranpod_resume").unwrap_or_default();
            r.push_str(&format!("led={act}\n"));
            let _ = fs::write("/tmp/saranpod_resume", r);
            // the app and everything it started
            let mut all = vec![root];
            let mut i = 0;
            while i < all.len() {
                let p = all[i];
                all.extend(tree.iter().filter(|t| t.1 == p).map(|t| t.0));
                i += 1;
            }
            for p in &all {
                unsafe { libc::kill(*p, libc::SIGTERM) };
            }
            // then for sure, for apps that ignore the polite ask (waits here: the daemon calls
            // this on its own thread, and the test command must not exit before it)
            sleep(Duration::from_secs(2));
            for p in &all {
                unsafe { libc::kill(*p, libc::SIGKILL) };
            }
        }
    }
}

/// Send a headphone button to whatever is playing, through the media service.
fn media_key(code: u16) {
    let cmd = match code {
        KEY_NEXTSONG => "next",
        KEY_PREVIOUSSONG => "prev",
        KEY_PLAYCD => "play",
        KEY_PAUSECD | KEY_STOPCD => "pause",
        _ => "toggle",
    };
    eprintln!("headphone button: {cmd}");
    let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-media").arg(cmd).spawn().map(|mut c| std::thread::spawn(move || c.wait()));
}
const BTN_SELECT: u16 = 314;
const BTN_MENU: u16 = 316;

#[repr(C)]
struct InputEvent {
    tv: libc::timeval,
    kind: u16,
    code: u16,
    value: i32,
}

/// Open every input device not open yet (devices can appear after start-up).
fn open_inputs(have: &mut Vec<(std::path::PathBuf, fs::File)>) {
    if let Ok(d) = fs::read_dir("/dev/input") {
        for e in d.flatten() {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with("event") && !have.iter().any(|(q, _)| *q == p) {
                use std::os::unix::fs::OpenOptionsExt;
                if let Ok(f) = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&p) {
                    have.push((p, f));
                }
            }
        }
    }
}

/// Is the headphone plug in? (asks the kernel for the switch state)
fn jack_in() -> bool {
    let mut v = vec![];
    open_inputs(&mut v);
    for (_, f) in v {
        let mut bits = [0u8; 8];
        // EVIOCGSW(len) = _IOC(_IOC_READ, 'E', 0x1b, len)
        let req = (2u64 << 30) | ((bits.len() as u64) << 16) | (0x45 << 8) | 0x1b;
        if unsafe { libc::ioctl(f.as_raw_fd(), req as _, bits.as_mut_ptr()) } >= 0 && bits[0] & (1 << SW_HEADPHONE) != 0 {
            return true;
        }
    }
    false
}

/// Two short buzzes when the side switch mutes.
/// The side switch, gpio 243: 1 = mute (checked on the Brick 2026-12-11).
const SWITCH_ENABLED: bool = true;

fn buzz() {
    put("/sys/class/motor/voltage", "1500000");
    for _ in 0..2 {
        put("/sys/class/gpio/gpio227/value", "1");
        sleep(Duration::from_millis(100));
        put("/sys/class/gpio/gpio227/value", "0");
        sleep(Duration::from_millis(100));
    }
}

fn step(what: u16, dir: i32) {
    match what {
        BTN_MENU => {
            hw::update(|s| s.brightness = (s.brightness + dir).clamp(0, hw::BRIGHTNESS_MAX));
        }
        BTN_SELECT => {
            hw::update(|s| s.colortemp = (s.colortemp + dir).clamp(0, hw::COLORTEMP_MAX));
        }
        _ => {
            hw::update(|s| {
                let v = s.volume() + dir;
                s.set_volume(v)
            });
        }
    }
}

fn daemon() {
    let s = hw::load();
    std::thread::spawn(move || {
        wifi(s.wifi);
        bluetooth(s.bluetooth);
    });

    let mut inputs = vec![];
    open_inputs(&mut inputs);
    let (mut menu, mut select) = (false, false);
    // held volume key: (direction, next repeat)
    let mut held: Option<(i32, Instant)> = None;
    let mut last = Instant::now();
    let mut next_switch = Instant::now();
    let mut next_sink = Instant::now();
    let mut next_bt = Instant::now() + Duration::from_secs(30); // after the start-up attempt
    let bt_starting = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut muted = get("/sys/class/gpio/gpio243/value") == "1";
    let mut sink = -1;

    loop {
        let mut pfds: Vec<libc::pollfd> = inputs.iter().map(|(_, f)| libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        // wake often only while a volume key is held (auto-repeat); otherwise 5 times a second
        let wait = if held.is_some() { 50 } else { 200 };
        unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as _, wait) };
        let now = Instant::now();
        // anything that queued up while the device slept is stale
        let stale = now.duration_since(last) > Duration::from_secs(1);
        last = now;
        // a device that went away reports an error forever: close it (or poll would spin)
        let gone: Vec<usize> = (0..pfds.len()).filter(|&i| pfds[i].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0).collect();
        for &i in gone.iter().rev() {
            inputs.remove(i);
            pfds.remove(i);
        }
        for (i, (path, f)) in inputs.iter().enumerate() {
            if pfds[i].revents == 0 {
                continue;
            }
            let mut ev: InputEvent = unsafe { std::mem::zeroed() };
            let sz = std::mem::size_of::<InputEvent>();
            while unsafe { libc::read(f.as_raw_fd(), &mut ev as *mut _ as *mut libc::c_void, sz) } == sz as isize {
                if stale {
                    continue;
                }
                // every press is noted (time, device, code), so the Brick's extra buttons can be mapped
                if ev.kind == EV_KEY && ev.value == 1 {
                    let _ = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("/tmp/saranpod-keys.log")
                        .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{} {} key {}\n", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() % 86400).unwrap_or(0), path.display(), ev.code).as_bytes()));
                }
                match (ev.kind, ev.code) {
                    (EV_SW, SW_HEADPHONE) => {
                        let on = ev.value != 0;
                        hw::update(|s| s.jack = on);
                    }
                    (EV_KEY, KEY_NEXTSONG | KEY_PLAYPAUSE | KEY_PREVIOUSSONG | KEY_STOPCD | KEY_PLAYCD | KEY_PAUSECD | KEY_MEDIA) if ev.value == 1 => media_key(ev.code),
                    (EV_KEY, BTN_THUMBL | BTN_THUMBR) if ev.value == 1 => {
                        let which = (ev.code - BTN_THUMBL) as usize;
                        std::thread::spawn(move || led_in_app(which));
                    }
                    (EV_KEY, BTN_MENU) => menu = ev.value != 0,
                    (EV_KEY, BTN_SELECT) => select = ev.value != 0,
                    (EV_KEY, KEY_VOLUP | KEY_VOLDOWN) if ev.value <= 1 => {
                        let dir = if ev.code == KEY_VOLUP { 1 } else { -1 };
                        if ev.value == 1 {
                            step(if menu { BTN_MENU } else if select { BTN_SELECT } else { 0 }, dir);
                            held = Some((dir, now + Duration::from_millis(300)));
                        } else if held.map(|h| h.0) == Some(dir) {
                            held = None;
                        }
                    }
                    _ => {}
                }
            }
        }
        if stale {
            menu = false;
            select = false;
            held = None;
        }
        if let Some((dir, at)) = held {
            if now >= at {
                step(if menu { BTN_MENU } else if select { BTN_SELECT } else { 0 }, dir);
                held = Some((dir, at + Duration::from_millis(100)));
            }
        }
        if SWITCH_ENABLED && now >= next_switch {
            next_switch = now + Duration::from_millis(200);
            let v = get("/sys/class/gpio/gpio243/value");
            if v == "0" || v == "1" {
                let m = v == "1";
                if m != muted {
                    muted = m;
                    hw::update(|s| s.mute = m);
                    if m {
                        buzz();
                    }
                }
            }
        }
        if now >= next_bt {
            // Bluetooth set on but its radio or service gone (it came up too early at boot,
            // or an app stopped it): bring it back, off the input thread
            next_bt = now + Duration::from_secs(15);
            let s = hw::load();
            if s.bluetooth && !bt_starting.load(std::sync::atomic::Ordering::Relaxed)
                && (!std::path::Path::new("/sys/class/bluetooth/hci0").exists() || !running("bluetoothd") || !running("bluealsa"))
            {
                log("Bluetooth is on in Settings but not running: starting it");
                let flag = bt_starting.clone();
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
                std::thread::spawn(move || {
                    bluetooth(true);
                    flag.store(false, std::sync::atomic::Ordering::Relaxed);
                });
            }
        }
        if now >= next_sink {
            next_sink = now + Duration::from_secs(3);
            open_inputs(&mut inputs);
            let (k, rc) = detect_sink();
            if k != sink {
                sink = k;
                if rc.is_empty() {
                    let _ = fs::remove_file(asoundrc());
                } else {
                    let _ = fs::write(asoundrc(), rc);
                }
                hw::update(|s| s.sink = k);
                log(&format!("audio output -> {}", ["device", "bluetooth", "usb"][k as usize]));
            }
        }
    }
}

// ---------------------------------------------------------------- power

fn stop_everything() {
    let me = std::process::id() as i32;
    let victims = || -> Vec<i32> {
        let mut v = vec![];
        if let Ok(d) = fs::read_dir("/proc") {
            for e in d.flatten() {
                let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
                // skip init, ourselves and kernel threads (no command line)
                if pid <= 1 || pid == me || fs::read(format!("/proc/{pid}/cmdline")).map(|c| c.is_empty()).unwrap_or(true) {
                    continue;
                }
                v.push(pid);
            }
        }
        v
    };
    for p in victims() {
        unsafe { libc::kill(p, libc::SIGTERM) };
    }
    let t = Instant::now();
    while !victims().is_empty() && t.elapsed() < Duration::from_millis(1500) {
        sleep(Duration::from_millis(100));
    }
    for p in victims() {
        unsafe { libc::kill(p, libc::SIGKILL) };
    }
    unsafe { libc::sync() };
    // swap off
    for l in get("/proc/swaps").lines().skip(1) {
        if let Some(dev) = l.split_whitespace().next() {
            if let Ok(c) = std::ffi::CString::new(dev) {
                unsafe { libc::swapoff(c.as_ptr()) };
            }
        }
    }
    // unmount the SD card (and anything mounted on top of it), deepest first
    let mut mounts: Vec<String> = get("/proc/mounts").lines().filter_map(|l| l.split_whitespace().nth(1).map(|m| m.replace("\\040", " "))).filter(|m| m.starts_with("/mnt/SDCARD")).collect();
    mounts.sort_by_key(|m| std::cmp::Reverse(m.len()));
    for m in mounts {
        if let Ok(c) = std::ffi::CString::new(m) {
            unsafe { libc::umount2(c.as_ptr(), libc::MNT_DETACH) };
        }
    }
    unsafe { libc::sync() };
}

/// Tell the power chip (AXP2202 on I2C bus 6) to cut power: mask and clear its wake-up
/// interrupts, then set the power-off bit. Without this the Brick can wake straight back up.
fn pmic_off() {
    const I2C_SLAVE: u64 = 0x0703;
    const I2C_SLAVE_FORCE: u64 = 0x0706;
    let Ok(f) = fs::OpenOptions::new().read(true).write(true).open("/dev/i2c-6") else { return };
    let fd = f.as_raw_fd();
    unsafe {
        if libc::ioctl(fd, I2C_SLAVE as _, 0x34) < 0 && libc::ioctl(fd, I2C_SLAVE_FORCE as _, 0x34) < 0 {
            return;
        }
    }
    let w = |reg: u8, val: u8| unsafe { libc::write(fd, [reg, val].as_ptr() as *const libc::c_void, 2) };
    for r in 0x40..=0x44 {
        w(r, 0x00);
    }
    for r in 0x48..=0x4c {
        w(r, 0xff);
    }
    w(0x22, 0x0a);
    sleep(Duration::from_millis(50));
    w(0x27, 0x01);
    sleep(Duration::from_secs(1));
}

fn power(off: bool) -> ! {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::sigprocmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
    log(if off { "power off" } else { "restart" });
    stop_everything();
    if off {
        sleep(Duration::from_millis(500));
        pmic_off();
        unsafe { libc::reboot(libc::RB_POWER_OFF) };
    } else {
        unsafe { libc::reboot(libc::RB_AUTOBOOT) };
    }
    std::process::exit(1)
}

// ---------------------------------------------------------------- main

fn level(arg: Option<&String>, cur: i32, max: i32) -> i32 {
    match arg.map(|s| s.as_str()) {
        Some("+") => cur + 1,
        Some("-") => cur - 1,
        Some(n) => n.parse().unwrap_or(cur),
        None => cur,
    }
    .clamp(0, max)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let on = |i: usize| a.get(i).map(|s| s == "on" || s == "1").unwrap_or(true);
    match a.first().map(|s| s.as_str()) {
        None | Some("daemon") => daemon(),
        Some("init") => init(),
        // after a pak: put back what it may have changed (CPU, LEDs, volume, brightness, colour)
        Some("restore") => {
            leds_off();
            cpu("auto");
            hw::apply_all();
        }
        Some("status") => {
            let s = hw::load();
            let (b, c) = hw::battery();
            print!("{}", s.to_text());
            println!("battery {b}%{}", if c { " charging" } else { "" });
        }
        Some("vol") => {
            let s = hw::update(|s| {
                let v = level(a.get(1), s.volume(), hw::VOLUME_MAX);
                s.set_volume(v)
            });
            println!("volume {}", s.volume());
        }
        Some("bright") => {
            let s = hw::update(|s| s.brightness = level(a.get(1), s.brightness, hw::BRIGHTNESS_MAX));
            println!("brightness {}", s.brightness);
        }
        Some("led") => led_in_app(a.get(1).and_then(|v| v.parse().ok()).unwrap_or(0)), // test a light button
        Some("cpu") => cpu(a.get(1).map(|s| s.as_str()).unwrap_or("auto")),
        Some("wifi") => {
            hw::update(|s| s.wifi = on(1));
            wifi(on(1));
        }
        // Bluetooth devices, for Settings: one line each, "MAC|name|paired|connected|icon"
        Some("bt-devices") => {
            for line in run("bluetoothctl", &["devices"]).lines() {
                let mut w = line.splitn(3, ' ');
                let (Some("Device"), Some(mac), name) = (w.next(), w.next(), w.next()) else { continue };
                let info = run("bluetoothctl", &["info", mac]);
                let field = |k: &str| info.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default();
                let name = Some(field("Name:")).filter(|n| !n.is_empty()).unwrap_or_else(|| name.unwrap_or("").to_string());
                println!("{mac}|{name}|{}|{}|{}", field("Paired:") == "yes", field("Connected:") == "yes", field("Icon:"));
            }
        }
        // look for devices in pairing mode for a while
        Some("bt-scan") => {
            let secs = a.get(1).cloned().unwrap_or_else(|| "20".into());
            run("bluetoothctl", &["pairable", "on"]);
            run("bluetoothctl", &["--timeout", &secs, "scan", "on"]);
        }
        Some("bt-pair") | Some("bt-connect") | Some("bt-disconnect") | Some("bt-forget") => {
            let Some(mac) = a.get(1).filter(|m| m.len() == 17) else { return };
            match a[0].as_str() {
                "bt-pair" => {
                    log(&format!("pairing {mac}"));
                    run("bluetoothctl", &["--timeout", "25", "pair", mac]);
                    run("bluetoothctl", &["trust", mac]);
                    run("bluetoothctl", &["--timeout", "15", "connect", mac]);
                }
                "bt-connect" => {
                    run("bluetoothctl", &["--timeout", "15", "connect", mac]);
                }
                "bt-disconnect" => {
                    run("bluetoothctl", &["disconnect", mac]);
                }
                _ => {
                    log(&format!("forgetting {mac}"));
                    run("bluetoothctl", &["remove", mac]);
                }
            }
            let info = run("bluetoothctl", &["info", mac]);
            println!("{}", if info.contains("Connected: yes") { "connected" } else if info.contains("Paired: yes") { "paired" } else { "not paired" });
        }
        Some("bt") => {
            hw::update(|s| s.bluetooth = on(1));
            bluetooth(on(1));
        }
        Some("poweroff") => power(true),
        Some("reboot") => power(false),
        Some(x) => {
            eprintln!("saranpod-sysd: unknown command {x}");
            std::process::exit(2);
        }
    }
}
