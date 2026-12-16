use std::{
    ffi::{OsStr, OsString},
    io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{ffi::OsStrExt, net::UnixListener},
    },
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
};

use rustix::{
    fs::{
        AtFlags, CWD, FileType, Mode, OFlags, RenameFlags, fchmod, fstat, openat, renameat_with,
        statat, unlinkat,
    },
    io::Errno,
    net::{
        AddressFamily, SocketAddrUnix, SocketFlags, SocketType, bind, connect, listen, socket_with,
    },
};

pub const MODE: u32 = 0o600;
const BACKLOG: i32 = 128;

static TEMPORARY: AtomicU64 = AtomicU64::new(0);

fn temporary() -> OsString {
    let serial = TEMPORARY.fetch_add(1, Ordering::SeqCst);
    OsString::from(format!(".tx-drive-{}-{serial}", process::id()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Socket,
    Link,
    Directory,
    File,
    Other,
}

impl Kind {
    #[must_use]
    pub fn of(mode: u32) -> Self {
        match FileType::from_raw_mode(mode) {
            FileType::Socket => Self::Socket,
            FileType::Symlink => Self::Link,
            FileType::Directory => Self::Directory,
            FileType::RegularFile => Self::File,
            _ => Self::Other,
        }
    }
}

#[must_use]
pub fn admitted(peer: u32, user: u32) -> bool {
    peer == user
}

pub fn acceptable(owner: u32, mode: u32, user: u32) -> Result<(), &'static str> {
    if owner != user {
        return Err("is not owned by you");
    }
    if mode & 0o022 != 0 {
        return Err("can be written by its group or others");
    }
    Ok(())
}

pub fn replaceable(
    kind: Kind,
    owner: u32,
    user: u32,
    connected: &dyn Fn() -> io::Result<()>,
) -> Result<(), String> {
    let reason = match kind {
        Kind::File => "a file that is not a socket",
        Kind::Directory => "a directory",
        Kind::Link => "a symbolic link",
        Kind::Other => "something that is not a socket",
        Kind::Socket if owner != user => "a socket of another user",
        Kind::Socket => match connected() {
            Err(error) if error.raw_os_error() == Some(Errno::CONNREFUSED.raw_os_error()) => {
                return Ok(());
            }
            Ok(()) => "a socket that something answers on",
            Err(_) => "a socket that cannot be reached",
        },
    };
    Err(format!("{reason} is there"))
}

fn split(path: &Path) -> Option<(PathBuf, OsString)> {
    let bytes = path.as_os_str().as_bytes();
    let (parent, name) = match bytes.iter().rposition(|byte| *byte == b'/') {
        Some(0) => (&b"/"[..], &bytes[1..]),
        Some(at) => (&bytes[..at], &bytes[at + 1..]),
        None => (&b"."[..], bytes),
    };
    let named = !matches!(name, b"" | b"." | b"..");
    named.then(|| {
        (
            PathBuf::from(OsStr::from_bytes(parent)),
            OsStr::from_bytes(name).to_owned(),
        )
    })
}

fn through(directory: &OwnedFd, name: &OsStr) -> io::Result<SocketAddrUnix> {
    let path = Path::new("/proc/self/fd")
        .join(directory.as_raw_fd().to_string())
        .join(name);
    Ok(SocketAddrUnix::new(path.as_path())?)
}

fn unix() -> io::Result<OwnedFd> {
    let family = AddressFamily::UNIX;
    socket_with(family, SocketType::STREAM, SocketFlags::CLOEXEC, None).map_err(io::Error::from)
}

pub fn started(socket: &OwnedFd) -> io::Result<()> {
    Ok(listen(socket, BACKLOG)?)
}

fn probe(directory: &OwnedFd, name: &OsStr) -> io::Result<()> {
    let probe = unix()?;
    Ok(connect(&probe, &through(directory, name)?)?)
}

enum Failure {
    Io(io::Error),
    Refused(String),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<Errno> for Failure {
    fn from(error: Errno) -> Self {
        Self::Io(error.into())
    }
}

impl Failure {
    fn explained(self) -> String {
        match self {
            Self::Io(error) if error.raw_os_error() == Some(Errno::NAMETOOLONG.raw_os_error()) => {
                String::from("the name is too long for a socket")
            }
            Self::Io(error) if error.raw_os_error() == Some(Errno::EXIST.raw_os_error()) => {
                String::from(
                    "something took the name before the socket was moved there; it is left as it was",
                )
            }
            Self::Io(error) => error.to_string(),
            Self::Refused(reason) => reason,
        }
    }
}

pub struct Bound {
    directory: OwnedFd,
    name: OsString,
    device: u64,
    inode: u64,
}

impl Bound {
    pub fn bind(path: &Path, user: u32) -> Result<(Self, UnixListener), String> {
        Self::opened(path, user)
            .map_err(|failure| format!("cannot serve {}: {}", path.display(), failure.explained()))
    }

    fn opened(path: &Path, user: u32) -> Result<(Self, UnixListener), Failure> {
        let (parent, name) =
            split(path).ok_or(Failure::Refused(String::from("it does not name a socket")))?;
        let directory = openat(
            CWD,
            &parent,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        Self::inside(directory, &parent, name, user, &started)
    }

    pub fn within(
        directory: OwnedFd,
        name: &OsStr,
        user: u32,
        listening: &dyn Fn(&OwnedFd) -> io::Result<()>,
    ) -> Result<(Self, UnixListener), String> {
        let shown = Path::new(name).display().to_string();
        Self::inside(directory, Path::new("."), name.to_owned(), user, listening)
            .map_err(|failure| format!("cannot serve {shown}: {}", failure.explained()))
    }

    fn inside(
        directory: OwnedFd,
        parent: &Path,
        name: OsString,
        user: u32,
        listening: &dyn Fn(&OwnedFd) -> io::Result<()>,
    ) -> Result<(Self, UnixListener), Failure> {
        let stat = fstat(&directory)?;
        acceptable(stat.st_uid, stat.st_mode, user).map_err(|reason| {
            Failure::Refused(format!("the directory {} {reason}", parent.display()))
        })?;
        if let Ok(found) = statat(&directory, &name, AtFlags::SYMLINK_NOFOLLOW) {
            replaceable(Kind::of(found.st_mode), found.st_uid, user, &|| {
                probe(&directory, &name)
            })
            .map_err(|reason| Failure::Refused(format!("{reason}; it is left as it was")))?;
            unlinkat(&directory, &name, AtFlags::empty())?;
        }
        through(&directory, &name)?;
        let socket = unix()?;
        fchmod(&socket, Mode::from_raw_mode(MODE))?;
        let hidden = temporary();
        bind(&socket, &through(&directory, &hidden)?)?;
        let created = statat(&directory, &hidden, AtFlags::SYMLINK_NOFOLLOW)?;
        let mut bound = Self {
            directory,
            name: hidden,
            device: created.st_dev,
            inode: created.st_ino,
        };
        let mode = created.st_mode & 0o777;
        if mode != MODE {
            return Err(Failure::Refused(format!(
                "the socket was created with mode {mode:o}, not {MODE:o}"
            )));
        }
        listening(&socket)?;
        renameat_with(
            &bound.directory,
            &bound.name,
            &bound.directory,
            &name,
            RenameFlags::NOREPLACE,
        )?;
        bound.name = name;
        Ok((bound, UnixListener::from(socket)))
    }

    pub fn remove(&self) {
        let Ok(found) = statat(&self.directory, &self.name, AtFlags::SYMLINK_NOFOLLOW) else {
            return;
        };
        if found.st_dev == self.device && found.st_ino == self.inode {
            let _ = unlinkat(&self.directory, &self.name, AtFlags::empty());
        }
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        self.remove();
    }
}
