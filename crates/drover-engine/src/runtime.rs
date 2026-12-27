use crate::client::SERVE_COMMAND;
use crate::failure::{report, Failure};
use crate::pty::OWN_EXECUTABLE;
use rustix::fs::inotify::{self, WatchFlags};
use rustix::fs::{fchmod, flock, open, FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use rustix::net::sockopt::socket_peercred;
use rustix::net::{
    bind, listen, socket_with, AddressFamily, SocketAddrUnix, SocketFlags, SocketType,
};
use rustix::process::getuid;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, Metadata, Permissions};
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

pub const BASE_VARIABLE: &str = "DROVER_ENGINE_RUNTIME_DIR";
const DEFAULT_BASE: &str = "/tmp";
const DIRECTORY_MODE: u32 = 0o700;
const SOCKET_MODE: u32 = 0o600;
const RIGHTS: u32 = 0o7777;
const BACKLOG: i32 = 128;
const ENGINE_NAME: &str = "drover-engine";
const REPLACED: &str = " (deleted)";
const PROCESS_NAMESPACE: &str = "ns/pid";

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

fn is_the_engine(program: &Path) -> bool {
    program.file_name().is_some_and(|name| {
        let name = name.to_string_lossy();
        let name = name.strip_suffix(REPLACED).unwrap_or(&name);
        name.starts_with(ENGINE_NAME)
    })
}

fn own_namespace() -> Option<PathBuf> {
    fs::read_link(Path::new("/proc/self").join(PROCESS_NAMESPACE)).ok()
}

fn directory_under(base: &Path) -> PathBuf {
    base.join(format!("drover-{}", own_uid()))
}

fn base_of(environment: &[u8]) -> PathBuf {
    let variable = format!("{BASE_VARIABLE}=");
    environment
        .split(|byte| *byte == 0)
        .find_map(|entry| entry.strip_prefix(variable.as_bytes()))
        .map_or_else(
            || PathBuf::from(DEFAULT_BASE),
            |base| PathBuf::from(OsStr::from_bytes(base)),
        )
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
            directory: directory_under(&base),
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

    fn is_served_by(&self, process: &Path) -> bool {
        let serving = format!("{OWN_EXECUTABLE}\0{SERVE_COMMAND}\0");
        fs::metadata(process).is_ok_and(|owner| owner.uid() == own_uid())
            && fs::read(process.join("cmdline")).is_ok_and(|line| line == serving.as_bytes())
            && fs::read_link(process.join("exe")).is_ok_and(|program| is_the_engine(&program))
            && fs::read_link(process.join(PROCESS_NAMESPACE))
                .is_ok_and(|theirs| own_namespace().is_some_and(|ours| ours == theirs))
            && fs::read(process.join("environ"))
                .is_ok_and(|environment| directory_under(&base_of(&environment)) == self.directory)
    }

    pub fn daemon_process(&self) -> bool {
        let processes = match fs::read_dir("/proc") {
            Ok(processes) => processes,
            Err(error) => {
                report(error);
                return false;
            }
        };
        processes
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().as_bytes().iter().all(u8::is_ascii_digit))
            .any(|entry| self.is_served_by(&entry.path()))
    }

    pub fn daemon_lives(&self) -> Result<bool, Failure> {
        Ok((self.verified()? && self.try_lock()?.is_none()) || self.daemon_process())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::Command;
    use std::time::Instant;

    #[test]
    fn the_folder_of_a_daemon_is_read_from_its_environment() {
        let uid = own_uid();
        let elsewhere = b"HOME=/home/dev\0DROVER_ENGINE_RUNTIME_DIR=/run/else where\0TERM=dumb\0";
        assert_eq!(
            directory_under(&base_of(elsewhere)),
            PathBuf::from(format!("/run/else where/drover-{uid}"))
        );
        assert_eq!(
            directory_under(&base_of(b"HOME=/home/dev\0")),
            PathBuf::from(format!("/tmp/drover-{uid}"))
        );
    }

    fn default_runtime() -> Runtime {
        Runtime {
            directory: directory_under(Path::new(DEFAULT_BASE)),
        }
    }

    #[test]
    fn another_program_that_serves_is_not_taken_for_the_engine() {
        let mut foreign = Command::new("sh")
            .args(["-c", "sleep 30; :", SERVE_COMMAND])
            .env_remove(BASE_VARIABLE)
            .spawn()
            .unwrap();
        let process = PathBuf::from(format!("/proc/{}", foreign.id()));
        let started = Instant::now();
        let serving =
            || fs::read(process.join("cmdline")).is_ok_and(|line| line.ends_with(b"\0serve\0"));
        while !serving() && started.elapsed().as_secs() < 20 {
            std::thread::yield_now();
        }
        assert!(serving());
        let taken = default_runtime().is_served_by(&process);
        foreign.kill().unwrap();
        foreign.wait().unwrap();
        assert!(!taken);
    }

    fn stand_in(program: &Path, place: &Path) -> std::process::Child {
        fs::write(place.join(SERVE_COMMAND), "sleep 30; :\n").unwrap();
        let child = Command::new(program)
            .arg0(OWN_EXECUTABLE)
            .arg(SERVE_COMMAND)
            .current_dir(place)
            .env_remove(BASE_VARIABLE)
            .spawn()
            .unwrap();
        let line = PathBuf::from(format!("/proc/{}/cmdline", child.id()));
        let expected = format!("{OWN_EXECUTABLE}\0{SERVE_COMMAND}\0");
        let started = Instant::now();
        while fs::read(&line).unwrap() != expected.as_bytes() && started.elapsed().as_secs() < 20 {
            std::thread::yield_now();
        }
        child
    }

    fn taken_for_the_engine(mut child: std::process::Child, after: impl FnOnce()) -> bool {
        after();
        let process = PathBuf::from(format!("/proc/{}", child.id()));
        let taken = default_runtime().is_served_by(&process);
        child.kill().unwrap();
        child.wait().unwrap();
        taken
    }

    #[test]
    fn the_engine_is_known_by_its_command_and_its_program() {
        let place = tempfile::tempdir().unwrap();
        let imitation = stand_in(Path::new("/bin/sh"), place.path());
        assert!(!taken_for_the_engine(imitation, || ()));

        let program = place.path().join("drover-engine-linux-x86_64");
        fs::copy("/bin/sh", &program).unwrap();
        assert!(taken_for_the_engine(
            stand_in(&program, place.path()),
            || ()
        ));
        let replaced = stand_in(&program, place.path());
        assert!(taken_for_the_engine(replaced, || fs::remove_file(&program).unwrap()));

        assert!(is_the_engine(Path::new(
            "/home/dev/.local/bin/drover-engine"
        )));
        assert!(is_the_engine(Path::new(
            "/home/dev/drover-engine (deleted)"
        )));
        assert!(!is_the_engine(Path::new("/usr/bin/ollama")));
        assert!(!is_the_engine(Path::new("/drover-engine/sh")));
        assert_eq!(
            fs::read_link(format!("/proc/{}/ns/pid", std::process::id())).ok(),
            own_namespace()
        );
        assert!(own_namespace().is_some());
    }

    #[test]
    fn measures_a_recheck_of_the_folder_and_a_search_for_a_daemon() {
        let base = tempfile::tempdir().unwrap();
        let runtime = Runtime {
            directory: directory_under(base.path()),
        };
        runtime.create().unwrap();
        let lock = runtime.try_lock().unwrap().unwrap();
        let (_listener, socket) = runtime.listen().unwrap();
        let rounds = 1000;
        let started = Instant::now();
        for _ in 0..rounds {
            runtime.create().unwrap();
            assert!(runtime.holds(&lock).unwrap());
            assert!(runtime.socket_is(socket).unwrap());
        }
        let recheck = started.elapsed() / rounds;
        let started = Instant::now();
        for _ in 0..100 {
            assert!(!runtime.daemon_process());
        }
        eprintln!(
            "measure recheck of folder, lock and socket: {recheck:?} each; search for a daemon among the processes: {:?} each",
            started.elapsed() / 100
        );
        assert!(runtime.try_lock().unwrap().is_none());
    }
}
