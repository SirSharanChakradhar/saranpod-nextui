//! Claude Code questions on the Brick. A background thread polls `saranpod-bridge` on the PC;
//! when Claude asks a yes/no question, any SaranPod screen shows an alert over itself
//! (and wakes the screen). A = Allow, X = Deny, B = leave it to the laptop.
//!
//! Settings come from /mnt/SDCARD/.userdata/tg5040/SaranPod/apps.cfg: bridge=, bridge_key=.
use crate::gfx::{self, Align, F, Gfx, H, W};
use crate::widgets as wd;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;
use std::time::Duration;

const CFG: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod/apps.cfg";
const FLAG: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod/claude-approvals";
/// How long the PC waits for an answer (matches saranpod-bridge).
pub const WAIT_SECS: i64 = 90;
pub const ORANGE: u32 = 0xffd97757;

// joystick buttons (same on every SaranPod app)
const BTN_B: u8 = 0;
const BTN_A: u8 = 1;
const BTN_X: u8 = 3;

#[derive(Clone, Default)]
pub struct Ask {
    pub id: u64,
    pub tool: String,
    pub detail: String,
    pub project: String,
    pub asked: i64, // PC clock
}

#[derive(Clone, Default)]
pub struct Status {
    pub reachable: bool,
    pub host: String,
    pub five: Option<(f32, i64)>, // used %, resets at (unix)
    pub week: Option<(f32, i64)>,
    pub model: String,
    pub usage_at: i64,
    pub pending: Vec<Ask>,
    pub skew: i64, // PC clock minus ours
}

pub struct Watcher {
    rx: Receiver<Status>,
    pub status: Status,
    approvals: Arc<AtomicBool>,
    url: String,
    key: String,
    dismissed: HashSet<u64>,
    /// a new question arrived: the app should wake its screen
    pub wake: bool,
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Watcher {
    /// Starts polling if the bridge is set up in apps.cfg.
    pub fn start() -> Option<Watcher> {
        let cfg = std::fs::read_to_string(CFG).ok()?;
        let get = |k: &str| cfg.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let (url, key) = (get("bridge")?, get("bridge_key")?);
        let (tx, rx) = channel();
        let approvals = Arc::new(AtomicBool::new(std::path::Path::new(FLAG).exists()));
        let (u, k, on) = (url.clone(), key.clone(), approvals.clone());
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(2)).timeout(Duration::from_secs(4)).build();
            loop {
                let a = on.load(Ordering::Relaxed) as u8;
                let st = agent.get(&format!("{u}/status?approvals={a}")).set("X-Key", &k).call().ok().and_then(|r| r.into_json::<serde_json::Value>().ok()).map(parse).unwrap_or_default();
                let ok = st.reachable;
                if tx.send(st).is_err() {
                    return;
                }
                // quick while the PC answers (questions show up fast), slow when it's away
                std::thread::sleep(Duration::from_millis(if ok { 1500 } else { 10_000 }));
            }
        });
        Some(Watcher { rx, status: Status::default(), approvals, url, key, dismissed: HashSet::new(), wake: false })
    }

    pub fn approvals_on(&self) -> bool {
        self.approvals.load(Ordering::Relaxed)
    }

    pub fn set_approvals(&mut self, on: bool) {
        self.approvals.store(on, Ordering::Relaxed);
        if on {
            let _ = std::fs::write(FLAG, "1");
        } else {
            let _ = std::fs::remove_file(FLAG);
        }
    }

    /// Take the latest status. True if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(s) = self.rx.try_recv() {
            let fresh = s.pending.iter().any(|p| !self.status.pending.iter().any(|q| q.id == p.id));
            if fresh && self.approvals_on() {
                self.wake = true;
            }
            self.status = s;
            changed = true;
        }
        let live: HashSet<u64> = self.status.pending.iter().map(|p| p.id).collect();
        self.dismissed.retain(|id| live.contains(id));
        changed
    }

    /// The question to show as an alert right now, if any.
    pub fn alert(&self) -> Option<&Ask> {
        if !self.approvals_on() {
            return None;
        }
        self.status.pending.iter().find(|p| !self.dismissed.contains(&p.id))
    }

    pub fn answer(&mut self, id: u64, allow: bool) {
        self.status.pending.retain(|q| q.id != id);
        let (url, key) = (self.url.clone(), self.key.clone());
        std::thread::spawn(move || {
            let _ = ureq::post(&format!("{url}/answer")).set("X-Key", &key).timeout(Duration::from_secs(4)).send_json(serde_json::json!({ "id": id, "allow": allow }));
        });
    }

    /// Buttons while an alert is up. Returns true if the button was used.
    pub fn button(&mut self, b: u8) -> bool {
        let Some(id) = self.alert().map(|a| a.id) else { return false };
        match b {
            BTN_A => self.answer(id, true),
            BTN_X => self.answer(id, false),
            BTN_B => {
                self.dismissed.insert(id);
            }
            _ => {}
        }
        true // nothing else reacts while the alert is up
    }

    /// Seconds left before the PC gives up and asks in the terminal.
    pub fn seconds_left(&self, a: &Ask) -> i64 {
        (WAIT_SECS - (unix_now() + self.status.skew - a.asked)).clamp(0, WAIT_SECS)
    }

    /// iOS-style alert over the current screen.
    pub fn draw_alert(&self, g: &mut Gfx) {
        let Some(a) = self.alert().cloned() else { return };
        let behind = gfx::backdrop(&g.px);
        g.blit(&behind);
        g.rect(0.0, 0.0, W as f32, H as f32, 0x66000000);
        let (w, h) = (700.0f32, 420.0f32);
        let (x, y) = (W as f32 / 2.0 - w / 2.0, H as f32 / 2.0 - h / 2.0 - 10.0);
        g.shadow(x, y, w, h, 40.0, 2.5);
        g.glass(x, y, w, h, 40.0);
        g.pill(x, y, w, h, 40.0, 0x40000000);
        // header
        g.circle(x + 58.0, y + 60.0, 28.0, ORANGE);
        g.glyph("sparkle", x + 58.0, y + 60.0, 30.0, 0xffffffff);
        g.text(F::Bold, 28.0, "Claude is asking", x + 102.0, y + 56.0, 0xffffffff, Align::Left);
        let more = self.status.pending.len().saturating_sub(1);
        let sub = format!("{} · {}{}", a.tool, if a.project.is_empty() { self.status.host.clone() } else { a.project.clone() }, if more > 0 { format!(" · {more} more") } else { String::new() });
        let sub = g.fit(F::Med, 19.0, &sub, w - 140.0);
        g.text(F::Med, 19.0, &sub, x + 102.0, y + 84.0, 0xb3ffffff, Align::Left);
        // what it wants to do
        let (bx, by, bw) = (x + 30.0, y + 112.0, w - 60.0);
        g.pill(bx, by, bw, 150.0, 20.0, 0x59000000);
        for (k, l) in wd::wrap(g, F::Med, 19.0, &a.detail, bw - 40.0, 5).iter().enumerate() {
            g.text(F::Med, 19.0, l, bx + 20.0, by + 32.0 + k as f32 * 26.0, 0xf2ffffff, Align::Left);
        }
        // time left
        let left = self.seconds_left(&a);
        let frac = left as f32 / WAIT_SECS as f32;
        g.pill(bx, by + 168.0, bw, 6.0, 3.0, 0x26ffffff);
        g.pill(bx, by + 168.0, (bw * frac).max(6.0), 6.0, 3.0, if left < 20 { 0xffff453a } else { ORANGE });
        g.text(F::Med, 16.0, &format!("{left}s, then it asks on the laptop"), bx, by + 200.0, 0x99ffffff, Align::Left);
        // buttons
        let (b_y, b_h) = (y + h - 92.0, 66.0);
        let half = (w - 60.0 - 16.0) / 2.0;
        let deny_x = x + 30.0;
        let allow_x = deny_x + half + 16.0;
        g.pill(deny_x, b_y, half, b_h, b_h / 2.0, 0x33ffffff);
        g.pill(allow_x, b_y, half, b_h, b_h / 2.0, 0xff0a84ff);
        let badge = |g: &mut Gfx, cx: f32, cy: f32, t: &str, bg: u32, fg: u32| {
            g.circle(cx, cy, 15.0, bg);
            g.text(F::Bold, 16.0, t, cx, cy + 6.0, fg, Align::Center);
        };
        badge(g, deny_x + half / 2.0 - 52.0, b_y + b_h / 2.0, "X", 0xffffffff, 0xff1c1c1e);
        g.text(F::Bold, 24.0, "Deny", deny_x + half / 2.0 + 14.0, b_y + b_h / 2.0 + 9.0, 0xffffffff, Align::Center);
        badge(g, allow_x + half / 2.0 - 56.0, b_y + b_h / 2.0, "A", 0xffffffff, 0xff0a84ff);
        g.text(F::Bold, 24.0, "Allow", allow_x + half / 2.0 + 12.0, b_y + b_h / 2.0 + 9.0, 0xffffffff, Align::Center);
        wd::hints(g, &[], &[("B", "Ask on the laptop")]);
    }
}

fn parse(v: serde_json::Value) -> Status {
    let lim = &v["usage"]["rate_limits"];
    let win = |w: &str| lim[w]["used_percentage"].as_f64().map(|p| (p as f32, lim[w]["resets_at"].as_i64().unwrap_or(0)));
    Status {
        reachable: true,
        host: v["host"].as_str().unwrap_or("").to_string(),
        five: win("five_hour"),
        week: win("seven_day"),
        model: v["usage"]["model"].as_str().unwrap_or("").to_string(),
        usage_at: v["usage_at"].as_i64().unwrap_or(0),
        skew: v["now"].as_i64().map(|n| n - unix_now()).unwrap_or(0),
        pending: v["pending"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| Ask {
                        id: p["id"].as_u64().unwrap_or(0),
                        tool: p["tool"].as_str().unwrap_or("?").to_string(),
                        detail: p["detail"].as_str().unwrap_or("").to_string(),
                        project: p["project"].as_str().unwrap_or("").to_string(),
                        asked: p["asked"].as_i64().unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}
