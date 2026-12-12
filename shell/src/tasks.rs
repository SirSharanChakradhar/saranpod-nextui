//! Task manager: what is running besides Home (apps left in the background and Saran's
//! services), with CPU and memory, and a way to stop or restart each.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

const BG: &str = "/tmp/saranpod-bg";
const PAKS: &str = "/usr/saranpod/bin/saranpod-paks";

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    App,     // a pak in the background: Stop
    Service, // restarted by its loop in boot.sh: Restart
    Home,    // Saran's Home itself: shown, not touched
    System,  // stock daemons with no restart loop (Wi-Fi, Bluetooth): shown, not touched
}

pub struct Task {
    pub key: String, // "app:<name>" or "svc:<process>"
    pub name: String,
    pub kind: Kind,
    pub pids: Vec<i32>,
    pub cpu: f32, // percent of one core, since the last look
    pub mem_kb: u64,
}

impl Task {
    pub fn info(&self) -> String {
        let mem = if self.mem_kb >= 1024 { format!("{} MB", self.mem_kb / 1024) } else { format!("{} KB", self.mem_kb) };
        format!("{:.0}% · {mem}", self.cpu)
    }
}

/// Services: (process name, shown as, restartable). Saran's own run in restart loops
/// (boot.sh); the stock Wi-Fi and Bluetooth daemons don't, so they are only shown.
const SERVICES: [(&str, &str, bool); 6] = [
    ("saranpod-sysd", "System daemon", true),
    ("saranpod-media", "Media service", true),
    ("saranpod-sshd", "Remote login", true),
    ("bluetoothd", "Bluetooth", false),
    ("bluealsa", "Bluetooth audio", false),
    ("wpa_supplicant", "Wi-Fi", false),
];

fn pids_named(name: &str) -> Vec<i32> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
            let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
            if comm.trim() == name || (name.len() > 15 && comm.trim() == &name[..15]) {
                v.push(pid);
            }
        }
    }
    v
}

/// utime + stime of a process, in clock ticks.
fn ticks(pid: i32) -> u64 {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    // fields after the ")" that closes the name
    let f: Vec<&str> = s.rsplit_once(')').map(|(_, r)| r.split_whitespace().collect()).unwrap_or_default();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    n(11) + n(12)
}

fn rss_kb(pid: i32) -> u64 {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

/// Every process of the app: the ones recorded and all their descendants.
fn with_children(pids: &[i32]) -> Vec<i32> {
    let mut parent: HashMap<i32, i32> = HashMap::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
            let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let pp = s.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0);
            parent.insert(pid, pp);
        }
    }
    let mut all: Vec<i32> = pids.to_vec();
    let mut i = 0;
    while i < all.len() {
        let p = all[i];
        for (&c, &pp) in &parent {
            if pp == p && !all.contains(&c) {
                all.push(c);
            }
        }
        i += 1;
    }
    all
}

/// Last look: key -> (ticks, when), for CPU between looks.
static SEEN: LazyLock<Mutex<HashMap<String, (u64, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Cached list: refreshed at most every 2 s (Settings asks every frame).
static LIST: LazyLock<Mutex<(Option<Instant>, Vec<(String, String, Kind, Vec<i32>, f32, u64)>)>> = LazyLock::new(|| Mutex::new((None, vec![])));

fn measure(key: &str, pids: &[i32]) -> (f32, u64) {
    let t: u64 = pids.iter().map(|&p| ticks(p)).sum();
    let mem: u64 = pids.iter().map(|&p| rss_kb(p)).sum();
    let now = Instant::now();
    let mut seen = SEEN.lock().unwrap();
    let cpu = match seen.get(key) {
        Some(&(t0, at)) if t >= t0 => {
            let secs = now.duration_since(at).as_secs_f32().max(0.1);
            (t - t0) as f32 / 100.0 / secs * 100.0 // 100 ticks a second
        }
        _ => 0.0,
    };
    seen.insert(key.to_string(), (t, now));
    (cpu, mem)
}

pub fn list() -> Vec<Task> {
    let mut l = LIST.lock().unwrap();
    if l.0.is_none_or(|t| t.elapsed().as_secs_f32() >= 2.0) {
        let mut v = vec![];
        if let Ok(rd) = std::fs::read_dir(BG) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let pids: Vec<i32> = std::fs::read_to_string(e.path())
                    .unwrap_or_default()
                    .split_whitespace()
                    .filter_map(|p| p.parse().ok())
                    .filter(|p| unsafe { libc::kill(*p, 0) } == 0)
                    .collect();
                if pids.is_empty() {
                    continue;
                }
                let all = with_children(&pids);
                let key = format!("app:{name}");
                let (cpu, mem) = measure(&key, &all);
                v.push((key, name.trim_end_matches(".pak").to_string(), Kind::App, pids, cpu, mem));
            }
        }
        let me = std::process::id() as i32;
        let (cpu, mem) = measure("home", &[me]);
        v.push(("home".into(), "Home (Saran)".into(), Kind::Home, vec![me], cpu, mem));
        for (proc_, shown, restart) in SERVICES {
            let pids = pids_named(proc_);
            if pids.is_empty() {
                continue;
            }
            let key = format!("svc:{proc_}");
            let (cpu, mem) = measure(&key, &pids);
            v.push((key, shown.to_string(), if restart { Kind::Service } else { Kind::System }, pids, cpu, mem));
        }
        *l = (Some(Instant::now()), v);
    }
    l.1.iter().map(|(key, name, kind, pids, cpu, mem)| Task { key: key.clone(), name: name.clone(), kind: *kind, pids: pids.clone(), cpu: *cpu, mem_kb: *mem }).collect()
}

/// Stop a background app, or restart a service (its loop starts it again).
pub fn act(key: &str) -> Option<String> {
    let t = list().into_iter().find(|t| t.key == key)?;
    LIST.lock().unwrap().0 = None; // look again next time
    match t.kind {
        Kind::App => {
            let name = key.strip_prefix("app:").unwrap_or("");
            let _ = std::process::Command::new(PAKS).args(["stop-background", name]).status();
            Some(format!("Stopped {}", t.name))
        }
        Kind::Service => {
            for p in &t.pids {
                unsafe { libc::kill(*p, libc::SIGTERM) };
            }
            Some(format!("Restarting {}", t.name))
        }
        Kind::Home | Kind::System => None,
    }
}
