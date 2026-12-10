//! SaranPod Music service protocol: one JSON line per request over a Unix socket.
//! The music service plays in the background; the Music app and the theme's
//! music widget are both just remote controls for it.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub const SOCK: &str = "/tmp/saranpod-music.sock";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
    pub suffix: String,
    pub duration: u32,
    pub starred: bool,
}

impl Song {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "title": self.title, "artist": self.artist, "album": self.album,
               "cover": self.cover, "suffix": self.suffix, "duration": self.duration, "starred": self.starred})
    }
    pub fn from_json(v: &Value) -> Song {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        Song {
            id: s("id"),
            title: s("title"),
            artist: s("artist"),
            album: s("album"),
            cover: s("cover"),
            suffix: s("suffix"),
            duration: v["duration"].as_u64().unwrap_or(0) as u32,
            starred: v["starred"].as_bool().unwrap_or(false),
        }
    }
}

/// What the service reports.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub song: Option<Song>,
    pub next: Option<Song>,
    pub index: usize,
    pub count: usize,
    pub playing: bool,
    pub position: f32,
    pub duration: f32,
    pub loaded: f32,
    pub buffering: bool,
    pub error: Option<String>,
    pub serial: u64,
    pub level: f32, // 0..1 recent peak, for meters
    pub art: String, // cover image file (in /tmp) of the current song
    pub repeat: u8,  // 0 off, 1 all, 2 one
}

impl State {
    pub fn from_json(v: &Value) -> State {
        let song = |k: &str| if v[k].is_object() { Some(Song::from_json(&v[k])) } else { None };
        State {
            song: song("song"),
            next: song("next"),
            index: v["index"].as_u64().unwrap_or(0) as usize,
            count: v["count"].as_u64().unwrap_or(0) as usize,
            playing: v["playing"].as_bool().unwrap_or(false),
            position: v["position"].as_f64().unwrap_or(0.0) as f32,
            duration: v["duration"].as_f64().unwrap_or(0.0) as f32,
            loaded: v["loaded"].as_f64().unwrap_or(0.0) as f32,
            buffering: v["buffering"].as_bool().unwrap_or(false),
            error: v["error"].as_str().map(String::from),
            serial: v["serial"].as_u64().unwrap_or(0),
            level: v["level"].as_f64().unwrap_or(0.0) as f32,
            repeat: v["repeat"].as_u64().unwrap_or(0) as u8,
            art: v["art"].as_str().unwrap_or_default().to_string(),
        }
    }
}

/// Send one request and read one reply (None if the service isn't running).
pub fn request(req: &Value) -> Option<Value> {
    request_wait(req, 800)
}

/// Like `request`, waiting up to `ms` for the answer (lyrics come from the server).
pub fn request_wait(req: &Value, ms: u64) -> Option<Value> {
    let mut s = UnixStream::connect(SOCK).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(ms))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(800))).ok()?;
    let mut line = req.to_string();
    line.push('\n');
    s.write_all(line.as_bytes()).ok()?;
    let mut out = String::new();
    BufReader::new(s).read_line(&mut out).ok()?;
    serde_json::from_str(&out).ok()
}

pub fn send(cmd: &str) -> bool {
    request(&json!({"cmd": cmd})).is_some()
}

pub fn state() -> Option<State> {
    request(&json!({"cmd": "status"})).map(|v| State::from_json(&v))
}

pub fn running() -> bool {
    UnixStream::connect(SOCK).is_ok()
}
