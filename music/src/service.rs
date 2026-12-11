//! The background music service: owns the player and the audio device, and answers
//! the Music app and the theme's widget over a Unix socket (saranpod_ui::ipc).
//! The audio device is closed while paused, so games and other apps can use sound.
use crate::api::Server;
use crate::player::{Cmd, Player, RATE, Sink};
use saranpod_ui::ipc::{SOCK, Song};
use saranpod_ui::log;

/// Paks left running in the background (written by saranpod-paks).
const BG: &str = "/tmp/saranpod-bg";
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

pub fn run(srv: Server) {
    saranpod_ui::init_log("SaranPod-Music-service");
    if saranpod_ui::ipc::running() {
        log("service already running");
        return;
    }
    let _ = std::fs::remove_file(SOCK);
    let listener = match UnixListener::bind(SOCK) {
        Ok(l) => l,
        Err(e) => return log(&format!("bind: {e}")),
    };
    let sdl = sdl2::init().expect("sdl");
    let audio = sdl.audio().expect("audio");
    let player = Player::new(srv.clone());

    let (tx, rx) = channel::<(Value, Sender<Value>)>();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut line = String::new();
                let mut rd = BufReader::new(&conn);
                if rd.read_line(&mut line).is_err() {
                    return;
                }
                let Ok(req) = serde_json::from_str::<Value>(&line) else { return };
                let (rtx, rrx) = channel();
                if tx.send((req, rtx)).is_err() {
                    return;
                }
                if let Ok(resp) = rrx.recv_timeout(Duration::from_secs(2)) {
                    let mut w = &conn;
                    let _ = w.write_all(format!("{resp}\n").as_bytes());
                }
            });
        }
    });

    let mut dev: Option<sdl2::audio::AudioDevice<Sink>> = None;
    let art = std::sync::Arc::new(std::sync::Mutex::new(String::new())); // path of the current cover in /tmp
    let mut art_cover = String::new();
    let mut idle_since = Instant::now();
    log("service ready");
    loop {
        let mut quit = false;
        if let Ok((req, rtx)) = rx.recv_timeout(Duration::from_millis(100)) {
            let cmd = req["cmd"].as_str().unwrap_or("");
            match cmd {
                "play" => {
                    let songs: Vec<Song> = req["songs"].as_array().map(|a| a.iter().map(Song::from_json).collect()).unwrap_or_default();
                    let i = req["index"].as_u64().unwrap_or(0) as usize;
                    if !songs.is_empty() {
                        player.send(Cmd::Play(songs, i.min(usize::MAX)));
                    }
                }
                "toggle" => player.toggle(),
                "pause" => player.sh.paused.store(true, Relaxed),
                "resume" => player.sh.paused.store(false, Relaxed),
                "next" => player.send(Cmd::Next),
                "prev" => player.send(Cmd::Prev),
                "seek" => player.send(Cmd::Seek(req["t"].as_f64().unwrap_or(0.0) as f32)),
                "seek_by" => player.send(Cmd::Seek(player.position() + req["d"].as_f64().unwrap_or(0.0) as f32)),
                "shuffle_rest" => {
                    let mut st = player.sh.status.lock().unwrap();
                    let i = st.index + 1;
                    if i < st.queue.len() {
                        saranpod_ui::shuffle(&mut st.queue[i..]);
                    }
                }
                "star" => {
                    let mut st = player.sh.status.lock().unwrap();
                    let i = st.index;
                    if let Some(s) = st.queue.get_mut(i) {
                        s.starred = !s.starred;
                        let (srv, id, on) = (srv.clone(), s.id.clone(), s.starred);
                        std::thread::spawn(move || srv.star(&id, on));
                    }
                }
                "repeat" => {
                    let r = (player.sh.repeat.load(Relaxed) + 1) % 3;
                    player.sh.repeat.store(r, Relaxed);
                }
                "jump" => {
                    let i = req["index"].as_u64().unwrap_or(0) as usize;
                    let q = player.sh.status.lock().unwrap().queue.clone();
                    if i < q.len() {
                        player.send(Cmd::Play(q, i));
                    }
                }
                "lyrics" => {
                    // answered from a thread: the server can be slow
                    let id = req["id"].as_str().unwrap_or("").to_string();
                    let (artist, title) = (req["artist"].as_str().unwrap_or("").to_string(), req["title"].as_str().unwrap_or("").to_string());
                    let srv = srv.clone();
                    std::thread::spawn(move || {
                        let _ = rtx.send(srv.lyrics(&id, &artist, &title));
                    });
                    continue;
                }
                "queue" => {
                    let st = player.sh.status.lock().unwrap();
                    let _ = rtx.send(json!({"index": st.index, "songs": st.queue.iter().map(|s| s.to_json()).collect::<Vec<_>>()}));
                    continue;
                }
                "quit" => quit = true,
                _ => {}
            }
            let mut v = status(&player);
            v["art"] = json!(art.lock().unwrap().clone());
            let _ = rtx.send(v);
        }
        // current cover → /tmp (RAM) for the theme's music widget
        let cover = player.current().map(|s| s.cover).unwrap_or_default();
        if cover != art_cover {
            art_cover = cover.clone();
            let (srv, art) = (srv.clone(), art.clone());
            std::thread::spawn(move || {
                let path = format!("/tmp/saranpod-art-{}.jpg", cover.replace(['/', ' '], "_"));
                if !cover.is_empty() && !std::path::Path::new(&path).exists() {
                    if let Some(b) = srv.cover_bytes(&cover, 600) {
                        let _ = std::fs::write(&path, b);
                    }
                }
                let mut a = art.lock().unwrap();
                if *a != path && a.starts_with("/tmp/saranpod-art-") {
                    let _ = std::fs::remove_file(&*a);
                }
                *a = if std::path::Path::new(&path).exists() { path } else { String::new() };
            });
        }
        // audio device follows play/pause
        let playing = player.playing();
        if playing {
            idle_since = Instant::now();
            if dev.is_none() {
                // like iPhone: starting Music stops a pak still playing in the background (UIPod, …)
                if std::fs::read_dir(BG).map(|mut d| d.next().is_some()).unwrap_or(false) {
                    let _ = std::process::Command::new("/usr/saranpod/bin/saranpod-paks").arg("stop-background").status();
                }
                match audio.open_playback(None, &sdl2::audio::AudioSpecDesired { freq: Some(RATE as i32), channels: Some(2), samples: Some(2048) }, |_| Sink(player.sh.clone())) {
                    Ok(d) => {
                        // NextUI latches the speaker's hard mute at volume 0
                        let _ = std::fs::write("/sys/class/speaker/mute", "0");
                        d.resume();
                        dev = Some(d);
                        log("audio open");
                    }
                    Err(e) => log(&format!("audio open failed: {e}")),
                }
            }
        } else if dev.is_some() {
            dev = None;
            log("audio closed (paused)");
        }
        // paused for 30 minutes: free the memory
        if quit || (!playing && idle_since.elapsed() > Duration::from_secs(1800)) {
            break;
        }
    }
    drop(dev);
    let _ = std::fs::remove_file(SOCK);
    log("service stopped");
}

fn status(p: &Player) -> Value {
    let st = p.sh.status.lock().unwrap();
    let song = st.queue.get(st.index).map(|s| s.to_json());
    let next = st.queue.get(st.index + 1).map(|s| s.to_json());
    json!({
        "song": song, "next": next, "index": st.index, "count": st.queue.len(),
        "playing": !p.sh.paused.load(Relaxed) && !st.queue.is_empty(),
        "position": p.sh.played.load(Relaxed) as f64 / RATE as f64,
        "duration": st.duration, "loaded": st.loaded, "buffering": st.buffering,
        "error": st.error, "serial": st.track_serial,
        "level": p.sh.vu.load(Relaxed) as f64 / 32768.0,
        "repeat": p.sh.repeat.load(Relaxed),
    })
}

/// Start the service in the background if it isn't running (used by the app and the theme).
pub fn ensure_running() {
    if saranpod_ui::ipc::running() {
        return;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| "saranpod-music".into());
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new(exe);
    // own session: keeps playing after the app (or the theme) exits
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let _ = cmd
        .arg("--service")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    for _ in 0..40 {
        if saranpod_ui::ipc::running() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
