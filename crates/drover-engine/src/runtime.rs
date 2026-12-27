use crate::failure::{report, Failure};
use rustix::fs::inotify::{self, WatchFlags};
use rustix::fs::{fchmod, flock, open, FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use rustix::net::sockopt::socket_peercred;
use rustix::net::{
    bind, listen, socket_with, AddressFamily, SocketAddrUnix, SocketFlags, SocketType,
};
use rustix::process::getuid;
use std::env;
use std::fs::{self, DirBuilder, File, Metadata, Permissions};
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

pub const BASE_VARIABLE: &str = "DROVER_ENGINE_RUNTIME_DIR";
const DEFAULT_BASE: &str = "/tmp";
const DIRECTORY_MODE: u32 = 0o700;
const SOCKET_MODE: u32 = 0o600;
const RIGHTS: u32 = 0o7777;
const BACKLOG: i32 = 128;

pub type Identity = (u64, u64);

pub struct Runtime {
    directory: PathBuf,
}

pub fn own_uid() -> u32 {
    getuid().as_raw()
}

pub fn same_user(stream: &UnixStream) -> bool {
    socket_peercred(stream).is_ok_and(|peer| peer.uid.as_raw() == own_uid())
}

fn present(path: &Path) -> Result<Option<Metadata>, Failure> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn private_directory(metadata: &Metadata) -> bool {
    metadata.file_type().is_dir()
        && metadata.uid() == own_uid()
        && metadata.mode() & RIGHTS == DIRECTORY_MODE
}

fn private_socket(metadata: &Metadata) -> bool {
    metadata.file_type().is_socket()
        && metadata.uid() == own_uid()
        && metadata.mode() & RIGHTS == SOCKET_MODE
}

fn identity(metadata: &Metadata) -> Identity {
    (metadata.dev(), metadata.ino())
}

fn checked(metadata: &Metadata, accepted: fn(&Metadata) -> bool) -> Result<(), Failure> {
    if accepted(metadata) {
        Ok(())
    } else {
        Err(Failure::UnsafeRuntime)
    }
}

impl Runtime {
    pub fn locate() -> Result<Self, Failure> {
        let base =
            env::var_os(BASE_VARIABLE).map_or_else(|| PathBuf::from(DEFAULT_BASE), PathBuf::from);
        if !base.is_absolute() {
            return Err(Failure::UnsafeRuntime);
        }
        Ok(Self {
            directory: base.join(format!("drover-{}", own_uid())),
        })
    }

    pub fn socket(&self) -> PathBuf {
        self.directory.join("engine.sock")
    }

    fn verified(&self) -> Result<bool, Failure> {
        match present(&self.directory)? {
            Some(metadata) => checked(&metadata, private_directory).map(|()| true),
            None => Ok(false),
        }
    }

    pub fn create(&self) -> Result<(), Failure> {
        if self.verified()? {
            return Ok(());
        }
        match DirBuilder::new()
            .mode(DIRECTORY_MODE)
            .create(&self.directory)
        {
            Ok(()) => fs::set_permissions(&self.directory, Permissions::from_mode(DIRECTORY_MODE))?,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        if self.verified()? {
            Ok(())
        } else {
            Err(Failure::UnsafeRuntime)
        }
    }

    pub fn connect(&self) -> Result<Option<UnixStream>, Failure> {
        if !self.verified()? {
            return Ok(None);
        }
        let Some(metadata) = present(&self.socket())? else {
            return Ok(None);
        };
        checked(&metadata, private_socket)?;
        match UnixStream::connect(self.socket()) {
            Ok(stream) if same_user(&stream) => Ok(Some(stream)),
            Ok(_) => Err(Failure::UnsafeRuntime),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::ConnectionRefused | ErrorKind::NotFound
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn opened(&self) -> Result<File, Failure> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let directory = File::from(open(&self.directory, flags, Mode::empty())?);
        checked(&directory.metadata()?, private_directory)?;
        Ok(directory)
    }

    pub fn try_lock(&self) -> Result<Option<File>, Failure> {
        let directory = self.opened()?;
        match flock(&directory, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(directory)),
            Err(Errno::WOULDBLOCK) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn wait_for_the_lock(&self) -> Result<File, Failure> {
        let directory = self.opened()?;
        loop {
            match flock(&directory, FlockOperation::LockExclusive) {
                Ok(()) => return Ok(directory),
                Err(Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    pub fn daemon_lives(&self) -> Result<bool, Failure> {
        Ok(self.verified()? && self.try_lock()?.is_none())
    }

    pub fn holds(&self, lock: &File) -> Result<bool, Failure> {
        let locked = identity(&lock.metadata()?);
        Ok(present(&self.directory)?.is_some_and(|metadata| identity(&metadata) == locked))
    }

    pub fn watch(&self, watcher: &OwnedFd) -> Result<(), Failure> {
        let changes = WatchFlags::DELETE
            | WatchFlags::DELETE_SELF
            | WatchFlags::MOVED_FROM
            | WatchFlags::MOVE_SELF
            | WatchFlags::ONLYDIR;
        inotify::add_watch(watcher, &self.directory, changes)?;
        Ok(())
    }

    pub fn listen(&self) -> Result<(UnixListener, Identity), Failure> {
        match fs::remove_file(self.socket()) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        let socket = socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC,
            None,
        )?;
        fchmod(&socket, Mode::from_raw_mode(SOCKET_MODE))?;
        bind(&socket, &SocketAddrUnix::new(self.socket())?)?;
        listen(&socket, BACKLOG)?;
        let listener = UnixListener::from(socket);
        fs::set_permissions(self.socket(), Permissions::from_mode(SOCKET_MODE))?;
        match present(&self.socket())? {
            Some(metadata) => {
                checked(&metadata, private_socket).map(|()| (listener, identity(&metadata)))
            }
            None => Err(Failure::UnsafeRuntime),
        }
    }

    pub fn socket_is(&self, expected: Identity) -> Result<bool, Failure> {
        Ok(self.verified()?
            && present(&self.socket())?.is_some_and(|metadata| identity(&metadata) == expected))
    }

    pub fn remove_socket(&self, expected: Identity) {
        match self.socket_is(expected) {
            Ok(true) => {
                if let Err(error) = fs::remove_file(self.socket()) {
                    report(error);
                }
            }
            Ok(false) => {}
            Err(failure) => report(failure),
        }
    }
}
