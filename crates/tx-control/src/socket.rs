use std::{
    ffi::{OsStr, OsString},
    fmt::Write,
    fs, io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{ffi::OsStrExt, net::UnixListener},
    },
    path::{Path, PathBuf},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{
        AtFlags, CWD, FileType, Mode, OFlags, Stat, fchmod, fstat, linkat, openat, statat, unlinkat,
    },
    io::Errno,
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType, accept_with,
        bind, connect, listen, recv, send, socket_with,
    },
    rand::{GetRandomFlags, getrandom},
};

pub const MODE: u32 = 0o600;
const BACKLOG: i32 = 128;
const ATTEMPTS: usize = 16;
const NONCE: usize = 16;
const UNCONFIRMED: &str = "the socket made under a temporary name could not be confirmed as this process's own; what is there is left as it was";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<'a> {
    Checked(&'a OsStr),
    Listening(&'a OsStr),
    Proven(&'a OsStr),
}

fn random() -> io::Result<[u8; NONCE]> {
    let mut bytes = [0; NONCE];
    let mut filled = 0;
    while filled < NONCE {
        filled += getrandom(&mut bytes[filled..], GetRandomFlags::empty())?;
    }
    Ok(bytes)
}

pub fn temporary() -> io::Result<OsString> {
    let name = random()?
        .iter()
        .fold(String::from(".tx-drive-"), |mut name, byte| {
            let _ = write!(name, "{byte:02x}");
            name
        });
    Ok(OsString::from(name))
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

fn descriptor(file: &OwnedFd) -> PathBuf {
    Path::new("/proc/self/fd").join(file.as_raw_fd().to_string())
}

fn through(directory: &OwnedFd, name: &OsStr) -> io::Result<SocketAddrUnix> {
    Ok(SocketAddrUnix::new(
        descriptor(directory).join(name).as_path(),
    )?)
}

fn unix(flags: SocketFlags) -> io::Result<OwnedFd> {
    let family = AddressFamily::UNIX;
    socket_with(
        family,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | flags,
        None,
    )
    .map_err(io::Error::from)
}

fn entry(directory: &OwnedFd, name: &OsStr) -> io::Result<OwnedFd> {
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(openat(directory, name, flags, Mode::empty())?)
}

fn reach(entry: &OwnedFd) -> io::Result<OwnedFd> {
    let client = unix(SocketFlags::NONBLOCK)?;
    connect(&client, &SocketAddrUnix::new(descriptor(entry).as_path())?)?;
    Ok(client)
}

fn waiting(listener: &OwnedFd) -> io::Result<bool> {
    let mut polled = [PollFd::new(listener, PollFlags::IN)];
    let now = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    Ok(poll(&mut polled, Some(&now))? > 0)
}

fn ours(listener: &OwnedFd, entry: &OwnedFd, found: &Stat) -> io::Result<bool> {
    if Kind::of(found.st_mode) != Kind::Socket {
        return Ok(false);
    }
    let nonce = random()?;
    let client = reach(entry)?;
    send(&client, &nonce, SendFlags::empty())?;
    let mut left = BACKLOG + 1;
    while left > 0 && waiting(listener)? {
        left -= 1;
        let accepted = accept_with(listener, SocketFlags::CLOEXEC)?;
        let mut read = [0; NONCE];
        let answered = recv(&accepted, &mut read[..], RecvFlags::DONTWAIT)
            .is_ok_and(|(got, _)| got == NONCE)
            && read == nonce;
        if answered {
            return Ok(true);
        }
    }
    Ok(false)
}

fn confirmed(directory: &OwnedFd, listener: &OwnedFd, name: &OsStr) -> Option<(OwnedFd, Stat)> {
    let entry = entry(directory, name).ok()?;
    let found = fstat(&entry).ok()?;
    ours(listener, &entry, &found)
        .ok()?
        .then_some((entry, found))
}

type Identity = (u64, u64);

fn identity(stat: &Stat) -> Identity {
    (stat.st_dev, stat.st_ino)
}

fn removed(directory: &OwnedFd, name: &OsStr, known: Identity) -> io::Result<bool> {
    let found = statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let same = identity(&found) == known;
    if same {
        unlinkat(directory, name, AtFlags::empty())?;
    }
    Ok(same)
}

fn discard(directory: &OwnedFd, listener: &OwnedFd, name: &OsStr) {
    if let Some((_, found)) = confirmed(directory, listener, name) {
        let _ = removed(directory, name, identity(&found));
    }
}

fn masked() -> Result<(), Failure> {
    let status = fs::read_to_string("/proc/self/status")?;
    let mask = status
        .lines()
        .find_map(|line| line.strip_prefix("Umask:"))
        .and_then(|mask| u32::from_str_radix(mask.trim(), 8).ok())
        .unwrap_or(0);
    let mode = MODE & !mask;
    if mode == MODE {
        Ok(())
    } else {
        Err(Failure::Refused(format!(
            "the umask would create the socket with mode {mode:o}, not {MODE:o}"
        )))
    }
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
                    "something took the name before the socket was put there; it is left as it was",
                )
            }
            Self::Io(error) => error.to_string(),
            Self::Refused(reason) => reason,
        }
    }
}

#[derive(Clone, Copy)]
struct Target<'a> {
    name: &'a OsStr,
    stale: Option<Identity>,
}

type Names<'a> = &'a dyn Fn() -> io::Result<OsString>;
type Between<'a> = &'a dyn Fn(Step<'_>) -> io::Result<()>;

pub struct Bound {
    directory: OwnedFd,
    name: OsString,
    created: Identity,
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
        Self::inside(directory, &parent, name, user, &temporary, &|_| Ok(()))
    }

    pub fn within(
        directory: OwnedFd,
        name: &OsStr,
        user: u32,
        names: Names<'_>,
        between: Between<'_>,
    ) -> Result<(Self, UnixListener), String> {
        let shown = Path::new(name).display().to_string();
        Self::inside(
            directory,
            Path::new("."),
            name.to_owned(),
            user,
            names,
            between,
        )
        .map_err(|failure| format!("cannot serve {shown}: {}", failure.explained()))
    }

    fn inside(
        directory: OwnedFd,
        parent: &Path,
        name: OsString,
        user: u32,
        names: Names<'_>,
        between: Between<'_>,
    ) -> Result<(Self, UnixListener), Failure> {
        let stat = fstat(&directory)?;
        acceptable(stat.st_uid, stat.st_mode, user).map_err(|reason| {
            Failure::Refused(format!("the directory {} {reason}", parent.display()))
        })?;
        through(&directory, &name)?;
        masked()?;
        let stale = Self::inspected(&directory, &name, user)?;
        let socket = unix(SocketFlags::empty())?;
        fchmod(&socket, Mode::from_raw_mode(MODE))?;
        let hidden = Self::claimed(&directory, &socket, names)?;
        let target = Target { name: &name, stale };
        match Self::placed(&directory, &socket, &hidden, target, between) {
            Ok(created) => {
                let _ = removed(&directory, &hidden, created);
                let bound = Self {
                    directory,
                    name,
                    created,
                };
                Ok((bound, UnixListener::from(socket)))
            }
            Err(failure) => {
                discard(&directory, &socket, &hidden);
                Err(failure)
            }
        }
    }

    fn inspected(
        directory: &OwnedFd,
        name: &OsStr,
        user: u32,
    ) -> Result<Option<Identity>, Failure> {
        let Ok(existing) = entry(directory, name) else {
            return Ok(None);
        };
        let found = fstat(&existing)?;
        replaceable(Kind::of(found.st_mode), found.st_uid, user, &|| {
            reach(&existing).map(drop)
        })
        .map_err(|reason| Failure::Refused(format!("{reason}; it is left as it was")))?;
        Ok(Some(identity(&found)))
    }

    fn claimed(
        directory: &OwnedFd,
        socket: &OwnedFd,
        names: Names<'_>,
    ) -> Result<OsString, Failure> {
        for _ in 0..ATTEMPTS {
            let hidden = names()?;
            let outcome = bind(socket, &through(directory, &hidden)?);
            if outcome != Err(Errno::ADDRINUSE) {
                outcome?;
                return Ok(hidden);
            }
        }
        Err(Failure::Refused(String::from(
            "every temporary name tried for the socket was taken; each is left as it was",
        )))
    }

    fn placed(
        directory: &OwnedFd,
        socket: &OwnedFd,
        hidden: &OsStr,
        target: Target<'_>,
        between: Between<'_>,
    ) -> Result<Identity, Failure> {
        listen(socket, BACKLOG)?;
        between(Step::Listening(hidden))?;
        let (entry, created) = confirmed(directory, socket, hidden)
            .ok_or(Failure::Refused(String::from(UNCONFIRMED)))?;
        let mode = created.st_mode & 0o777;
        if mode != MODE {
            return Err(Failure::Refused(format!(
                "the socket was created with mode {mode:o}, not {MODE:o}"
            )));
        }
        between(Step::Proven(hidden))?;
        if let Some(stale) = target.stale {
            between(Step::Checked(target.name))?;
            if !removed(directory, target.name, stale).unwrap_or(true) {
                return Err(Failure::Refused(String::from(
                    "what is there changed while it was checked; it is left as it was",
                )));
            }
        }
        linkat(
            CWD,
            descriptor(&entry),
            directory,
            target.name,
            AtFlags::SYMLINK_FOLLOW,
        )?;
        Ok(identity(&created))
    }

    pub fn remove(&self) {
        let _ = removed(&self.directory, &self.name, self.created);
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        self.remove();
    }
}
