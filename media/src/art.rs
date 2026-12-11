//! Cover art for players that don't send any: find the song's file in the Music folder
//! and take the picture embedded in it (FLAC PICTURE block, MP3 ID3 APIC frame).
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MUSIC: &str = "/mnt/SDCARD/Music";
const EXTS: [&str; 6] = ["flac", "mp3", "m4a", "ogg", "opus", "wav"];

struct Cache {
    files: Vec<(String, PathBuf)>, // (normalised file stem, file)
    scanned: Option<Instant>,
    art: HashMap<String, String>, // "title|artist" → picture file ("" = none)
}

static CACHE: std::sync::LazyLock<Mutex<Cache>> = std::sync::LazyLock::new(|| Mutex::new(Cache { files: vec![], scanned: None, art: HashMap::new() }));

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

fn walk(dir: &Path, out: &mut Vec<(String, PathBuf)>, depth: u32) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 6 {
                walk(&p, out, depth + 1);
            }
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| EXTS.contains(&x.to_lowercase().as_str())) {
            let stem = p.file_stem().map(|s| norm(&s.to_string_lossy())).unwrap_or_default();
            out.push((stem, p));
        }
    }
}

/// Set state["art"] (and the song's suffix) for an MPRIS player's song.
pub fn fill(state: &mut Value) {
    let Some(song) = state["song"].as_object() else { return };
    let title = song.get("title").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let artist = song.get("artist").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let cover = song.get("cover").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    // an artUrl pointing at a file wins
    if let Some(p) = cover.strip_prefix("file://") {
        if Path::new(p).exists() {
            state["art"] = json!(p);
            return;
        }
    }
    let key = format!("{title}|{artist}");
    let mut c = CACHE.lock().unwrap();
    if let Some(a) = c.art.get(&key) {
        state["art"] = json!(a);
        return;
    }
    if c.scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(120)) {
        let mut files = vec![];
        walk(Path::new(MUSIC), &mut files, 0);
        c.files = files;
        c.scanned = Some(Instant::now());
    }
    let (t, a) = (norm(&title), norm(&artist));
    // the file whose name has the title (and the artist, if any file has both)
    let file = c
        .files
        .iter()
        .filter(|(s, _)| !t.is_empty() && s.contains(&t))
        .max_by_key(|(s, _)| (!a.is_empty() && s.contains(&a), usize::MAX - s.len()))
        .map(|(_, p)| p.clone());
    let pic = file.as_deref().and_then(|f| {
        let ext = f.extension().and_then(|x| x.to_str()).unwrap_or_default().to_lowercase();
        state["song"]["suffix"] = json!(ext);
        embedded(f).map(|data| {
            let n = c.art.len();
            let out = format!("/tmp/saranpod-media-art-{n}.img");
            let _ = std::fs::write(&out, data);
            out
        })
    });
    let pic = pic.unwrap_or_default();
    c.art.insert(key, pic.clone());
    state["art"] = json!(pic);
}

/// The picture embedded in a FLAC or MP3 file.
fn embedded(f: &Path) -> Option<Vec<u8>> {
    let mut head = vec![0u8; 0];
    {
        use std::io::Read;
        let mut fh = std::fs::File::open(f).ok()?;
        // tags sit at the front; 4 MB is plenty for one cover
        fh.by_ref().take(4 << 20).read_to_end(&mut head).ok()?;
    }
    if head.starts_with(b"fLaC") {
        flac_picture(&head)
    } else if head.starts_with(b"ID3") {
        id3_picture(&head)
    } else {
        None
    }
}

fn be32(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

fn flac_picture(b: &[u8]) -> Option<Vec<u8>> {
    let mut i = 4;
    loop {
        let hdr = *b.get(i)?;
        let len = (*b.get(i + 1)? as usize) << 16 | (*b.get(i + 2)? as usize) << 8 | *b.get(i + 3)? as usize;
        let body = i + 4;
        if hdr & 0x7f == 6 {
            // PICTURE: type, mime, description, width, height, depth, colours, data
            let mut j = body + 4;
            let ml = be32(b, j)?;
            j += 4 + ml;
            let dl = be32(b, j)?;
            j += 4 + dl + 16;
            let n = be32(b, j)?;
            return b.get(j + 4..j + 4 + n).map(|d| d.to_vec());
        }
        if hdr & 0x80 != 0 {
            return None; // last block, no picture
        }
        i = body + len;
    }
}

fn syncsafe(b: &[u8], i: usize) -> Option<usize> {
    let s = b.get(i..i + 4)?;
    Some((s[0] as usize) << 21 | (s[1] as usize) << 14 | (s[2] as usize) << 7 | s[3] as usize)
}

fn id3_picture(b: &[u8]) -> Option<Vec<u8>> {
    let ver = *b.get(3)?;
    let end = (10 + syncsafe(b, 6)?).min(b.len());
    let mut i = 10;
    while i + 10 <= end {
        let id = &b[i..i + 4];
        if id[0] == 0 {
            break;
        }
        let size = if ver >= 4 { syncsafe(b, i + 4)? } else { be32(b, i + 4)? };
        let body = i + 10;
        if id == b"APIC" {
            let f = b.get(body..body + size)?;
            let enc = f[0];
            let mime_end = 1 + f[1..].iter().position(|&c| c == 0)?;
            let mut j = mime_end + 2; // past the NUL and the picture type
            // the description ends with one NUL, or two for UTF-16
            if enc == 1 || enc == 2 {
                while j + 1 < f.len() && !(f[j] == 0 && f[j + 1] == 0) {
                    j += 2;
                }
                j += 2;
            } else {
                while j < f.len() && f[j] != 0 {
                    j += 1;
                }
                j += 1;
            }
            return f.get(j..).map(|d| d.to_vec());
        }
        i = body + size;
    }
    None
}
