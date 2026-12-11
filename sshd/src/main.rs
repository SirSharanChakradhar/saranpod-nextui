//! saranpod-sshd: the SSH server of Saran (the OS).
//!
//! Public-key login only (keys in /root/.ssh/authorized_keys), commands with their exit
//! status, an interactive shell with a terminal, and SFTP (which `scp` uses).
//! The host key is the Brick's existing ed25519 key, so clients see the same machine.
//!
//!   saranpod-sshd [port]        (default 22)

mod sftp;

use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{PrivateKey, PublicKey};
use russh::server::{Msg, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, Pty};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const AUTHORIZED: &str = "/root/.ssh/authorized_keys";
const DROPBEAR_KEY: &str = "/etc/dropbear/dropbear_ed25519_host_key";
const OWN_KEY: &str = "/etc/saranpod_ssh_host_ed25519";
const PATH: &str = "/usr/saranpod/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/trimui/bin";

fn log(m: &str) {
    eprintln!("sshd: {m}");
}

/// The host key: the dropbear ed25519 key if there is one (same identity as before),
/// else our own, created once.
fn host_key() -> PrivateKey {
    // dropbear format: string "ssh-ed25519", string(32-byte seed + 32-byte public key)
    if let Ok(b) = std::fs::read(DROPBEAR_KEY) {
        if b.len() == 83 && &b[4..15] == b"ssh-ed25519" {
            let mut seed = [0u8; 32];
            seed.copy_from_slice(&b[19..51]);
            return PrivateKey::from(Ed25519Keypair::from_seed(&seed));
        }
    }
    if let Ok(b) = std::fs::read(OWN_KEY) {
        if let Ok(seed) = <[u8; 32]>::try_from(b.as_slice()) {
            return PrivateKey::from(Ed25519Keypair::from_seed(&seed));
        }
    }
    let mut seed = [0u8; 32];
    if let Ok(mut f) = File::open("/dev/urandom") {
        let _ = f.read_exact(&mut seed);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode_600().open(OWN_KEY) {
        let _ = f.write_all(&seed);
    }
    PrivateKey::from(Ed25519Keypair::from_seed(&seed))
}

trait Mode600 {
    fn mode_600(&mut self) -> &mut Self;
}
impl Mode600 for std::fs::OpenOptions {
    fn mode_600(&mut self) -> &mut Self {
        use std::os::unix::fs::OpenOptionsExt;
        self.mode(0o600)
    }
}

fn authorized_keys() -> Vec<PublicKey> {
    std::fs::read_to_string(AUTHORIZED)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            // allow "options ssh-ed25519 AAAA… comment": start at the key type
            let i = l.find("ssh-").or_else(|| l.find("ecdsa-")).unwrap_or(0);
            PublicKey::from_openssh(&l[i..]).ok()
        })
        .collect()
}

#[derive(Clone)]
struct Server;

impl russh::server::Server for Server {
    type Handler = Client;
    fn new_client(&mut self, peer: Option<std::net::SocketAddr>) -> Client {
        Client { peer, chans: HashMap::new() }
    }
}

#[derive(Default)]
struct Chan {
    channel: Option<Channel<Msg>>,
    pty: Option<(String, u16, u16)>,
    /// terminal master, for a shell or command with a terminal
    master: Option<Arc<File>>,
    env: Vec<(String, String)>,
}

struct Client {
    peer: Option<std::net::SocketAddr>,
    chans: HashMap<ChannelId, Chan>,
}

fn winsize(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 }
}

impl Client {
    /// Start `cmd` (None = login shell) on a channel, with a terminal if one was asked for.
    fn start(&mut self, id: ChannelId, cmd: Option<String>, session: &mut Session) {
        let handle = session.handle();
        let Some(ch) = self.chans.get_mut(&id) else { return };
        // input from the client is read from the channel itself (that also keeps the
        // flow-control window moving, so large uploads don't stall)
        let Some(mut channel) = ch.channel.take() else { return };
        let mut c = std::process::Command::new("/bin/sh");
        match &cmd {
            Some(cmd) => {
                c.arg("-c").arg(cmd);
            }
            None => {
                c.arg("-l");
            }
        }
        c.env_clear().env("HOME", "/root").env("USER", "root").env("LOGNAME", "root").env("SHELL", "/bin/sh").env("PATH", PATH);
        c.env("LD_LIBRARY_PATH", "/usr/trimui/lib");
        for (k, v) in &ch.env {
            c.env(k, v);
        }
        c.current_dir("/root");

        if let Some((term, cols, rows)) = ch.pty.clone() {
            // ---- with a terminal
            let (mut m, mut s) = (0, 0);
            let mut ws = winsize(cols, rows);
            if unsafe { libc::openpty(&mut m, &mut s, std::ptr::null_mut(), std::ptr::null(), &mut ws) } != 0 {
                log("openpty failed");
                return;
            }
            let master = Arc::new(unsafe { File::from_raw_fd(m) });
            let slave = unsafe { OwnedFd::from_raw_fd(s) };
            c.env("TERM", if term.is_empty() { "xterm" } else { &term });
            let (a, b) = (slave.try_clone(), slave.try_clone());
            let (Ok(a), Ok(b)) = (a, b) else { return };
            c.stdin(Stdio::from(slave)).stdout(Stdio::from(a)).stderr(Stdio::from(b));
            unsafe {
                c.pre_exec(|| {
                    libc::setsid();
                    libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                    Ok(())
                });
            }
            let mut child = match c.spawn() {
                Ok(k) => k,
                Err(e) => {
                    log(&format!("spawn: {e}"));
                    return;
                }
            };
            drop(c); // closes our copies of the terminal's slave side
            ch.master = Some(master.clone());
            let input = master.clone();
            tokio::spawn(async move {
                while let Some(msg) = channel.wait().await {
                    match msg {
                        russh::ChannelMsg::Data { data } => {
                            let _ = (&*input).write_all(&data);
                        }
                        russh::ChannelMsg::Close => break,
                        _ => {}
                    }
                }
            });
            let rt = tokio::runtime::Handle::current();
            tokio::task::spawn_blocking(move || {
                let mut buf = vec![0u8; 16384];
                let mut f = &*master;
                loop {
                    match f.read(&mut buf) {
                        Ok(0) | Err(_) => break, // EIO once the shell and everything it started is gone
                        Ok(n) => {
                            if rt.block_on(handle.data(id, buf[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                    }
                }
                let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
                rt.block_on(async {
                    let _ = handle.exit_status_request(id, code as u32).await;
                    let _ = handle.eof(id).await;
                    let _ = handle.close(id).await;
                });
            });
        } else {
            // ---- plain pipes
            let mut c = tokio::process::Command::from(c);
            c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(false);
            let mut child = match c.spawn() {
                Ok(k) => k,
                Err(e) => {
                    log(&format!("spawn: {e}"));
                    return;
                }
            };
            let mut stdin = child.stdin.take();
            tokio::spawn(async move {
                while let Some(msg) = channel.wait().await {
                    match msg {
                        russh::ChannelMsg::Data { data } => {
                            if let Some(i) = stdin.as_mut() {
                                if i.write_all(&data).await.is_err() {
                                    stdin = None;
                                }
                            }
                        }
                        russh::ChannelMsg::Eof => stdin = None, // end of input
                        russh::ChannelMsg::Close => break,
                        _ => {}
                    }
                }
            });
            let mut out = child.stdout.take().expect("stdout");
            let mut err = child.stderr.take().expect("stderr");
            tokio::spawn(async move {
                let h2 = handle.clone();
                let e = tokio::spawn(async move {
                    let mut buf = vec![0u8; 16384];
                    while let Ok(n) = err.read(&mut buf).await {
                        if n == 0 || h2.extended_data(id, 1, buf[..n].to_vec()).await.is_err() {
                            break;
                        }
                    }
                });
                let mut buf = vec![0u8; 32768];
                while let Ok(n) = out.read(&mut buf).await {
                    if n == 0 || handle.data(id, buf[..n].to_vec()).await.is_err() {
                        break;
                    }
                }
                let _ = e.await;
                let code = child.wait().await.ok().and_then(|s| s.code()).unwrap_or(1);
                let _ = handle.exit_status_request(id, code as u32).await;
                let _ = handle.eof(id).await;
                let _ = handle.close(id).await;
            });
        }
    }
}

impl russh::server::Handler for Client {
    type Error = russh::Error;

    async fn auth_publickey_offered(&mut self, user: &str, key: russh::server::PublicKeyOffer<'_>) -> Result<russh::server::Auth, Self::Error> {
        Ok(if user == "root" && authorized_keys().iter().any(|k| k.key_data() == key.public_key.key_data()) {
            russh::server::Auth::Accept
        } else {
            russh::server::Auth::reject()
        })
    }

    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<russh::server::Auth, Self::Error> {
        let ok = user == "root" && authorized_keys().iter().any(|k| k.key_data() == key.public_key.key_data());
        if ok {
            log(&format!("login from {}", self.peer.map(|p| p.ip().to_string()).unwrap_or_default()));
            Ok(russh::server::Auth::Accept)
        } else {
            Ok(russh::server::Auth::reject())
        }
    }

    async fn channel_open_session(&mut self, channel: Channel<Msg>, reply: russh::server::ChannelOpenHandle, _s: &mut Session) -> Result<(), Self::Error> {
        self.chans.insert(channel.id(), Chan { channel: Some(channel), ..Default::default() });
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        id: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(ch) = self.chans.get_mut(&id) {
            ch.pty = Some((term.to_string(), cols.clamp(1, 1000) as u16, rows.clamp(1, 1000) as u16));
        }
        session.channel_success(id)?;
        Ok(())
    }

    async fn env_request(&mut self, id: ChannelId, name: &str, value: &str, session: &mut Session) -> Result<(), Self::Error> {
        if let Some(ch) = self.chans.get_mut(&id) {
            if name == "LANG" || name.starts_with("LC_") || name == "TERM" {
                ch.env.push((name.to_string(), value.to_string()));
            }
        }
        session.channel_success(id)?;
        Ok(())
    }

    async fn window_change_request(&mut self, id: ChannelId, cols: u32, rows: u32, _pw: u32, _ph: u32, _s: &mut Session) -> Result<(), Self::Error> {
        if let Some(m) = self.chans.get(&id).and_then(|c| c.master.as_ref()) {
            let ws = winsize(cols.clamp(1, 1000) as u16, rows.clamp(1, 1000) as u16);
            unsafe { libc::ioctl(m.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) };
        }
        Ok(())
    }

    async fn shell_request(&mut self, id: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        self.start(id, None, session);
        Ok(())
    }

    async fn exec_request(&mut self, id: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        self.start(id, Some(String::from_utf8_lossy(data).into_owned()), session);
        Ok(())
    }

    async fn subsystem_request(&mut self, id: ChannelId, name: &str, session: &mut Session) -> Result<(), Self::Error> {
        match (name, self.chans.get_mut(&id).and_then(|c| c.channel.take())) {
            ("sftp", Some(channel)) => {
                session.channel_success(id)?;
                let stream = sftp::Ending { inner: Some(channel.into_stream()), end: Some((session.handle(), id)) };
                russh_sftp::server::run(stream, sftp::Sftp::default()).await;
            }
            _ => session.channel_failure(id)?,
        }
        Ok(())
    }

    async fn channel_close(&mut self, id: ChannelId, _s: &mut Session) -> Result<(), Self::Error> {
        self.chans.remove(&id);
        Ok(())
    }
}

/// Present while Remote Login is turned off in Settings.
const SSH_OFF: &str = "/usr/saranpod/data/ssh-off";

#[tokio::main]
async fn main() {
    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(22);
    // Settings → Remote Login off: wait here (boot.sh would only start us again) until it is on
    let off = std::path::Path::new(SSH_OFF);
    if off.exists() {
        log("Remote Login is off (Settings)");
        while off.exists() {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    let config = russh::server::Config {
        keys: vec![host_key()],
        auth_rejection_time: std::time::Duration::from_secs(1),
        auth_rejection_time_initial: Some(std::time::Duration::from_secs(0)),
        inactivity_timeout: None,
        keepalive_interval: Some(std::time::Duration::from_secs(30)),
        methods: russh::MethodSet::from(&[russh::MethodKind::PublicKey][..]),
        ..Default::default()
    };
    log(&format!("listening on port {port}"));
    if let Err(e) = Server.run_on_address(Arc::new(config), ("0.0.0.0", port)).await {
        log(&format!("{e}"));
        std::process::exit(1);
    }
}
