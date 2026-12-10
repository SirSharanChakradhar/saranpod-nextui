//! Just enough of the ADB wire protocol (over TCP) to drive an Android TV: connect,
//! authenticate with our own RSA key, open one shell and send key events into it.
//! The first time, the TV asks "Allow USB debugging?" for this key; tick "Always allow".
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;
use rsa::{BigUint, Pkcs1v15Sign, RsaPrivateKey};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

const CNXN: u32 = 0x4e58_4e43;
const AUTH: u32 = 0x4854_5541;
const OPEN: u32 = 0x4e45_504f;
const OKAY: u32 = 0x5941_4b4f;
const WRTE: u32 = 0x4554_5257;
const CLSE: u32 = 0x4553_4c43;

const KEY_FILE: &str = "/mnt/SDCARD/.userdata/tg5040/SaranPod/adbkey";

struct Packet {
    cmd: u32,
    arg0: u32,
    arg1: u32,
    data: Vec<u8>,
}

fn send(s: &mut TcpStream, cmd: u32, arg0: u32, arg1: u32, data: &[u8]) -> std::io::Result<()> {
    let sum: u32 = data.iter().map(|b| *b as u32).fold(0u32, |a, b| a.wrapping_add(b));
    let mut h = Vec::with_capacity(24 + data.len());
    for v in [cmd, arg0, arg1, data.len() as u32, sum, cmd ^ 0xffff_ffff] {
        h.extend_from_slice(&v.to_le_bytes());
    }
    h.extend_from_slice(data);
    s.write_all(&h)
}

fn recv(s: &mut TcpStream) -> std::io::Result<Packet> {
    let mut h = [0u8; 24];
    s.read_exact(&mut h)?;
    let w = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    let mut data = vec![0u8; w(12) as usize];
    s.read_exact(&mut data)?;
    Ok(Packet { cmd: w(0), arg0: w(4), arg1: w(8), data })
}

/// Our ADB key, made once and kept on the SD card.
pub fn load_or_make_key() -> Result<RsaPrivateKey, String> {
    if let Ok(pem) = std::fs::read_to_string(KEY_FILE) {
        if let Ok(k) = RsaPrivateKey::from_pkcs8_pem(&pem) {
            return Ok(k);
        }
    }
    let k = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).map_err(|e| e.to_string())?;
    let pem = k.to_pkcs8_pem(LineEnding::LF).map_err(|e| e.to_string())?;
    std::fs::write(KEY_FILE, pem.as_bytes()).map_err(|e| e.to_string())?;
    Ok(k)
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The public key in Android's own format (what `adb` writes to adbkey.pub).
fn android_pubkey(k: &RsaPrivateKey) -> Vec<u8> {
    let n = k.n();
    let pad = |b: Vec<u8>| {
        let mut b = b;
        b.resize(256, 0);
        b
    };
    let n_le = pad(n.to_bytes_le());
    let n0 = u32::from_le_bytes([n_le[0], n_le[1], n_le[2], n_le[3]]);
    // -1/n0 mod 2^32 (Newton's method)
    let mut inv: u32 = 1;
    for _ in 0..5 {
        inv = inv.wrapping_mul(2u32.wrapping_sub(n0.wrapping_mul(inv)));
    }
    let rr = (BigUint::from(1u32) << 4096usize) % n;
    let mut out = Vec::new();
    out.extend_from_slice(&64u32.to_le_bytes());
    out.extend_from_slice(&inv.wrapping_neg().to_le_bytes());
    out.extend_from_slice(&n_le);
    out.extend_from_slice(&pad(rr.to_bytes_le()));
    let e: u32 = k.e().to_bytes_le().iter().rev().fold(0u32, |a, b| a << 8 | *b as u32);
    out.extend_from_slice(&e.to_le_bytes());
    let mut s = b64(&out).into_bytes();
    s.extend_from_slice(b" saranpod@brick\0");
    s
}

pub struct Shell {
    s: TcpStream,
    remote: u32,
}

impl Shell {
    /// Connect and open a shell. `asking` is called when the TV shows its "Allow?" prompt.
    pub fn connect(addr: &str, key: &RsaPrivateKey, asking: impl Fn()) -> Result<Shell, String> {
        let sa = addr.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("bad address")?;
        let mut s = TcpStream::connect_timeout(&sa, Duration::from_secs(3)).map_err(|e| format!("can't reach the TV ({e})"))?;
        s.set_nodelay(true).ok();
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let io = |e: std::io::Error| e.to_string();
        send(&mut s, CNXN, 0x0100_0001, 256 * 1024, b"host::saranpod\0").map_err(io)?;
        let mut signed = false;
        loop {
            let p = recv(&mut s).map_err(|e| if e.kind() == std::io::ErrorKind::WouldBlock { "the TV didn't answer".into() } else { e.to_string() })?;
            match p.cmd {
                CNXN => break,
                AUTH if p.arg0 == 1 && !signed => {
                    let sig = key.sign(Pkcs1v15Sign::new::<sha1::Sha1>(), &p.data).map_err(|e| e.to_string())?;
                    send(&mut s, AUTH, 2, 0, &sig).map_err(io)?;
                    signed = true;
                }
                AUTH if p.arg0 == 1 => {
                    // key not known yet: offer it, the TV asks the user
                    send(&mut s, AUTH, 3, 0, &android_pubkey(key)).map_err(io)?;
                    asking();
                    s.set_read_timeout(Some(Duration::from_secs(60))).ok();
                }
                _ => {}
            }
        }
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        send(&mut s, OPEN, 1, 0, b"shell:\0").map_err(io)?;
        loop {
            let p = recv(&mut s).map_err(io)?;
            match p.cmd {
                OKAY => return Ok(Shell { s, remote: p.arg0 }),
                CLSE => return Err("the TV refused the shell".into()),
                _ => {}
            }
        }
    }

    /// Run one command line in the shell and wait until the TV has taken it.
    pub fn run(&mut self, line: &str) -> Result<(), String> {
        let io = |e: std::io::Error| e.to_string();
        send(&mut self.s, WRTE, 1, self.remote, line.as_bytes()).map_err(io)?;
        // wait for our OKAY; acknowledge whatever the shell prints meanwhile
        loop {
            let p = recv(&mut self.s).map_err(io)?;
            match p.cmd {
                OKAY => return Ok(()),
                WRTE => send(&mut self.s, OKAY, 1, self.remote, &[]).map_err(io)?,
                CLSE => return Err("shell closed".into()),
                _ => {}
            }
            let _ = (p.arg1, p.data);
        }
    }

    /// Answer anything the shell printed since (keeps the stream flowing).
    pub fn drain(&mut self) {
        self.s.set_read_timeout(Some(Duration::from_millis(30))).ok();
        while let Ok(p) = recv(&mut self.s) {
            if p.cmd == WRTE {
                let _ = send(&mut self.s, OKAY, 1, self.remote, &[]);
            }
        }
        self.s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    }
}
