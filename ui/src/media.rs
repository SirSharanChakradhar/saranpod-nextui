//! Client for saranpod-media, the system's media service: what is playing in any app
//! (Saran Music, or an MPRIS player like Boombrick), and play/pause/next for it.
//! When the service isn't running, Saran Music is asked directly.
use crate::ipc::{self, State};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub const SOCK: &str = "/tmp/saranpod-media.sock";

/// What is playing, from the media service, with the app it comes from.
#[derive(Clone, Debug, Default)]
pub struct Now {
    pub state: State,
    pub app: String,    // "Saran Music", "Boombrick", or "" for nothing
    pub saran: bool,    // it is Saran Music (lyrics, queue and stars work)
}

fn request(req: &Value) -> Option<Value> {
    let mut s = UnixStream::connect(SOCK).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(500))).ok()?;
    let mut line = req.to_string();
    line.push('\n');
    s.write_all(line.as_bytes()).ok()?;
    let mut out = String::new();
    BufReader::new(s).read_line(&mut out).ok()?;
    serde_json::from_str(&out).ok()
}

/// The now playing of the whole system.
pub fn now() -> Now {
    match request(&json!({"cmd": "status"})) {
        Some(v) => Now {
            state: State::from_json(&v),
            app: v["app"].as_str().unwrap_or_default().to_string(),
            saran: v["source"].as_str() == Some("saran"),
        },
        None => {
            let state = ipc::state().unwrap_or_default();
            let app = if state.song.is_some() { "Saran Music".into() } else { String::new() };
            Now { state, app, saran: true }
        }
    }
}

/// play/pause/next/prev/toggle for whatever is playing.
pub fn send(cmd: &str) -> bool {
    request(&json!({"cmd": cmd})).is_some_and(|v| v["ok"].as_bool() == Some(true)) || ipc::send(cmd)
}
