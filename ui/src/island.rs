//! The island: a black pill at the top centre that springs open when the volume or the
//! brightness changes (by the keys, Control Centre or Settings), shows the level, and
//! shrinks away a moment later. Its look follows the Isle extension on the desktop:
//! a closed pill that grows wide with a little overshoot, an icon, a thin white level bar
//! and the value.
use crate::gfx::{Align, Gfx, F, W};
use std::time::{Duration, Instant};

const OPEN_MS: f32 = 340.0; // growing open, with a spring
const CLOSE_MS: f32 = 260.0; // shrinking away
const HOLD: Duration = Duration::from_millis(1500); // how long it stays after the last change
const POLL: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Volume,
    Brightness,
}

pub struct Island {
    kind: Kind,
    value: i32,
    max: i32,
    shown: Option<Instant>,   // when it began to open
    changed: Option<Instant>, // the last change
    last: Option<(i32, i32, bool)>, // (volume, brightness, mute) last seen
    polled: Instant,
    icon: &'static str,
}

impl Default for Island {
    fn default() -> Self {
        Island { kind: Kind::Volume, value: 0, max: 1, shown: None, changed: None, last: None, polled: Instant::now(), icon: "speaker" }
    }
}

/// An overshooting ease-out (0 → 1, passing a little beyond 1 first).
fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c = 1.9;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

impl Island {
    /// Look at the saved volume and brightness; open the island when one changed.
    /// Returns true while it needs drawing.
    pub fn poll(&mut self) -> bool {
        if self.polled.elapsed() >= POLL {
            self.polled = Instant::now();
            let s = saranpod_hw::load();
            let now = (s.volume(), s.brightness, s.mute);
            if let Some(last) = self.last {
                let kind = if now.1 != last.1 { Some(Kind::Brightness) } else if now.0 != last.0 || now.2 != last.2 { Some(Kind::Volume) } else { None };
                if let Some(k) = kind {
                    self.kind = k;
                    (self.value, self.max) = match k {
                        Kind::Volume => (if s.mute && s.mute_volume == 0 { 0 } else { now.0 }, saranpod_hw::VOLUME_MAX),
                        Kind::Brightness => (now.1, saranpod_hw::BRIGHTNESS_MAX),
                    };
                    self.icon = match k {
                        Kind::Brightness => "sun",
                        Kind::Volume if s.sink == saranpod_hw::SINK_BLUETOOTH => "bluetooth",
                        Kind::Volume if s.jack || s.sink == saranpod_hw::SINK_USB => "headphones",
                        Kind::Volume => "speaker",
                    };
                    // a new change while it is open keeps it open; otherwise it opens again
                    if !self.live() {
                        self.shown = Some(Instant::now());
                    }
                    self.changed = Some(Instant::now());
                }
            }
            self.last = Some(now);
        }
        self.live()
    }

    /// Open or closing: it needs frames.
    pub fn live(&self) -> bool {
        self.changed.is_some_and(|c| c.elapsed() < HOLD + Duration::from_millis(CLOSE_MS as u64))
    }

    pub fn draw(&self, g: &mut Gfx) {
        let (Some(shown), Some(changed)) = (self.shown, self.changed) else { return };
        if !self.live() {
            return;
        }
        let open = spring(shown.elapsed().as_secs_f32() * 1000.0 / OPEN_MS);
        let closing = changed.elapsed().saturating_sub(HOLD).as_secs_f32() * 1000.0 / CLOSE_MS;
        let close = 1.0 - (1.0 - closing.clamp(0.0, 1.0)).powi(2); // ease in
        let k = (open * (1.0 - close)).max(0.0);
        if k <= 0.01 {
            return;
        }
        // closed pill 120×44, open 440×68
        let w = 120.0 + (440.0 - 120.0) * k;
        let h = 44.0 + (68.0 - 44.0) * k.min(1.0);
        let x = (W as f32 - w) / 2.0;
        let y = 10.0;
        g.pill(x, y + 3.0, w, h, h / 2.0, 0x59000000); // soft shadow
        g.pill(x, y, w, h, h / 2.0, 0xff000000);
        g.pill(x + 1.0, y + 1.0, w - 2.0, 1.5, 1.0, 0x1affffff); // the Isle edge light
        // the contents fade in once it is mostly open
        let a = ((k - 0.55) / 0.35).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let alpha = |c: u32| ((((c >> 24) as f32 * a) as u32) << 24) | (c & 0x00ffffff);
        let cy = y + h / 2.0;
        let (lx, rx) = (x + 34.0, x + w - 30.0);
        g.glyph(self.icon, lx + 4.0, cy, 30.0, alpha(0xffffffff));
        let pct = (self.value as f32 / self.max.max(1) as f32).clamp(0.0, 1.0);
        let label = format!("{}", (pct * 100.0).round() as i32);
        let tw = 58.0;
        g.text(F::Semi, 24.0, &label, rx, cy + 8.5, alpha(0xffffffff), Align::Right);
        let (bx0, bx1) = (lx + 34.0, rx - tw - 4.0);
        g.pill(bx0, cy - 4.0, bx1 - bx0, 8.0, 4.0, alpha(0x2effffff));
        if pct > 0.0 {
            g.pill(bx0, cy - 4.0, ((bx1 - bx0) * pct).max(8.0), 8.0, 4.0, alpha(0xffffffff));
        }
    }
}
