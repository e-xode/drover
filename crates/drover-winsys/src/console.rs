use crate::handle::{last, owned, raw, wide};
use crate::pipe::Feed;
use std::ffi::{c_void, OsString};
use std::fs::File;
use std::io;
use std::mem::{size_of, transmute, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, ResumeThread, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

const MEMBERS_MAX: usize = 1024;
const ENDED: u32 = 1;
const RESUME_FAILED: u32 = u32::MAX;

type Entry = unsafe extern "system" fn() -> isize;
type Create = unsafe extern "system" fn(COORD, HANDLE, HANDLE, u32, *mut HPCON) -> i32;
type Resize = unsafe extern "system" fn(HPCON, COORD) -> i32;
type Close = unsafe extern "system" fn(HPCON);

const CREATE: &[u8] = b"ConptyCreatePseudoConsole\0";
const RESIZE: &[u8] = b"ConptyResizePseudoConsole\0";
const CLOSE: &[u8] = b"ConptyClosePseudoConsole\0";

#[derive(Clone, Copy)]
pub struct Host {
    create: Create,
    resize: Resize,
    close: Close,
}

impl Host {
    pub fn load(library: &Path) -> io::Result<Self> {
        if !library.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = wide(library)?;
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return Err(last());
        }
        let entry = |name: &[u8]| unsafe { GetProcAddress(module, name.as_ptr()) }.ok_or_else(last);
        Ok(Self {
            create: unsafe { transmute::<Entry, Create>(entry(CREATE)?) },
            resize: unsafe { transmute::<Entry, Resize>(entry(RESIZE)?) },
            close: unsafe { transmute::<Entry, Close>(entry(CLOSE)?) },
        })
    }
}

pub struct Console {
    handle: HPCON,
    host: Option<Host>,
}

impl Console {
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let size = extent(cols, rows);
        let code = match self.host {
            Some(host) => unsafe { (host.resize)(self.handle, size) },
            None => unsafe { ResizePseudoConsole(self.handle, size) },
        };
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code))
        }
    }

    pub fn packaged(&self) -> bool {
        self.host.is_some()
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        match self.host {
            Some(host) => unsafe { (host.close)(self.handle) },
            None => unsafe { ClosePseudoConsole(self.handle) },
        }
    }
}

pub struct Shell {
    process: OwnedHandle,
    job: OwnedHandle,
    pub id: u32,
}

impl Shell {
    pub fn wait(&self, limit: Option<Duration>) -> bool {
        let limit = limit.map_or(INFINITE, |limit| {
            u32::try_from(limit.as_millis()).unwrap_or(INFINITE - 1)
        });
        unsafe { WaitForSingleObject(raw(&self.process), limit) == WAIT_OBJECT_0 }
    }

    pub fn exit_code(&self) -> io::Result<u32> {
        let mut code = 0;
        if unsafe { GetExitCodeProcess(raw(&self.process), &mut code) } == 0 {
            return Err(last());
        }
        Ok(code)
    }

    pub fn members(&self) -> io::Result<Vec<u32>> {
        members_of(&self.job)
    }

    pub fn end(&self) -> io::Result<()> {
        if unsafe { TerminateJobObject(raw(&self.job), ENDED) } == 0 {
            return Err(last());
        }
        Ok(())
    }
}

fn members_of(job: &OwnedHandle) -> io::Result<Vec<u32>> {
    let mut storage = vec![0usize; MEMBERS_MAX + 2];
    let list = storage
        .as_mut_ptr()
        .cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
    let read = unsafe {
        QueryInformationJobObject(
            raw(job),
            JobObjectBasicProcessIdList,
            list.cast(),
            (storage.len() * size_of::<usize>()) as u32,
            null_mut(),
        )
    };
    let listed = unsafe { (*list).NumberOfProcessIdsInList } as usize;
    if read == 0 && listed == 0 {
        return Err(last());
    }
    let first = unsafe { (&raw const (*list).ProcessIdList).cast::<usize>() };
    let members = (0..listed.min(MEMBERS_MAX)).map(|index| unsafe { *first.add(index) });
    Ok(members.map(|member| member as u32).collect())
}

pub struct Terminal {
    pub console: Console,
    pub shell: Shell,
    pub input: Feed,
    pub output: File,
}

fn extent(cols: u16, rows: u16) -> COORD {
    COORD {
        X: i16::try_from(cols).unwrap_or(i16::MAX),
        Y: i16::try_from(rows).unwrap_or(i16::MAX),
    }
}

fn channel() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write): (HANDLE, HANDLE) = (null_mut(), null_mut());
    if unsafe { CreatePipe(&mut read, &mut write, null(), 0) } == 0 {
        return Err(last());
    }
    Ok((owned(read)?, owned(write)?))
}

fn console(cols: u16, rows: u16, host: Option<Host>) -> io::Result<(Console, Feed, File)> {
    let (input_read, input_write) = Feed::open()?;
    let (output_read, output_write) = channel()?;
    let mut handle: HPCON = 0;
    let (size, input, output) = (extent(cols, rows), raw(&input_read), raw(&output_write));
    let code = match host {
        Some(host) => unsafe { (host.create)(size, input, output, 0, &mut handle) },
        None => unsafe { CreatePseudoConsole(size, input, output, 0, &mut handle) },
    };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code));
    }
    Ok((
        Console { handle, host },
        input_write,
        File::from(output_read),
    ))
}

fn job(beside_the_end: u32) -> io::Result<OwnedHandle> {
    let job = owned(unsafe { CreateJobObjectW(null(), null()) })?;
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | beside_the_end;
    let limited = unsafe {
        SetInformationJobObject(
            raw(&job),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if limited == 0 {
        return Err(last());
    }
    Ok(job)
}

pub struct Job(OwnedHandle);

impl Job {
    pub fn around(process: BorrowedHandle<'_>) -> io::Result<Self> {
        Self::holding(process, 0)
    }

    pub(crate) fn letting_go(process: BorrowedHandle<'_>) -> io::Result<Self> {
        Self::holding(process, JOB_OBJECT_LIMIT_BREAKAWAY_OK)
    }

    fn holding(process: BorrowedHandle<'_>, beside_the_end: u32) -> io::Result<Self> {
        let job = job(beside_the_end)?;
        if unsafe { AssignProcessToJobObject(raw(&job), process.as_raw_handle()) } == 0 {
            return Err(last());
        }
        Ok(Self(job))
    }

    pub fn members(&self) -> io::Result<Vec<u32>> {
        members_of(&self.0)
    }
}

fn block(environment: &[(OsString, OsString)]) -> io::Result<Vec<u16>> {
    let mut block = Vec::new();
    for (name, value) in environment {
        let entry: Vec<u16> = name
            .encode_wide()
            .chain(Some(u16::from(b'=')))
            .chain(value.encode_wide())
            .collect();
        if entry.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        block.extend(entry);
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

pub(crate) struct Attributes {
    storage: Vec<usize>,
}

impl Attributes {
    pub(crate) fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_mut_ptr().cast()
    }

    pub(crate) fn holding(attribute: u32, value: *const c_void, size: usize) -> io::Result<Self> {
        let mut bytes = 0usize;
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes) };
        if bytes == 0 {
            return Err(last());
        }
        let mut attributes = Self {
            storage: vec![0usize; bytes.div_ceil(size_of::<usize>())],
        };
        if unsafe { InitializeProcThreadAttributeList(attributes.list(), 1, 0, &mut bytes) } == 0 {
            let error = last();
            attributes.storage.clear();
            return Err(error);
        }
        let attached = unsafe {
            UpdateProcThreadAttribute(
                attributes.list(),
                0,
                attribute as usize,
                value,
                size,
                null_mut(),
                null(),
            )
        };
        if attached == 0 {
            return Err(last());
        }
        Ok(attributes)
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        if !self.storage.is_empty() {
            unsafe { DeleteProcThreadAttributeList(self.list()) };
        }
    }
}

fn start(
    console: &Console,
    command: &str,
    directory: &Path,
    environment: &[(OsString, OsString)],
) -> io::Result<Shell> {
    let job = job(0)?;
    let mut attributes = Attributes::holding(
        PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
        console.handle as *const c_void,
        size_of::<HPCON>(),
    )?;
    let mut line = wide(command)?;
    let directory = wide(directory)?;
    let environment = block(environment)?;
    let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    startup.lpAttributeList = attributes.list();
    let mut started: PROCESS_INFORMATION = unsafe { zeroed() };
    let created = unsafe {
        CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
            environment.as_ptr().cast(),
            directory.as_ptr(),
            &startup.StartupInfo,
            &mut started,
        )
    };
    if created == 0 {
        return Err(last());
    }
    let process = owned(started.hProcess)?;
    let thread = owned(started.hThread)?;
    let kept = unsafe { AssignProcessToJobObject(raw(&job), raw(&process)) } != 0;
    let resumed = kept && unsafe { ResumeThread(raw(&thread)) } != RESUME_FAILED;
    if !resumed {
        let error = last();
        unsafe { TerminateProcess(raw(&process), ENDED) };
        return Err(error);
    }
    Ok(Shell {
        process,
        job,
        id: started.dwProcessId,
    })
}

pub fn open(
    command: &str,
    directory: &Path,
    environment: &[(OsString, OsString)],
    cols: u16,
    rows: u16,
    host: Option<Host>,
) -> io::Result<Terminal> {
    let (console, input, output) = console(cols, rows, host)?;
    let shell = start(&console, command, directory, environment)?;
    Ok(Terminal {
        console,
        shell,
        input,
        output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::io::{Read, Write};
    use std::thread;
    use std::time::Instant;

    fn seen(output: &mut File, wanted: &str) -> String {
        let mut text = String::new();
        let mut buffer = [0u8; 4096];
        let deadline = Instant::now() + Duration::from_secs(60);
        while !text.contains(wanted) && Instant::now() < deadline {
            match output.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => text.push_str(&String::from_utf8_lossy(&buffer[..read])),
            }
        }
        text
    }

    #[test]
    fn what_a_program_starts_ends_with_the_job_around_it() {
        use std::os::windows::io::AsHandle;
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/c", "ping -n 2 127.0.0.1 >nul & ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let job = Job::around(child.as_handle()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.members().unwrap().len() < 2 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
        assert!(job.members().unwrap().len() >= 2);
        let started = Instant::now();
        drop(job);
        child.wait().unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn an_environment_block_ends_each_entry_and_itself() {
        let entries = [(OsString::from("A"), OsString::from("1"))];
        let expected: Vec<u16> = "A=1\0\0".encode_utf16().collect();
        assert_eq!(block(&entries).unwrap(), expected);
        assert_eq!(block(&[]).unwrap(), vec![0, 0]);
        let broken = [(OsString::from("A"), OsString::from("1\u{0}B=2"))];
        assert!(block(&broken).is_err());
    }

    fn filled(feed: Feed) -> (Feed, usize) {
        let line = [b'x'; 1000];
        let mut held = 0;
        loop {
            match feed.write_without_waiting(&line) {
                Ok(written) if written == line.len() => held += written,
                Ok(written) => return (feed, held + written),
                Err(error) => {
                    assert_eq!(error.kind(), io::ErrorKind::WouldBlock, "{error}");
                    return (feed, held);
                }
            }
        }
    }

    #[test]
    fn a_write_that_does_not_wait_returns_when_the_input_is_full() {
        let (read, feed) = Feed::open().unwrap();
        let mut read = File::from(read);
        let (sender, done) = std::sync::mpsc::channel();
        thread::spawn(move || sender.send(filled(feed)));
        let (feed, held) = done.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(held >= 1000, "{held}");
        assert_eq!(
            feed.write_without_waiting(&[b'x'; 1000])
                .map_err(|error| error.kind()),
            Err(io::ErrorKind::WouldBlock)
        );
        let mut taken = vec![0u8; held];
        read.read_exact(&mut taken).unwrap();
        (&feed).write_all(b"after").unwrap();
        while !taken.ends_with(b"after") {
            let mut more = [0u8; 1];
            read.read_exact(&mut more).unwrap();
            taken.extend_from_slice(&more);
        }
        let begun = taken.len() - held - b"after".len();
        println!("NOTE|input|bytes held|{held}|bytes of refused writes that went in|{begun}");
        assert!(begun < 2000, "{begun}");
        assert!(taken[..held + begun].iter().all(|byte| *byte == b'x'));
    }

    #[test]
    fn a_library_is_loaded_by_its_whole_path_only() {
        assert!(Host::load(Path::new("conpty.dll")).is_err());
        assert!(Host::load(Path::new("kernel32.dll")).is_err());
        let nowhere = env::temp_dir().join("drover-missing").join("conpty.dll");
        assert!(Host::load(&nowhere).is_err());
        let system = env::var_os("SystemRoot").unwrap();
        let other = Path::new(&system).join("System32").join("kernel32.dll");
        assert!(Host::load(&other).is_err());
    }

    #[test]
    fn a_shell_runs_in_a_console_and_its_job_ends_it() {
        let system = env::var_os("SystemRoot").unwrap();
        let command = format!(
            "\"{}\"",
            Path::new(&system)
                .join("System32")
                .join("cmd.exe")
                .display()
        );
        let environment: Vec<(OsString, OsString)> = env::vars_os().collect();
        let place = env::temp_dir();
        let mut terminal = open(&command, &place, &environment, 100, 30, None).unwrap();
        assert_eq!(terminal.shell.members().unwrap(), vec![terminal.shell.id]);
        (&terminal.input).write_all(b"set /a 700000+42\r").unwrap();
        let text = seen(&mut terminal.output, "700042");
        assert!(text.contains("700042"), "{text:?}");
        terminal.console.resize(120, 40).unwrap();
        assert!(!terminal.shell.wait(Some(Duration::from_millis(50))));
        terminal.shell.end().unwrap();
        assert!(terminal.shell.wait(Some(Duration::from_secs(20))));
        assert_eq!(terminal.shell.exit_code().unwrap(), ENDED);
        let Terminal {
            console,
            mut output,
            ..
        } = terminal;
        let closing = thread::spawn(move || drop(console));
        let mut rest = Vec::new();
        output.read_to_end(&mut rest).unwrap_or_default();
        closing.join().unwrap();
    }
}
