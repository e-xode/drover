use crate::handle::{failed, last, locked, owned, raw, wide};
use crate::identity::{level_of, Identity, Sid};
use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::mem::{replace, size_of, zeroed};
use std::os::windows::io::OwnedHandle;
use std::process;
use std::ptr::{null, null_mut};
use std::slice;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND,
    ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY,
    ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    AclSizeInformation, EqualSid, GetAce, GetAclInformation, RevertToSelf, ACCESS_ALLOWED_ACE, ACL,
    ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION, LABEL_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE,
    FILE_FLAG_OVERLAPPED, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, PIPE_ACCESS_OUTBOUND,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    ImpersonateNamedPipeClient, WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

const PREFIX: &str = r"\\.\pipe\";
const LEAF_MAX: usize = 200;
const BUFFER: u32 = 64 * 1024;
const BUSY_WAIT: u32 = 2000;
const BUSY_ATTEMPTS: u32 = 5;
const ALLOWED: u8 = 0;
const LABELLED: u8 = 0x11;
const NO_WRITE_UP: u32 = 1;
const HELD: u32 =
    OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION;
const WITHOUT_LIMIT: u32 = 0;
const WRITE_LIMIT: u32 = 30_000;
const WITHOUT_WAITING: u32 = 0;
const FEED_BUFFER: u32 = 4096;
static FEEDS: AtomicU32 = AtomicU32::new(0);
const FLUSH_PATIENCE: Duration = Duration::from_secs(10);

fn path(leaf: &str) -> io::Result<Vec<u16>> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if leaf.is_empty() || leaf.len() > LEAF_MAX || !leaf.chars().all(plain) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    wide(format!("{PREFIX}{leaf}"))
}

fn rules(identity: &Identity) -> String {
    format!(
        "O:{sid}D:P(A;;GA;;;{sid})S:(ML;;NWNR;;;{label})",
        sid = identity.sid,
        label = identity.level.label()
    )
}

pub(crate) struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    pub(crate) fn pointer(&self) -> PSECURITY_DESCRIPTOR {
        self.0
    }

    pub(crate) fn written(rules: &str) -> io::Result<Self> {
        let text = wide(rules)?;
        let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        };
        if converted == 0 {
            return Err(last());
        }
        Ok(Self(descriptor))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

struct Held {
    descriptor: Descriptor,
    owner: PSID,
    granted: *mut ACL,
    labels: *mut ACL,
}

struct Entry {
    mask: u32,
    holder: PSID,
}

fn only_entry(list: *mut ACL, kind: u8) -> io::Result<Option<Entry>> {
    if list.is_null() {
        return Ok(None);
    }
    let mut size: ACL_SIZE_INFORMATION = unsafe { zeroed() };
    let counted = unsafe {
        GetAclInformation(
            list,
            (&raw mut size).cast(),
            size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    };
    if counted == 0 {
        return Err(last());
    }
    if size.AceCount != 1 {
        return Ok(None);
    }
    let mut entry: *mut c_void = null_mut();
    if unsafe { GetAce(list, 0, &mut entry) } == 0 {
        return Err(last());
    }
    let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
    if unsafe { (*entry).Header.AceType } != kind {
        return Ok(None);
    }
    Ok(Some(Entry {
        mask: unsafe { (*entry).Mask },
        holder: unsafe { (&raw mut (*entry).SidStart).cast() },
    }))
}

fn closed_or(code: u32) -> io::Error {
    if matches!(
        code,
        ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED
    ) {
        io::ErrorKind::BrokenPipe.into()
    } else {
        failed(code)
    }
}

fn signal() -> io::Result<OwnedHandle> {
    owned(unsafe { CreateEventW(null(), 1, 0, null()) })
}

fn moved(
    handle: &OwnedHandle,
    signal: &OwnedHandle,
    limit: u32,
    start: impl FnOnce(*mut OVERLAPPED) -> i32,
) -> io::Result<usize> {
    let mut pending: OVERLAPPED = unsafe { zeroed() };
    pending.hEvent = raw(signal);
    let mut expired = false;
    if start(&mut pending) == 0 {
        let code = unsafe { GetLastError() };
        if code != ERROR_IO_PENDING {
            return Err(closed_or(code));
        }
        if unsafe { WaitForSingleObject(raw(signal), limit) } != WAIT_OBJECT_0 {
            expired = true;
            unsafe { CancelIoEx(raw(handle), &pending) };
        }
    }
    let mut moved = 0u32;
    if unsafe { GetOverlappedResult(raw(handle), &pending, &mut moved, 1) } != 0 {
        return Ok(moved as usize);
    }
    match unsafe { GetLastError() } {
        ERROR_OPERATION_ABORTED if expired => Err(io::ErrorKind::TimedOut.into()),
        code => Err(closed_or(code)),
    }
}

pub struct Feed {
    handle: OwnedHandle,
    signal: Mutex<OwnedHandle>,
}

impl Feed {
    pub(crate) fn open() -> io::Result<(OwnedHandle, Self)> {
        let leaf = format!(
            "drover-feed-{}-{}",
            process::id(),
            FEEDS.fetch_add(1, Ordering::Relaxed)
        );
        let path = path(&leaf)?;
        let descriptor = Descriptor::written(&rules(&Identity::current()?))?;
        let rights = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        let handle = owned(unsafe {
            CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_OUTBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                FEED_BUFFER,
                0,
                0,
                &rights,
            )
        })?;
        let reader = owned(unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ,
                0,
                null(),
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                null_mut(),
            )
        })?;
        let feed = Self {
            handle,
            signal: Mutex::new(signal()?),
        };
        Ok((reader, feed))
    }

    fn send(&self, signal: &OwnedHandle, bytes: &[u8], limit: u32) -> io::Result<usize> {
        let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        let handle = raw(&self.handle);
        moved(&self.handle, signal, limit, |pending| unsafe {
            WriteFile(handle, bytes.as_ptr(), length, null_mut(), pending)
        })
    }

    pub fn write_without_waiting(&self, bytes: &[u8]) -> io::Result<usize> {
        let Ok(signal) = self.signal.try_lock() else {
            return Err(io::ErrorKind::WouldBlock.into());
        };
        match self.send(&signal, bytes, WITHOUT_WAITING) {
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                Err(io::ErrorKind::WouldBlock.into())
            }
            sent => sent,
        }
    }
}

impl Write for &Feed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let signal = locked(&self.signal);
        self.send(&signal, bytes, INFINITE)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct Pipe {
    handle: OwnedHandle,
    reading: Mutex<OwnedHandle>,
    writing: Mutex<OwnedHandle>,
    patience: AtomicU32,
    serving: bool,
}

impl Pipe {
    fn around(handle: OwnedHandle, serving: bool) -> io::Result<Self> {
        Ok(Self {
            handle,
            reading: Mutex::new(signal()?),
            writing: Mutex::new(signal()?),
            patience: AtomicU32::new(WITHOUT_LIMIT),
            serving,
        })
    }

    pub fn connect(leaf: &str) -> io::Result<Option<Self>> {
        let path = path(leaf)?;
        for _ in 0..BUSY_ATTEMPTS {
            let handle = unsafe {
                CreateFileW(
                    path.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                return Self::around(owned(handle)?, false).map(Some);
            }
            match unsafe { GetLastError() } {
                ERROR_FILE_NOT_FOUND => return Ok(None),
                ERROR_PIPE_BUSY => {
                    unsafe { WaitNamedPipeW(path.as_ptr(), BUSY_WAIT) };
                }
                code => return Err(failed(code)),
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    pub fn set_patience(&self, patience: Option<Duration>) {
        let limit = patience.map_or(WITHOUT_LIMIT, |patience| {
            u32::try_from(patience.as_millis())
                .unwrap_or(INFINITE - 1)
                .clamp(1, INFINITE - 1)
        });
        self.patience.store(limit, Ordering::Relaxed);
    }

    fn limit(&self) -> u32 {
        match self.patience.load(Ordering::Relaxed) {
            WITHOUT_LIMIT => INFINITE,
            limit => limit,
        }
    }

    fn transfer(
        &self,
        signal: &OwnedHandle,
        limit: u32,
        start: impl FnOnce(*mut OVERLAPPED) -> i32,
    ) -> io::Result<usize> {
        moved(&self.handle, signal, limit, start)
    }

    fn receive(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let signal = locked(&self.reading);
        let length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let handle = raw(&self.handle);
        let received = self.transfer(&signal, self.limit(), |pending| unsafe {
            ReadFile(handle, buffer.as_mut_ptr(), length, null_mut(), pending)
        });
        match received {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(0),
            received => received,
        }
    }

    fn send(&self, bytes: &[u8]) -> io::Result<usize> {
        let signal = locked(&self.writing);
        let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        let handle = raw(&self.handle);
        self.transfer(&signal, WRITE_LIMIT, |pending| unsafe {
            WriteFile(handle, bytes.as_ptr(), length, null_mut(), pending)
        })
    }

    fn await_client(&self) -> io::Result<()> {
        let handle = raw(&self.handle);
        let signal = locked(&self.reading);
        let mut already = false;
        let connected = self.transfer(&signal, INFINITE, |pending| {
            let connected = unsafe { ConnectNamedPipe(handle, pending) };
            already = connected == 0 && unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
            connected
        });
        if already {
            Ok(())
        } else {
            connected.map(drop)
        }
    }

    fn flush(&self) -> io::Result<()> {
        if unsafe { FlushFileBuffers(raw(&self.handle)) } == 0 {
            return Err(closed_or(unsafe { GetLastError() }));
        }
        Ok(())
    }

    fn cut_off_unless_flushed(&self, flushed: &Receiver<()>) {
        if flushed.recv_timeout(FLUSH_PATIENCE) == Err(RecvTimeoutError::Timeout) {
            unsafe { DisconnectNamedPipe(raw(&self.handle)) };
        }
    }

    pub fn finish(&self) -> io::Result<()> {
        if !self.serving {
            return self.flush();
        }
        let (done, flushed) = channel::<()>();
        thread::scope(|scope| {
            thread::Builder::new()
                .spawn_scoped(scope, move || self.cut_off_unless_flushed(&flushed))?;
            let outcome = self.flush();
            drop(done);
            outcome
        })
    }

    pub fn hang_up(&self) -> io::Result<()> {
        let flushed = self.finish();
        if self.serving && unsafe { DisconnectNamedPipe(raw(&self.handle)) } == 0 {
            return Err(closed_or(unsafe { GetLastError() }));
        }
        flushed
    }

    pub fn server(&self) -> io::Result<Identity> {
        let mut process = 0u32;
        if unsafe { GetNamedPipeServerProcessId(raw(&self.handle), &mut process) } == 0 {
            return Err(last());
        }
        Identity::of_process(process)
    }

    pub fn client(&self) -> io::Result<Identity> {
        if unsafe { ImpersonateNamedPipeClient(raw(&self.handle)) } == 0 {
            return Err(last());
        }
        let client = Identity::of_thread();
        if unsafe { RevertToSelf() } == 0 {
            process::abort();
        }
        client
    }

    fn held(&self) -> io::Result<Held> {
        let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
        let mut owner: PSID = null_mut();
        let mut granted: *mut ACL = null_mut();
        let mut labels: *mut ACL = null_mut();
        let code = unsafe {
            GetSecurityInfo(
                raw(&self.handle),
                SE_KERNEL_OBJECT,
                HELD,
                &mut owner,
                null_mut(),
                &mut granted,
                &mut labels,
                &mut descriptor,
            )
        };
        if code != 0 {
            return Err(failed(code));
        }
        Ok(Held {
            descriptor: Descriptor(descriptor),
            owner,
            granted,
            labels,
        })
    }

    pub fn reserved_for(&self, identity: &Identity) -> io::Result<bool> {
        let held = self.held()?;
        let expected = Sid::of(&identity.sid)?;
        let own = |sid: PSID| !sid.is_null() && unsafe { EqualSid(sid, expected.pointer()) } != 0;
        let owned = own(held.owner);
        let granted = only_entry(held.granted, ALLOWED)?.is_some_and(|entry| own(entry.holder));
        let labelled = only_entry(held.labels, LABELLED)?.is_some_and(|entry| {
            entry.mask & NO_WRITE_UP != 0 && level_of(entry.holder) >= identity.level
        });
        Ok(owned && granted && labelled)
    }

    pub fn rules(&self) -> io::Result<String> {
        let held = self.held()?;
        let mut text: *mut u16 = null_mut();
        let written = unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                held.descriptor.0,
                SDDL_REVISION_1,
                HELD,
                &mut text,
                null_mut(),
            )
        };
        if written == 0 {
            return Err(last());
        }
        let length = (0..)
            .take_while(|index| unsafe { *text.add(*index) } != 0)
            .count();
        let rules = String::from_utf16_lossy(unsafe { slice::from_raw_parts(text, length) });
        unsafe { LocalFree(text.cast()) };
        Ok(rules)
    }
}

impl Read for &Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.receive(buffer)
    }
}

impl Write for &Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.send(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct Listener {
    path: Vec<u16>,
    descriptor: Descriptor,
    waiting: Pipe,
}

impl Listener {
    fn instance(path: &[u16], descriptor: &Descriptor, first: bool) -> io::Result<Pipe> {
        let rights = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        let only = if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
        let handle = unsafe {
            CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | only,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                &rights,
            )
        };
        Pipe::around(owned(handle)?, true)
    }

    pub fn create(leaf: &str, identity: &Identity) -> io::Result<Option<Self>> {
        let path = path(leaf)?;
        let descriptor = Descriptor::written(&rules(identity))?;
        let waiting = match Self::instance(&path, &descriptor, true) {
            Ok(waiting) => waiting,
            Err(error) if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => {
                return Ok(None)
            }
            Err(error) => return Err(error),
        };
        if !waiting.reserved_for(identity)? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Some(Self {
            path,
            descriptor,
            waiting,
        }))
    }

    #[cfg(test)]
    fn unchecked(leaf: &str, rules: &str) -> io::Result<Self> {
        let path = path(leaf)?;
        let descriptor = Descriptor::written(rules)?;
        let waiting = Self::instance(&path, &descriptor, true)?;
        Ok(Self {
            path,
            descriptor,
            waiting,
        })
    }

    pub fn accept(&mut self) -> io::Result<Pipe> {
        if let Err(error) = self.waiting.await_client() {
            unsafe { DisconnectNamedPipe(raw(&self.waiting.handle)) };
            return Err(error);
        }
        let fresh = Self::instance(&self.path, &self.descriptor, false)?;
        Ok(replace(&mut self.waiting, fresh))
    }

    pub fn rules(&self) -> io::Result<String> {
        self.waiting.rules()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Level;

    fn leaf(word: &str) -> String {
        format!("drover-winsys-test-{}-{word}", process::id())
    }

    #[test]
    fn a_pipe_name_is_one_plain_word() {
        assert!(path("drover-engine-S-1-5-21-1-2-3-1001-high-2").is_ok());
        for refused in ["", r"a\b", "a/b", "a b", r"..\mailslot\a", &"a".repeat(201)] {
            assert!(path(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn the_pipe_is_reserved_for_its_user_and_level() {
        let own = Identity::current().unwrap();
        let leaf = leaf("rules");
        let listener = Listener::create(&leaf, &own).unwrap().unwrap();
        let rules = listener.rules().unwrap();
        assert!(rules.contains("D:P"), "{rules}");
        assert_eq!(rules.matches("(A;").count(), 1, "{rules}");
        assert!(
            !rules.contains("(A;;FA;;;WD)") && !rules.contains(";;;AN)"),
            "{rules}"
        );
        let label = format!("(ML;;NWNR;;;{})", own.level.label());
        assert!(rules.contains(&label), "{rules}");
        assert!(listener.waiting.reserved_for(&own).unwrap());
        let other = Identity {
            sid: "S-1-5-21-1-2-3-1001".to_string(),
            level: own.level,
        };
        assert!(!listener.waiting.reserved_for(&other).unwrap());
        assert!(Listener::create(&leaf, &own).unwrap().is_none());
    }

    #[test]
    fn a_pipe_with_other_rules_is_not_taken_for_the_engine() {
        let own = Identity::current().unwrap();
        let sid = &own.sid;
        let label = own.level.label();
        assert!(
            own.level >= Level::High,
            "this test gives a pipe to the administrators group: it needs an elevated run"
        );
        let foreign = [
            format!("O:{sid}D:P(A;;GA;;;{sid})(A;;GA;;;WD)S:(ML;;NWNR;;;{label})"),
            format!("O:{sid}D:P(A;;GA;;;WD)S:(ML;;NWNR;;;{label})"),
            format!("O:{sid}D:P(A;;GA;;;{sid})"),
            format!("O:{sid}D:P(A;;GA;;;{sid})S:(ML;;NR;;;{label})"),
            format!("O:BAD:P(A;;GA;;;{sid})S:(ML;;NWNR;;;{label})"),
            format!("O:{sid}D:P(A;;GA;;;{sid})S:(ML;;NWNR;;;LW)"),
        ];
        for (index, rules) in foreign.iter().enumerate() {
            let leaf = leaf(&format!("foreign-{index}"));
            let listener = Listener::unchecked(&leaf, rules)
                .unwrap_or_else(|error| panic!("no pipe with the rules {rules}: {error}"));
            assert!(!listener.waiting.reserved_for(&own).unwrap(), "{rules}");
            let client = Pipe::connect(&leaf).unwrap().unwrap();
            assert!(!client.reserved_for(&own).unwrap(), "{rules}");
        }
        let leaf = leaf("genuine");
        let _listener = Listener::create(&leaf, &own).unwrap().unwrap();
        let client = Pipe::connect(&leaf).unwrap().unwrap();
        assert!(client.reserved_for(&own).unwrap());
    }

    #[test]
    fn both_ends_know_each_other_and_talk_both_ways_at_once() {
        let own = Identity::current().unwrap();
        let leaf = leaf("talk");
        assert!(Pipe::connect(&leaf).unwrap().is_none());
        let mut listener = Listener::create(&leaf, &own).unwrap().unwrap();
        let calling = thread::spawn({
            let leaf = leaf.clone();
            move || {
                let client = Pipe::connect(&leaf).unwrap().unwrap();
                let server = client.server().unwrap();
                (&client).write_all(b"hello").unwrap();
                let later = Pipe::connect(&leaf).unwrap().unwrap();
                (client, later, server)
            }
        });
        let served = listener.accept().unwrap();
        let mut first = [0u8; 5];
        (&served).read_exact(&mut first).unwrap();
        assert_eq!(&first, b"hello");
        assert_eq!(served.client().unwrap(), own);
        let (client, later, server) = calling.join().unwrap();
        assert!(own.trusts(&server));
        thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                let mut reply = [0u8; 4];
                (&client).read_exact(&mut reply).unwrap();
                reply
            });
            thread::sleep(Duration::from_millis(200));
            (&client).write_all(b"more").unwrap();
            let mut more = [0u8; 4];
            (&served).read_exact(&mut more).unwrap();
            assert_eq!(&more, b"more");
            (&served).write_all(b"back").unwrap();
            assert_eq!(&waiting.join().unwrap(), b"back");
        });
        served.set_patience(Some(Duration::from_millis(100)));
        let silent = (&served).read(&mut [0u8; 8]).unwrap_err();
        assert_eq!(silent.kind(), io::ErrorKind::TimedOut);
        (&served).write_all(b"last").unwrap();
        let mut last_words = [0u8; 4];
        (&client).read_exact(&mut last_words).unwrap();
        assert_eq!(&last_words, b"last");
        served.hang_up().unwrap();
        assert_eq!((&client).read(&mut [0u8; 8]).unwrap(), 0);
        let unread = listener.accept().unwrap();
        let flood = vec![0u8; 4 * BUFFER as usize];
        let started = std::time::Instant::now();
        let stuck = (&unread).write_all(&flood).unwrap_err();
        assert_eq!(stuck.kind(), io::ErrorKind::TimedOut);
        let _ = unread.hang_up();
        assert!(started.elapsed() < Duration::from_secs(60));
        assert!((&client).write_all(b"late").is_err());
        drop(later);
    }
}
