//! MPRIS players on the system bus.
//!
//! The Brick has no session bus, so players sit on the system bus. Some take a
//! well-known org.mpris.MediaPlayer2.* name. Others, like Boombrick, only export an
//! org.mpris.MediaPlayer2.Player object for BlueZ on their own connection, at a path
//! of their choosing. So every connection is probed once at the usual paths, and
//! what answers is remembered.
use crate::Player;
use serde_json::{json, Value};
use std::collections::HashMap;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedValue, Value as Zv};

const IFACE: &str = "org.mpris.MediaPlayer2.Player";
/// Where players put their MPRIS object: the standard path, then ones known apps use.
const PATHS: [&str; 2] = ["/org/mpris/MediaPlayer2", "/org/boombrick/player"];

pub struct Bus {
    conn: Connection,
    /// D-Bus name → (MPRIS path or "" if it has none, app name). Probed once per name.
    known: HashMap<String, (String, String)>,
}

impl Bus {
    pub fn connect() -> zbus::Result<Bus> {
        Ok(Bus { conn: Connection::system()?, known: HashMap::new() })
    }

    fn dbus(&self) -> zbus::Result<zbus::blocking::fdo::DBusProxy<'_>> {
        zbus::blocking::fdo::DBusProxy::new(&self.conn)
    }

    /// Every MPRIS player on the bus, with its state in Saran Music's State shape.
    pub fn players(&mut self) -> zbus::Result<Vec<Player>> {
        let names: Vec<String> = self.dbus()?.list_names()?.into_iter().map(|n| n.to_string()).collect();
        let me = self.conn.unique_name().map(|n| n.to_string()).unwrap_or_default();
        self.known.retain(|k, _| names.contains(k));
        let mut out = vec![];
        for name in &names {
            if name == &me || name == "org.freedesktop.DBus" {
                continue;
            }
            // a well-known name other than an MPRIS one (org.bluez, org.bluealsa) is a
            // service, not a player; its unique name is probed like any other and gives nothing
            let well_known = !name.starts_with(':');
            if well_known && !name.starts_with("org.mpris.MediaPlayer2.") {
                continue;
            }
            if !self.known.contains_key(name) {
                let path = PATHS.iter().find(|p| self.get_all(name, p).is_ok()).map(|p| p.to_string()).unwrap_or_default();
                let app = if path.is_empty() { String::new() } else { self.app_name(name) };
                self.known.insert(name.clone(), (path, app));
            }
            let (path, app) = self.known[name].clone();
            if path.is_empty() {
                continue;
            }
            // a player with a well-known name also has a unique one: list it once
            if !well_known && out.iter().any(|p: &Player| p.app == app && !p.key.starts_with(':')) {
                continue;
            }
            match self.get_all(name, &path) {
                Ok(props) => {
                    let state = to_state(&props, &app);
                    let playing = state["playing"].as_bool().unwrap_or(false);
                    out.push(Player { key: name.clone(), app, path, playing, state });
                }
                Err(_) => {
                    self.known.remove(name);
                }
            }
        }
        Ok(out)
    }

    fn get_all(&self, name: &str, path: &str) -> zbus::Result<HashMap<String, OwnedValue>> {
        let reply = self.conn.call_method(Some(name), path, Some("org.freedesktop.DBus.Properties"), "GetAll", &(IFACE,))?;
        Ok(reply.body().deserialize()?)
    }

    /// The app behind a D-Bus name: its pak's name, from the program's path.
    fn app_name(&self, name: &str) -> String {
        let pid = self
            .dbus()
            .ok()
            .and_then(|d| d.get_connection_unix_process_id(zbus::names::BusName::try_from(name).ok()?).ok());
        let exe = pid.and_then(|p| std::fs::read_link(format!("/proc/{p}/exe")).ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(i) = exe.find(".pak/") {
            let dir = &exe[..i];
            return dir.rsplit('/').next().unwrap_or(dir).to_string();
        }
        if let Some(n) = name.strip_prefix("org.mpris.MediaPlayer2.") {
            return n.split('.').next().unwrap_or(n).to_string();
        }
        exe.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("Music").to_string()
    }

    /// Send play/pause/next… to one player.
    pub fn command(&self, name: &str, path: &str, cmd: &str) {
        let method = match cmd {
            "toggle" => "PlayPause",
            "play" => "Play",
            "pause" => "Pause",
            "next" => "Next",
            "prev" => "Previous",
            _ => return,
        };
        if let Err(e) = self.conn.call_method(Some(name), path, Some(IFACE), method, &()) {
            crate::log(&format!("{method} to {name} failed: {e}"));
        }
    }
}

/// A variant's value, with nested variants unwrapped.
fn inner<'a>(v: &'a Zv<'a>) -> &'a Zv<'a> {
    match v {
        Zv::Value(b) => inner(b),
        _ => v,
    }
}

fn as_str(v: &Zv) -> Option<String> {
    match inner(v) {
        Zv::Str(s) => Some(s.to_string()),
        Zv::ObjectPath(p) => Some(p.to_string()),
        Zv::Array(a) => {
            let parts: Vec<String> = a.iter().filter_map(as_str).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        _ => None,
    }
}

fn as_i64(v: &Zv) -> Option<i64> {
    match inner(v) {
        Zv::I64(n) => Some(*n),
        Zv::U64(n) => Some(*n as i64),
        Zv::I32(n) => Some(*n as i64),
        Zv::U32(n) => Some(*n as i64),
        Zv::F64(n) => Some(*n as i64),
        _ => None,
    }
}

/// MPRIS properties → Saran Music's State shape, so every widget can draw it.
fn to_state(props: &HashMap<String, OwnedValue>, app: &str) -> Value {
    let status = props.get("PlaybackStatus").and_then(|v| as_str(v)).unwrap_or_default();
    let mut md: HashMap<String, String> = HashMap::new();
    let mut length = 0i64;
    if let Some(m) = props.get("Metadata") {
        if let Zv::Dict(d) = inner(m) {
            for (k, v) in d.iter() {
                let Some(k) = as_str(k) else { continue };
                if k == "mpris:length" {
                    length = as_i64(v).unwrap_or(0);
                } else if let Some(s) = as_str(v) {
                    md.insert(k, s);
                }
            }
        }
    }
    let position = props.get("Position").and_then(|v| as_i64(v)).unwrap_or(0);
    let get = |k: &str| md.get(k).cloned().unwrap_or_default();
    let title = get("xesam:title");
    let dur = length as f64 / 1e6;
    let song = if title.is_empty() {
        Value::Null
    } else {
        json!({"id": get("mpris:trackid"), "title": title, "artist": get("xesam:artist"), "album": get("xesam:album"),
               "cover": get("mpris:artUrl"), "suffix": "", "duration": dur as u64, "starred": false})
    };
    json!({
        "song": song,
        "playing": status == "Playing",
        "position": position as f64 / 1e6,
        "duration": dur,
        "index": 0, "count": 0, "loaded": 1.0, "buffering": false,
        "art": "", "repeat": 0, "level": 0.0, "serial": 0,
        "source": "mpris", "app": app,
    })
}
