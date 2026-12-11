//! saranpod-media: Saran's media service.
//!
//! One "now playing" for the whole system. It merges Saran Music (its own socket) with
//! every MPRIS player on the system bus (Boombrick, SideB, …), and keeps one sound at a
//! time: when a second player starts, the one that was playing is paused.
//!
//! Clients talk to /tmp/saranpod-media.sock, one JSON line each way, like Saran Music:
//!   {"cmd":"status"}                → the active player's state, in Saran Music's State
//!                                     shape, plus "source", "app" and "players"
//!   {"cmd":"toggle"|"play"|"pause"|"next"|"prev"} → sent to the active player
mod art;
mod mpris;

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SOCK: &str = "/tmp/saranpod-media.sock";
const MUSIC_SOCK: &str = "/tmp/saranpod-music.sock";
const SARAN: &str = "saran";

/// One player as the service sees it.
#[derive(Clone, Debug)]
pub struct Player {
    pub key: String,    // "saran", or the D-Bus name it answers on
    pub app: String,    // "Saran Music", "Boombrick"
    pub path: String,   // its MPRIS object path ("" for Saran Music)
    pub playing: bool,
    pub state: Value,   // Saran Music's State shape
}

/// An MPRIS player's position, counted on between its reports.
struct Clock {
    track: String,
    raw: f64,      // the position it last reported
    pos: f64,      // the position at `at`
    at: Instant,
    playing: bool, // whether it was playing at `at`
}

#[derive(Default)]
struct Shared {
    players: Vec<Player>,
    active: Option<String>, // key of the player shown and controlled
}

fn log(msg: &str) {
    eprintln!("saranpod-media: {msg}");
}

/// Ask Saran Music something; None if it isn't running.
fn music_request(req: &Value) -> Option<Value> {
    let mut s = UnixStream::connect(MUSIC_SOCK).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(600))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(600))).ok()?;
    let mut line = req.to_string();
    line.push('\n');
    s.write_all(line.as_bytes()).ok()?;
    let mut out = String::new();
    BufReader::new(s).read_line(&mut out).ok()?;
    serde_json::from_str(&out).ok()
}

fn saran_player() -> Option<Player> {
    let mut v = music_request(&json!({"cmd": "status"}))?;
    if !v["song"].is_object() {
        return None; // running, with nothing loaded
    }
    v["source"] = json!(SARAN);
    v["app"] = json!("Saran Music");
    Some(Player { key: SARAN.into(), app: "Saran Music".into(), path: String::new(), playing: v["playing"].as_bool().unwrap_or(false), state: v })
}

/// Send a command to one player.
fn command(bus: Option<&mpris::Bus>, p: &Player, cmd: &str) {
    if p.key == SARAN {
        music_request(&json!({"cmd": cmd}));
    } else if let Some(b) = bus {
        b.command(&p.key, &p.path, cmd);
    }
}

/// `saranpod-media status|toggle|next|…`: ask the running service and print the answer.
fn client(cmd: &str) {
    let ask = || -> Option<String> {
        let mut s = UnixStream::connect(SOCK).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        s.write_all(format!("{}\n", json!({"cmd": cmd})).as_bytes()).ok()?;
        let mut out = String::new();
        BufReader::new(s).read_line(&mut out).ok()?;
        Some(out)
    };
    match ask() {
        Some(out) => print!("{out}"),
        None => {
            eprintln!("saranpod-media is not running");
            std::process::exit(1);
        }
    }
}

fn main() {
    if let Some(cmd) = std::env::args().nth(1) {
        return client(&cmd);
    }
    let shared = Arc::new(Mutex::new(Shared::default()));
    let bus = Arc::new(Mutex::new(None::<mpris::Bus>));

    // requests from Saran's screens
    let _ = std::fs::remove_file(SOCK);
    let listener = match UnixListener::bind(SOCK) {
        Ok(l) => l,
        Err(e) => {
            log(&format!("cannot listen on {SOCK}: {e}"));
            std::process::exit(1);
        }
    };
    {
        let (shared, bus) = (shared.clone(), bus.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (shared, bus) = (shared.clone(), bus.clone());
                std::thread::spawn(move || serve(stream, &shared, &bus));
            }
        });
    }

    // watch the players
    let mut since: Vec<(String, Instant)> = vec![];
    let mut clocks: std::collections::HashMap<String, Clock> = Default::default(); // when each playing player started playing
    let mut last_bus_try = Instant::now() - Duration::from_secs(60);
    loop {
        if bus.lock().unwrap().is_none() && last_bus_try.elapsed() > Duration::from_secs(10) {
            last_bus_try = Instant::now();
            match mpris::Bus::connect() {
                Ok(b) => *bus.lock().unwrap() = Some(b),
                Err(e) => log(&format!("no system bus yet: {e}")),
            }
        }
        let mut players: Vec<Player> = saran_player().into_iter().collect();
        {
            let mut g = bus.lock().unwrap();
            if let Some(b) = g.as_mut() {
                match b.players() {
                    Ok(ps) => players.extend(ps),
                    Err(e) => {
                        log(&format!("bus lost: {e}"));
                        *g = None;
                    }
                }
            }
        }
        for p in players.iter_mut().filter(|p| p.key != SARAN) {
            art::fill(&mut p.state);
            // MPRIS players report their position now and then (Boombrick: on a seek or a
            // new song); between reports, count on from the last one while playing
            let reported = p.state["position"].as_f64().unwrap_or(0.0);
            let track = p.state["song"]["id"].as_str().unwrap_or_default().to_string();
            let c = clocks.entry(p.key.clone()).or_insert(Clock { track: track.clone(), raw: reported, pos: reported, at: Instant::now(), playing: p.playing });
            if c.track != track || (c.raw - reported).abs() > 0.01 {
                // a new report (new song, seek): start from it
                *c = Clock { track, raw: reported, pos: reported, at: Instant::now(), playing: p.playing };
            } else {
                // add the time since the last look, if it was playing then
                if c.playing {
                    c.pos += c.at.elapsed().as_secs_f64();
                }
                c.at = Instant::now();
                c.playing = p.playing;
            }
            let now = c.pos;
            let dur = p.state["duration"].as_f64().unwrap_or(0.0);
            p.state["position"] = json!(if dur > 0.0 { now.min(dur) } else { now });
        }
        clocks.retain(|k, _| players.iter().any(|p| &p.key == k));

        // who started playing when; the newest one wins
        since.retain(|(k, _)| players.iter().any(|p| &p.key == k && p.playing));
        for p in players.iter().filter(|p| p.playing) {
            if !since.iter().any(|(k, _)| k == &p.key) {
                since.push((p.key.clone(), Instant::now()));
            }
        }
        let newest = since.iter().max_by_key(|(_, t)| *t).map(|(k, _)| k.clone());

        // one sound at a time: pause everyone else who is playing
        if let Some(n) = &newest {
            let g = bus.lock().unwrap();
            for p in players.iter().filter(|p| p.playing && &p.key != n) {
                log(&format!("{} started, pausing {}", players.iter().find(|q| &q.key == n).map(|q| q.app.as_str()).unwrap_or("?"), p.app));
                command(g.as_ref(), p, "pause");
            }
        }

        let mut s = shared.lock().unwrap();
        // the active player: the newest playing one, else the last active one if it is still there
        s.active = newest.or_else(|| s.active.clone().filter(|a| players.iter().any(|p| &p.key == a)));
        if s.active.is_none() {
            s.active = players.first().map(|p| p.key.clone());
        }
        s.players = players;
        drop(s);
        std::thread::sleep(Duration::from_millis(400));
    }
}

fn status(s: &Shared) -> Value {
    let list: Vec<Value> = s.players.iter().map(|p| json!({"app": p.app, "playing": p.playing, "source": if p.key == SARAN { SARAN } else { "mpris" }})).collect();
    let mut v = match s.active.as_ref().and_then(|a| s.players.iter().find(|p| &p.key == a)) {
        Some(p) => p.state.clone(),
        None => json!({"playing": false}),
    };
    v["players"] = json!(list);
    v
}

fn serve(stream: UnixStream, shared: &Mutex<Shared>, bus: &Mutex<Option<mpris::Bus>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let req: Value = serde_json::from_str(&line).unwrap_or_default();
    let cmd = req["cmd"].as_str().unwrap_or("status");
    let reply = match cmd {
        "status" => status(&shared.lock().unwrap()),
        "toggle" | "play" | "pause" | "next" | "prev" => {
            let target = {
                let s = shared.lock().unwrap();
                s.active.as_ref().and_then(|a| s.players.iter().find(|p| &p.key == a)).cloned()
            };
            match target {
                Some(p) => {
                    command(bus.lock().unwrap().as_ref(), &p, cmd);
                    json!({"ok": true, "app": p.app})
                }
                None => json!({"ok": false, "error": "nothing is playing"}),
            }
        }
        _ => json!({"ok": false, "error": "unknown command"}),
    };
    let mut out = reply.to_string();
    out.push('\n');
    let mut w = stream;
    let _ = w.write_all(out.as_bytes());
}
