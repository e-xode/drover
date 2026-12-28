use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::{size_of, zeroed, ManuallyDrop};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    FlushFileBuffers, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, GetConsoleMode, ReadConsoleInputW, SetConsoleMode,
    COORD, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, HPCON, INPUT_RECORD,
    KEY_EVENT,
};
use windows_sys::Win32::System::JobObjects::{
    IsProcessInJob, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, CreatePipe, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP,
    CREATE_UNICODE_ENVIRONMENT, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
};

pub const END: &str = "//end";

pub type Chunks = Receiver<(Instant, Vec<u8>)>;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn last() -> io::Error {
    io::Error::last_os_error()
}

fn borrowed(handle: HANDLE) -> ManuallyDrop<File> {
    ManuallyDrop::new(unsafe { File::from_raw_handle(handle) })
}

pub fn raw_stdin() -> ManuallyDrop<File> {
    borrowed(io::stdin().as_raw_handle() as HANDLE)
}

pub fn raw_stdout() -> ManuallyDrop<File> {
    borrowed(io::stdout().as_raw_handle() as HANDLE)
}

pub struct Console {
    handle: HPCON,
    process: isize,
    pub input: File,
    pub pid: u32,
}

impl Console {
    pub fn open(command: &str, columns: i16, rows: i16) -> io::Result<(Console, Chunks)> {
        unsafe {
            let mut input_read: HANDLE = null_mut();
            let mut input_write: HANDLE = null_mut();
            let mut output_read: HANDLE = null_mut();
            let mut output_write: HANDLE = null_mut();
            if CreatePipe(&mut input_read, &mut input_write, null(), 0) == 0 {
                return Err(last());
            }
            if CreatePipe(&mut output_read, &mut output_write, null(), 0) == 0 {
                return Err(last());
            }
            let mut handle: HPCON = 0;
            let size = COORD {
                X: columns,
                Y: rows,
            };
            let created = CreatePseudoConsole(size, input_read, output_write, 0, &mut handle);
            CloseHandle(input_read);
            CloseHandle(output_write);
            let input = File::from_raw_handle(input_write);
            let mut output = File::from_raw_handle(output_read);
            if created != 0 {
                return Err(io::Error::from_raw_os_error(created));
            }

            let mut bytes = 0usize;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
            let mut storage = vec![0u8; bytes];
            let list = storage.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            if InitializeProcThreadAttributeList(list, 1, 0, &mut bytes) == 0 {
                let error = last();
                ClosePseudoConsole(handle);
                return Err(error);
            }
            let attached = UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                handle as *const c_void,
                size_of::<HPCON>(),
                null_mut(),
                null(),
            );
            let mut startup: STARTUPINFOEXW = zeroed();
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
            startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
            startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
            startup.lpAttributeList = list;
            let mut information: PROCESS_INFORMATION = zeroed();
            let mut line = wide(command);
            let started = attached != 0
                && CreateProcessW(
                    null(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                    null(),
                    null(),
                    &startup.StartupInfo,
                    &mut information,
                ) != 0;
            let error = last();
            DeleteProcThreadAttributeList(list);
            if !started {
                ClosePseudoConsole(handle);
                return Err(error);
            }
            CloseHandle(information.hThread);

            let (sender, chunks) = channel();
            thread::spawn(move || {
                let mut buffer = vec![0u8; 65536];
                while let Ok(count) = output.read(&mut buffer) {
                    if count == 0
                        || sender
                            .send((Instant::now(), buffer[..count].to_vec()))
                            .is_err()
                    {
                        break;
                    }
                }
            });
            let console = Console {
                handle,
                process: information.hProcess as isize,
                input,
                pid: information.dwProcessId,
            };
            Ok((console, chunks))
        }
    }

    pub fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process as HANDLE, 0) == WAIT_TIMEOUT }
    }

    pub fn wait(&self, limit: Duration) -> bool {
        unsafe {
            WaitForSingleObject(self.process as HANDLE, limit.as_millis() as u32) == WAIT_OBJECT_0
        }
    }

    pub fn kill(&self) {
        unsafe {
            TerminateProcess(self.process as HANDLE, 1);
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        unsafe {
            ClosePseudoConsole(self.handle);
            CloseHandle(self.process as HANDLE);
        }
    }
}

pub fn answer_device_attributes(seen: &[u8], scanned: &mut usize, input: &mut File) -> bool {
    let mut asked = false;
    for index in scanned.saturating_sub(3)..seen.len() {
        let rest = &seen[index..];
        let length = if rest.starts_with(b"\x1b[c") {
            3
        } else if rest.starts_with(b"\x1b[0c") {
            4
        } else {
            continue;
        };
        if index + length > *scanned {
            asked = true;
            if let Err(error) = input.write_all(b"\x1b[?61c") {
                eprintln!("device attributes answer not written: {error}");
            }
        }
    }
    *scanned = seen.len();
    asked
}

pub fn spawn_detached(command: &str, breakaway: bool, inherit: bool) -> io::Result<u32> {
    unsafe {
        let mut startup: STARTUPINFOW = zeroed();
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        let mut information: PROCESS_INFORMATION = zeroed();
        let mut line = wide(command);
        let mut flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT;
        if breakaway {
            flags |= CREATE_BREAKAWAY_FROM_JOB;
        }
        let created = CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            i32::from(inherit),
            flags,
            null(),
            null(),
            &startup,
            &mut information,
        );
        if created == 0 {
            return Err(last());
        }
        CloseHandle(information.hThread);
        CloseHandle(information.hProcess);
        Ok(information.dwProcessId)
    }
}

pub fn job_report() -> String {
    unsafe {
        let mut inside = 0;
        if IsProcessInJob(GetCurrentProcess(), null_mut(), &mut inside) == 0 {
            return format!("in_job=unknown({})", last());
        }
        if inside == 0 {
            return "in_job=false".to_string();
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        let read = QueryInformationJobObject(
            null_mut(),
            JobObjectExtendedLimitInformation,
            &mut limits as *mut _ as *mut c_void,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            null_mut(),
        );
        if read == 0 {
            return format!("in_job=true limits=unreadable({})", last());
        }
        let flags = limits.BasicLimitInformation.LimitFlags;
        format!(
            "in_job=true limit_flags={flags:#x} kill_on_job_close={} breakaway_ok={} silent_breakaway_ok={}",
            flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE != 0,
            flags & JOB_OBJECT_LIMIT_BREAKAWAY_OK != 0,
            flags & JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK != 0
        )
    }
}

fn pipe_path(name: &str) -> String {
    format!(r"\\.\pipe\drover-proof-{name}")
}

pub struct PipeServer {
    handle: isize,
}

impl PipeServer {
    pub fn create(name: &str) -> io::Result<PipeServer> {
        let path = wide(&pipe_path(name));
        let handle = unsafe {
            CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                65536,
                65536,
                0,
                null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(last());
        }
        Ok(PipeServer {
            handle: handle as isize,
        })
    }

    pub fn serve_one(&self, answer: &mut dyn FnMut(&str) -> String) -> io::Result<()> {
        let handle = self.handle as HANDLE;
        unsafe {
            if ConnectNamedPipe(handle, null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
                let error = last();
                DisconnectNamedPipe(handle);
                return Err(error);
            }
        }
        let mut pipe = borrowed(handle);
        let mut request = Vec::new();
        let mut byte = [0u8; 1];
        while let Ok(1) = pipe.read(&mut byte) {
            if byte[0] == b'\n' {
                break;
            }
            request.push(byte[0]);
        }
        let reply = answer(String::from_utf8_lossy(&request).trim());
        let sent = pipe.write_all(format!("{reply}\n{END}\n").as_bytes());
        unsafe {
            FlushFileBuffers(handle);
            DisconnectNamedPipe(handle);
        }
        sent
    }
}

pub fn pipe_ask(name: &str, request: &str, patience: Duration) -> io::Result<Option<String>> {
    let started = Instant::now();
    let mut pipe = loop {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_path(name))
        {
            Ok(pipe) => break pipe,
            Err(error) => {
                let busy = error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32);
                let missing = error.kind() == io::ErrorKind::NotFound;
                if !busy && !missing {
                    return Err(error);
                }
                if started.elapsed() > patience + Duration::from_secs(if busy { 10 } else { 0 }) {
                    return if missing { Ok(None) } else { Err(error) };
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    };
    pipe.write_all(format!("{request}\n").as_bytes())?;
    let mut reply = Vec::new();
    let mut buffer = [0u8; 4096];
    let marker = format!("\n{END}\n");
    while !reply.ends_with(marker.as_bytes()) {
        match pipe.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => reply.extend_from_slice(&buffer[..count]),
        }
    }
    let text = String::from_utf8_lossy(&reply);
    Ok(Some(
        text.trim_end().trim_end_matches(END).trim_end().to_string(),
    ))
}

pub fn prepare_console() -> io::Result<()> {
    unsafe {
        let input = io::stdin().as_raw_handle() as HANDLE;
        let output = io::stdout().as_raw_handle() as HANDLE;
        if SetConsoleMode(input, ENABLE_VIRTUAL_TERMINAL_INPUT) == 0 {
            return Err(last());
        }
        let mut mode = 0;
        if GetConsoleMode(output, &mut mode) == 0 {
            return Err(last());
        }
        if SetConsoleMode(output, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) == 0 {
            return Err(last());
        }
    }
    Ok(())
}

pub fn read_console_records() -> io::Result<Vec<u8>> {
    let mut records: [INPUT_RECORD; 64] = unsafe { zeroed() };
    let mut count = 0;
    let handle = io::stdin().as_raw_handle() as HANDLE;
    if unsafe { ReadConsoleInputW(handle, records.as_mut_ptr(), 64, &mut count) } == 0 {
        return Err(last());
    }
    let mut units = Vec::new();
    for record in &records[..count as usize] {
        if u32::from(record.EventType) == KEY_EVENT {
            let key = unsafe { record.Event.KeyEvent };
            let unit = unsafe { key.uChar.UnicodeChar };
            if key.bKeyDown != 0 && unit != 0 {
                units.push(unit);
            }
        }
    }
    Ok(String::from_utf16_lossy(&units).into_bytes())
}
