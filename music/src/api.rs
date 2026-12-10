//! Minimal Navidrome / Subsonic client (JSON API, token auth).
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

pub use saranpod_ui::ipc::Song;

#[derive(Clone, Debug)]
pub enum Kind {
    Playlist,
    Artist,
    Album,
    Song(Song),
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub cover: String,
    pub kind: Kind,
}

#[derive(Clone)]
pub struct Server {
    pub url: String,
    user: String,
    pass: String,
    pub quality: String,
    agent: ureq::Agent,
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char)
        } else {
            o.push_str(&format!("%{b:02X}"))
        }
    }
    o
}

fn s(v: &Value, k: &str) -> String {
    match &v[k] {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Song from a Subsonic "child" object.
pub fn song(v: &Value) -> Song {
    Song {
        id: s(v, "id"),
        title: s(v, "title"),
        artist: s(v, "artist"),
        album: s(v, "album"),
        cover: s(v, "coverArt"),
        suffix: s(v, "suffix").to_lowercase(),
        duration: v["duration"].as_u64().unwrap_or(0) as u32,
        starred: !v["starred"].is_null(),
    }
}

fn arr(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Object(_) => vec![v.clone()],
        _ => vec![],
    }
}

impl Server {
    /// Reads SaranPod's own config, else the one UIPod uses (same INI keys).
    pub fn load() -> Option<Server> {
        let paths = [
            std::env::var("SARANPOD_CFG").unwrap_or_default(),
            "/mnt/SDCARD/.userdata/tg5040/SaranPod/navidrome.cfg".into(),
            "/mnt/SDCARD/Tools/tg5040/UIPod.pak/uipod/navidrome.cfg".into(),
        ];
        let txt = paths.iter().filter(|p| !p.is_empty()).find_map(|p| std::fs::read_to_string(p).ok())?;
        let (mut url, mut user, mut pass, mut quality) = (String::new(), String::new(), String::new(), String::from("original"));
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().to_string();
            match k.trim() {
                "url" => url = v.trim_end_matches('/').to_string(),
                "username" => user = v,
                "password" => pass = v,
                "quality" => quality = v,
                _ => {}
            }
        }
        if url.is_empty() {
            return None;
        }
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout_read(Duration::from_secs(30)).build();
        Some(Server { url, user, pass, quality, agent })
    }

    /// Signed request URL (salted md5 token, the password itself is never sent).
    pub fn url(&self, method: &str, q: &str) -> String {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let salt = format!("{:x}", n ^ (std::process::id() as u128) << 40);
        let token = format!("{:x}", md5::compute(format!("{}{}", self.pass, salt)));
        format!("{}/rest/{}?u={}&t={}&s={}&v=1.16.1&c=SaranPod&f=json{}", self.url, method, enc(&self.user), token, salt, q)
    }

    pub fn call(&self, method: &str, q: &str) -> Result<Value, String> {
        let r = self.agent.get(&self.url(method, q)).timeout(Duration::from_secs(20)).call().map_err(|e| short_err(&e.to_string()))?;
        let v: Value = serde_json::from_reader(r.into_reader()).map_err(|e| e.to_string())?;
        let root = &v["subsonic-response"];
        if root["status"] != "ok" {
            return Err(root["error"]["message"].as_str().unwrap_or("server error").to_string());
        }
        Ok(root.clone())
    }

    pub fn playlists(&self) -> Result<Vec<Entry>, String> {
        let v = self.call("getPlaylists", "")?;
        Ok(arr(&v["playlists"]["playlist"])
            .iter()
            .map(|p| Entry {
                id: s(p, "id"),
                title: s(p, "name"),
                sub: format!("{} songs", p["songCount"].as_u64().unwrap_or(0)),
                cover: s(p, "coverArt"),
                kind: Kind::Playlist,
            })
            .collect())
    }

    pub fn artists(&self) -> Result<Vec<Entry>, String> {
        let v = self.call("getArtists", "")?;
        let mut out = vec![];
        for idx in arr(&v["artists"]["index"]) {
            for a in arr(&idx["artist"]) {
                let n = a["albumCount"].as_u64().unwrap_or(0);
                out.push(Entry {
                    id: s(&a, "id"),
                    title: s(&a, "name"),
                    sub: format!("{n} album{}", if n == 1 { "" } else { "s" }),
                    cover: s(&a, "coverArt"),
                    kind: Kind::Artist,
                });
            }
        }
        Ok(out)
    }

    fn album_entry(a: &Value) -> Entry {
        let yr = a["year"].as_u64().map(|y| format!(" · {y}")).unwrap_or_default();
        Entry { id: s(a, "id"), title: s(a, "name"), sub: format!("{}{}", s(a, "artist"), yr), cover: s(a, "coverArt"), kind: Kind::Album }
    }

    pub fn artist_albums(&self, id: &str) -> Result<Vec<Entry>, String> {
        let v = self.call("getArtist", &format!("&id={}", enc(id)))?;
        Ok(arr(&v["artist"]["album"]).iter().map(Self::album_entry).collect())
    }

    /// type: newest, recent, frequent, alphabeticalByName, random, starred …
    pub fn album_list(&self, kind: &str, size: u32) -> Result<Vec<Entry>, String> {
        let v = self.call("getAlbumList2", &format!("&type={kind}&size={size}"))?;
        Ok(arr(&v["albumList2"]["album"]).iter().map(Self::album_entry).collect())
    }

    fn songs(list: &Value) -> Vec<Entry> {
        arr(list)
            .iter()
            .map(|x| {
                let sg = song(x);
                Entry { id: sg.id.clone(), title: sg.title.clone(), sub: sg.artist.clone(), cover: sg.cover.clone(), kind: Kind::Song(sg) }
            })
            .collect()
    }

    pub fn album(&self, id: &str) -> Result<Vec<Entry>, String> {
        let v = self.call("getAlbum", &format!("&id={}", enc(id)))?;
        Ok(Self::songs(&v["album"]["song"]))
    }

    pub fn playlist(&self, id: &str) -> Result<Vec<Entry>, String> {
        let v = self.call("getPlaylist", &format!("&id={}", enc(id)))?;
        Ok(Self::songs(&v["playlist"]["entry"]))
    }

    /// Every song, A–Z by title (search3 with an empty query pages through the library).
    pub fn all_songs(&self) -> Result<Vec<Entry>, String> {
        let mut out = vec![];
        let page = 500;
        for k in 0..40 {
            let v = self.call("search3", &format!("&query=&artistCount=0&albumCount=0&songCount={page}&songOffset={}", k * page))?;
            let got = Self::songs(&v["searchResult3"]["song"]);
            let n = got.len();
            out.extend(got);
            if n < page {
                break;
            }
        }
        out.sort_by_cached_key(|e| e.title.to_lowercase());
        for e in out.iter_mut() {
            if let Kind::Song(s) = &e.kind {
                e.sub = if s.album.is_empty() { s.artist.clone() } else { format!("{} · {}", s.artist, s.album) };
            }
        }
        Ok(out)
    }

    pub fn starred(&self) -> Result<Vec<Entry>, String> {
        let v = self.call("getStarred2", "")?;
        Ok(Self::songs(&v["starred2"]["song"]))
    }

    pub fn random(&self, n: u32) -> Result<Vec<Entry>, String> {
        let v = self.call("getRandomSongs", &format!("&size={n}"))?;
        Ok(Self::songs(&v["randomSongs"]["song"]))
    }

    /// Lyrics: {"synced": bool, "lines": [[ms, "text"], ...]}. OpenSubsonic first, then classic getLyrics.
    pub fn lyrics(&self, id: &str, artist: &str, title: &str) -> Value {
        if let Ok(v) = self.call("getLyricsBySongId", &format!("&id={}", enc(id))) {
            let list = v["lyricsList"]["structuredLyrics"].as_array().cloned().unwrap_or_default();
            let best = list.iter().find(|l| l["synced"].as_bool() == Some(true)).or(list.first());
            if let Some(l) = best {
                let lines: Vec<Value> = l["line"].as_array().map(|a| a.iter().map(|x| serde_json::json!([x["start"].as_i64().unwrap_or(-1), x["value"].as_str().unwrap_or("")])).collect()).unwrap_or_default();
                if !lines.is_empty() {
                    return serde_json::json!({"synced": l["synced"].as_bool().unwrap_or(false), "lines": lines});
                }
            }
        }
        if let Ok(v) = self.call("getLyrics", &format!("&artist={}&title={}", enc(artist), enc(title))) {
            if let Some(t) = v["lyrics"]["value"].as_str().filter(|t| !t.trim().is_empty()) {
                let lines: Vec<Value> = t.lines().map(|l| serde_json::json!([-1, l.trim()])).collect();
                return serde_json::json!({"synced": false, "lines": lines});
            }
        }
        serde_json::json!({"synced": false, "lines": []})
    }

    pub fn star(&self, id: &str, on: bool) {
        let _ = self.call(if on { "star" } else { "unstar" }, &format!("&id={}", enc(id)));
    }

    /// submission=false is "now playing", true counts a play.
    pub fn scrobble(&self, id: &str, submission: bool) {
        let _ = self.call("scrobble", &format!("&id={}&submission={submission}", enc(id)));
    }

    /// Stream URL. `format=raw` stops server-side per-player transcoding;
    /// formats we can't decode (opus, wma, ape …) are sent as MP3.
    pub fn stream_url(&self, sg: &Song) -> String {
        let native = matches!(sg.suffix.as_str(), "mp3" | "flac" | "m4a" | "aac" | "alac" | "ogg" | "oga" | "wav" | "mp4");
        let q = match (self.quality.as_str(), native) {
            ("mp3_320", _) | (_, false) => "&format=mp3&maxBitRate=320".to_string(),
            ("mp3_192", _) => "&format=mp3&maxBitRate=192".to_string(),
            _ => "&format=raw".to_string(),
        };
        self.url("stream", &format!("&id={}{q}", enc(&sg.id)))
    }

    pub fn open(&self, url: &str) -> Result<(Box<dyn Read + Send>, Option<u64>, String), String> {
        let r = self.agent.get(url).call().map_err(|e| short_err(&e.to_string()))?;
        let len = r.header("Content-Length").and_then(|l| l.parse().ok());
        let ct = r.content_type().to_string();
        Ok((Box::new(r.into_reader()), len, ct))
    }

    pub fn cover_bytes(&self, id: &str, size: u32) -> Option<Vec<u8>> {
        let r = self.agent.get(&self.url("getCoverArt", &format!("&id={}&size={size}", enc(id)))).timeout(Duration::from_secs(15)).call().ok()?;
        let mut b = Vec::new();
        r.into_reader().take(4 << 20).read_to_end(&mut b).ok()?;
        Some(b)
    }
}

/// Error text without the signed URL (which carries the auth token).
fn short_err(e: &str) -> String {
    let e = match e.find("/rest/") {
        Some(i) => match e[i..].find(':') {
            Some(j) => format!("{}{}", &e[..i], &e[i + j..]),
            None => e[..i].to_string(),
        },
        None => e.to_string(),
    };
    e.chars().take(120).collect()
}
