//! SFTP on the real file system (root's view), for scp/sftp clients.

use russh_sftp::protocol::{Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, StatusCode, Version};
use std::collections::HashMap;
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

/// The SFTP connection; when the SFTP session is over (this is dropped), tell the client
/// it ended cleanly, like a real sftp-server process exiting with 0 — scp checks that.
pub struct Ending<S: Send + 'static> {
    pub inner: Option<S>,
    pub end: Option<(russh::server::Handle, russh::ChannelId)>,
}
impl<S: Send + 'static> Drop for Ending<S> {
    fn drop(&mut self) {
        // the channel itself is kept until the exit status is out, or its own close would go first
        let inner = self.inner.take();
        if let Some((h, id)) = self.end.take() {
            tokio::spawn(async move {
                let _ = h.exit_status_request(id, 0).await;
                let _ = h.eof(id).await;
                let _ = h.close(id).await;
                drop(inner);
            });
        }
    }
}
impl<S: tokio::io::AsyncRead + Unpin + Send + 'static> tokio::io::AsyncRead for Ending<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.inner.as_mut() {
            Some(i) => Pin::new(i).poll_read(cx, buf),
            None => Poll::Ready(Ok(())),
        }
    }
}
impl<S: tokio::io::AsyncWrite + Unpin + Send + 'static> tokio::io::AsyncWrite for Ending<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.inner.as_mut() {
            Some(i) => Pin::new(i).poll_write(cx, buf),
            None => Poll::Ready(Ok(0)),
        }
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.inner.as_mut() {
            Some(i) => Pin::new(i).poll_flush(cx),
            None => Poll::Ready(Ok(())),
        }
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.inner.as_mut() {
            Some(i) => Pin::new(i).poll_shutdown(cx),
            None => Poll::Ready(Ok(())),
        }
    }
}

enum Open {
    File(std::fs::File),
    /// directory listing, sent in one go, then end-of-list
    Dir(Option<Vec<File>>),
}

#[derive(Default)]
pub struct Sftp {
    open: HashMap<String, Open>,
    next: u64,
}

fn ok(id: u32) -> Status {
    Status { id, status_code: StatusCode::Ok, error_message: "Ok".into(), language_tag: "en-US".into() }
}

fn code(e: std::io::Error) -> StatusCode {
    match e.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        std::io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

fn path(p: &SftpString) -> PathBuf {
    let s = p.to_string_lossy();
    if s.is_empty() || s == "." {
        PathBuf::from("/root")
    } else if s.starts_with('/') {
        PathBuf::from(s.as_ref())
    } else {
        Path::new("/root").join(s.as_ref())
    }
}

/// Tidy a path without needing it to exist ("/a/./b/../c" -> "/a/c").
fn normalise(p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(x) => out.push(x),
            _ => {}
        }
    }
    out
}

fn longname(name: &str, m: &std::fs::Metadata) -> String {
    let mode = m.permissions().mode();
    let kind = if m.is_dir() {
        'd'
    } else if m.file_type().is_symlink() {
        'l'
    } else {
        '-'
    };
    let mut perms = String::new();
    for (i, ch) in "rwxrwxrwx".chars().enumerate() {
        perms.push(if mode & (0o400 >> i) != 0 { ch } else { '-' });
    }
    format!("{kind}{perms} 1 root root {:>10} {name}", m.len())
}

impl Sftp {
    fn add(&mut self, o: Open) -> String {
        self.next += 1;
        let h = format!("h{}", self.next);
        self.open.insert(h.clone(), o);
        h
    }
    fn key(h: &SftpHandle) -> String {
        String::from_utf8_lossy(h.as_bytes()).into_owned()
    }
}

fn set_attrs(p: &Path, a: &FileAttributes) -> std::io::Result<()> {
    if let Some(size) = a.size {
        std::fs::OpenOptions::new().write(true).open(p)?.set_len(size)?;
    }
    if let Some(perm) = a.permissions {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(perm & 0o7777))?;
    }
    if let (Some(at), Some(mt)) = (a.atime, a.mtime) {
        let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).map_err(|_| std::io::ErrorKind::InvalidInput)?;
        let t = [libc::timeval { tv_sec: at as _, tv_usec: 0 }, libc::timeval { tv_sec: mt as _, tv_usec: 0 }];
        unsafe { libc::utimes(c.as_ptr(), t.as_ptr()) };
    }
    Ok(())
}

impl russh_sftp::server::Handler for Sftp {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _v: u32, _e: HashMap<String, String>) -> Result<Version, Self::Error> {
        Ok(Version::new())
    }

    async fn open(&mut self, id: u32, filename: SftpString, flags: OpenFlags, attrs: FileAttributes) -> Result<Handle, Self::Error> {
        let p = path(&filename);
        let mut o = std::fs::OpenOptions::new();
        o.read(flags.contains(OpenFlags::READ))
            .write(flags.contains(OpenFlags::WRITE) || flags.contains(OpenFlags::APPEND))
            .append(flags.contains(OpenFlags::APPEND))
            .truncate(flags.contains(OpenFlags::TRUNCATE));
        if flags.contains(OpenFlags::CREATE) {
            if flags.contains(OpenFlags::EXCLUDE) {
                o.create_new(true);
            } else {
                o.create(true);
            }
        }
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(attrs.permissions.map(|m| m & 0o7777).unwrap_or(0o644));
        }
        let f = o.open(&p).map_err(code)?;
        Ok(Handle { id, handle: self.add(Open::File(f)).into() })
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
        if let Some(Open::File(f)) = self.open.remove(&Self::key(&handle)) {
            let _ = f.sync_all();
        }
        Ok(ok(id))
    }

    async fn read(&mut self, id: u32, handle: SftpHandle, offset: u64, len: u32) -> Result<Data, Self::Error> {
        let Some(Open::File(f)) = self.open.get(&Self::key(&handle)) else { return Err(StatusCode::Failure) };
        let mut buf = vec![0u8; len.min(256 * 1024) as usize];
        let n = f.read_at(&mut buf, offset).map_err(code)?;
        if n == 0 {
            return Err(StatusCode::Eof);
        }
        buf.truncate(n);
        Ok(Data { id, data: buf })
    }

    async fn write(&mut self, id: u32, handle: SftpHandle, offset: u64, data: Vec<u8>) -> Result<Status, Self::Error> {
        let Some(Open::File(f)) = self.open.get(&Self::key(&handle)) else { return Err(StatusCode::Failure) };
        f.write_all_at(&data, offset).map_err(code)?;
        Ok(ok(id))
    }

    async fn lstat(&mut self, id: u32, p: SftpString) -> Result<Attrs, Self::Error> {
        let m = std::fs::symlink_metadata(path(&p)).map_err(code)?;
        Ok(Attrs { id, attrs: FileAttributes::from(&m) })
    }

    async fn stat(&mut self, id: u32, p: SftpString) -> Result<Attrs, Self::Error> {
        let m = std::fs::metadata(path(&p)).map_err(code)?;
        Ok(Attrs { id, attrs: FileAttributes::from(&m) })
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, Self::Error> {
        let Some(Open::File(f)) = self.open.get(&Self::key(&handle)) else { return Err(StatusCode::Failure) };
        let m = f.metadata().map_err(code)?;
        Ok(Attrs { id, attrs: FileAttributes::from(&m) })
    }

    async fn setstat(&mut self, id: u32, p: SftpString, attrs: FileAttributes) -> Result<Status, Self::Error> {
        set_attrs(&path(&p), &attrs).map_err(code)?;
        Ok(ok(id))
    }

    async fn fsetstat(&mut self, id: u32, handle: SftpHandle, attrs: FileAttributes) -> Result<Status, Self::Error> {
        let Some(Open::File(f)) = self.open.get(&Self::key(&handle)) else { return Err(StatusCode::Failure) };
        if let Some(size) = attrs.size {
            f.set_len(size).map_err(code)?;
        }
        if let Some(perm) = attrs.permissions {
            f.set_permissions(std::fs::Permissions::from_mode(perm & 0o7777)).map_err(code)?;
        }
        Ok(ok(id))
    }

    async fn opendir(&mut self, id: u32, p: SftpString) -> Result<Handle, Self::Error> {
        let dir = path(&p);
        let mut files = vec![];
        for e in std::fs::read_dir(&dir).map_err(code)?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Ok(m) = std::fs::symlink_metadata(e.path()) {
                let mut f = File::new(name.clone(), FileAttributes::from(&m));
                f.longname = longname(&name, &m);
                files.push(f);
            }
        }
        Ok(Handle { id, handle: self.add(Open::Dir(Some(files))).into() })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        match self.open.get_mut(&Self::key(&handle)) {
            Some(Open::Dir(list)) => match list.take() {
                Some(files) if !files.is_empty() => Ok(Name { id, files }),
                _ => Err(StatusCode::Eof),
            },
            _ => Err(StatusCode::Failure),
        }
    }

    async fn remove(&mut self, id: u32, p: SftpString) -> Result<Status, Self::Error> {
        std::fs::remove_file(path(&p)).map_err(code)?;
        Ok(ok(id))
    }

    async fn mkdir(&mut self, id: u32, p: SftpString, _a: FileAttributes) -> Result<Status, Self::Error> {
        std::fs::create_dir(path(&p)).map_err(code)?;
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, p: SftpString) -> Result<Status, Self::Error> {
        std::fs::remove_dir(path(&p)).map_err(code)?;
        Ok(ok(id))
    }

    async fn realpath(&mut self, id: u32, p: SftpString) -> Result<Name, Self::Error> {
        let full = path(&p);
        let real = std::fs::canonicalize(&full).unwrap_or_else(|_| normalise(&full));
        Ok(Name { id, files: vec![File::dummy(real.to_string_lossy().into_owned())] })
    }

    async fn rename(&mut self, id: u32, from: SftpString, to: SftpString) -> Result<Status, Self::Error> {
        std::fs::rename(path(&from), path(&to)).map_err(code)?;
        Ok(ok(id))
    }

    async fn readlink(&mut self, id: u32, p: SftpString) -> Result<Name, Self::Error> {
        let t = std::fs::read_link(path(&p)).map_err(code)?;
        Ok(Name { id, files: vec![File::dummy(t.to_string_lossy().into_owned())] })
    }

    async fn symlink(&mut self, id: u32, link: SftpString, target: SftpString) -> Result<Status, Self::Error> {
        std::os::unix::fs::symlink(target.to_string_lossy().as_ref(), path(&link)).map_err(code)?;
        Ok(ok(id))
    }
}
