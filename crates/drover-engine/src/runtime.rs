use crate::failure::{report, Failure};
use rustix::fs::Mode;
use rustix::net::sockopt::socket_peercred;
use rustix::process::{getuid, umask};
use std::env;
use std::fs::{self, DirBuilder, Metadata, Permissions};
use std::io::{ErrorKind, Read};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const BASE_VARIABLE: &str = "DROVER_ENGINE_RUNTIME_DIR";
const DEFAULT_BASE: &str = "/tmp";
const DIRECTORY_MODE: u32 = 0o700;
const SOCKET_MODE: u32 = 0o600;
const RIGHTS: u32 = 0o7777;
const REVIVE_PATIENCE: Duration = Duration::from_secs(5);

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

    fn guard_address(&self) -> Result<SocketAddr, Failure> {
        let name = format!("drover-engine{}", self.directory.display());
        Ok(SocketAddr::from_abstract_name(name)?)
    }

    pub fn guard(&self) -> Result<Option<UnixListener>, Failure> {
        match UnixListener::bind_addr(&self.guard_address()?) {
            Ok(guard) => Ok(Some(guard)),
            Err(error) if error.kind() == ErrorKind::AddrInUse => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn revive(&self) -> Result<bool, Failure> {
        let mut daemon = match UnixStream::connect_addr(&self.guard_address()?) {
            Ok(daemon) if same_user(&daemon) => daemon,
            Ok(_) => return Err(Failure::UnsafeRuntime),
            Err(error) if error.kind() == ErrorKind::ConnectionRefused => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        daemon.set_read_timeout(Some(REVIVE_PATIENCE))?;
        match daemon.read(&mut [0u8; 1]) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::ConnectionReset => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    pub fn reach(&self) -> Result<Option<UnixStream>, Failure> {
        match self.connect()? {
            None if self.revive()? => self.connect(),
            reached => Ok(reached),
        }
    }

    pub fn listen(&self) -> Result<(UnixListener, Identity), Failure> {
        match fs::remove_file(self.socket()) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        let previous = umask(Mode::from_raw_mode(RIGHTS & !SOCKET_MODE));
        let bound = UnixListener::bind(self.socket());
        umask(previous);
        let listener = bound?;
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
