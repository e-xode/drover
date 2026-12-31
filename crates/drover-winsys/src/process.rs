use crate::handle::{last, owned, raw, wide};
use crate::identity::Identity;
use std::ffi::{c_void, OsString};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    IsProcessInJob, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcess, GetProcessTimes, IsWow64Process, OpenProcess,
    QueryFullProcessImageNameW, CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP,
    CREATE_UNICODE_ENVIRONMENT, DETACHED_PROCESS, PROCESS_BASIC_INFORMATION, PROCESS_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_READ, STARTUPINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

const IMAGE_MAX: usize = 32 * 1024;
const PARAMETERS_AT: usize = 0x20;
const FOLDER_LENGTH_AT: usize = 0x38;
const FOLDER_TEXT_AT: usize = 0x40;
const FOLDER_BYTES_MAX: usize = 2 * IMAGE_MAX;
const ROOT_UNITS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confinement {
    Free,
    Escapable,
    Fatal,
}

fn confinement_of(flags: u32) -> Confinement {
    let has = |flag: u32| flags & flag != 0;
    if has(JOB_OBJECT_LIMIT_BREAKAWAY_OK) {
        Confinement::Escapable
    } else if has(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE) && !has(JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK)
    {
        Confinement::Fatal
    } else {
        Confinement::Free
    }
}

pub fn confinement() -> io::Result<Confinement> {
    let mut inside = 0;
    if unsafe { IsProcessInJob(GetCurrentProcess(), null_mut(), &mut inside) } == 0 {
        return Err(last());
    }
    if inside == 0 {
        return Ok(Confinement::Free);
    }
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    let read = unsafe {
        QueryInformationJobObject(
            null_mut(),
            JobObjectExtendedLimitInformation,
            (&raw mut limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            null_mut(),
        )
    };
    if read == 0 {
        return Err(last());
    }
    Ok(confinement_of(limits.BasicLimitInformation.LimitFlags))
}

pub fn start_detached(command: &str, directory: &Path, breakaway: bool) -> io::Result<u32> {
    let mut line = wide(command)?;
    let directory = wide(directory)?;
    let mut startup: STARTUPINFOW = unsafe { zeroed() };
    startup.cb = size_of::<STARTUPINFOW>() as u32;
    let mut started: PROCESS_INFORMATION = unsafe { zeroed() };
    let mut flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT;
    if breakaway {
        flags |= CREATE_BREAKAWAY_FROM_JOB;
    }
    let created = unsafe {
        CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            flags,
            null(),
            directory.as_ptr(),
            &startup,
            &mut started,
        )
    };
    if created == 0 {
        return Err(last());
    }
    drop(owned(started.hThread)?);
    drop(owned(started.hProcess)?);
    Ok(started.dwProcessId)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub id: u32,
    pub parent: u32,
    pub program: String,
}

fn described(entry: &PROCESSENTRY32W) -> Process {
    let length = entry
        .szExeFile
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(entry.szExeFile.len());
    Process {
        id: entry.th32ProcessID,
        parent: entry.th32ParentProcessID,
        program: String::from_utf16_lossy(&entry.szExeFile[..length]),
    }
}

pub fn processes() -> io::Result<Vec<Process>> {
    let snapshot = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })?;
    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut listed = Vec::new();
    let mut more = unsafe { Process32FirstW(raw(&snapshot), &mut entry) };
    while more != 0 {
        listed.push(described(&entry));
        more = unsafe { Process32NextW(raw(&snapshot), &mut entry) };
    }
    Ok(listed)
}

fn started_at(process: u32) -> Option<u64> {
    let handle =
        owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) }).ok()?;
    let mut times: [FILETIME; 4] = unsafe { zeroed() };
    let [created, exited, kernel, user] = &mut times;
    let read = unsafe { GetProcessTimes(raw(&handle), created, exited, kernel, user) };
    (read != 0).then(|| u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

pub fn latest_started(processes: impl IntoIterator<Item = u32>) -> Option<u32> {
    processes
        .into_iter()
        .filter_map(|process| Some((started_at(process)?, process)))
        .max()
        .map(|(_, process)| process)
}

pub fn image_of(process: u32) -> io::Result<PathBuf> {
    let handle = owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) })?;
    let mut name = vec![0u16; IMAGE_MAX];
    let mut length = IMAGE_MAX as u32;
    let read = unsafe {
        QueryFullProcessImageNameW(
            raw(&handle),
            PROCESS_NAME_WIN32,
            name.as_mut_ptr(),
            &mut length,
        )
    };
    if read == 0 {
        return Err(last());
    }
    name.truncate(length as usize);
    Ok(PathBuf::from(OsString::from_wide(&name)))
}

fn copied(process: &OwnedHandle, address: usize, buffer: &mut [u8]) -> Option<()> {
    if address == 0 {
        return None;
    }
    let mut read = 0;
    let done = unsafe {
        ReadProcessMemory(
            raw(process),
            address as *const c_void,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut read,
        )
    };
    (done != 0 && read == buffer.len()).then_some(())
}

fn value_at<const N: usize>(process: &OwnedHandle, base: usize, offset: usize) -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    copied(process, base.checked_add(offset)?, &mut bytes)?;
    Some(bytes)
}

fn address_at(process: &OwnedHandle, base: usize, offset: usize) -> Option<usize> {
    value_at(process, base, offset).map(usize::from_ne_bytes)
}

fn readable(process: u32) -> Option<OwnedHandle> {
    let access = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ;
    let handle = owned(unsafe { OpenProcess(access, 0, process) }).ok()?;
    let mut emulated = 0;
    let asked = unsafe { IsWow64Process(raw(&handle), &mut emulated) };
    (size_of::<usize>() == 8 && asked != 0 && emulated == 0).then_some(handle)
}

fn environment_block_of(process: &OwnedHandle) -> Option<usize> {
    let mut basic: PROCESS_BASIC_INFORMATION = unsafe { zeroed() };
    let status = unsafe {
        NtQueryInformationProcess(
            raw(process),
            ProcessBasicInformation,
            (&raw mut basic).cast(),
            size_of::<PROCESS_BASIC_INFORMATION>() as u32,
            null_mut(),
        )
    };
    (status >= 0).then_some(basic.PebBaseAddress as usize)
}

fn without_the_last_separator(units: &[u16]) -> &[u16] {
    match units.split_last() {
        Some((last, rest)) if *last == u16::from(b'\\') && units.len() > ROOT_UNITS => rest,
        _ => units,
    }
}

fn folder_text(process: &OwnedHandle, parameters: usize) -> Option<Vec<u8>> {
    let length = value_at(process, parameters, FOLDER_LENGTH_AT).map(u16::from_ne_bytes)?;
    let text = address_at(process, parameters, FOLDER_TEXT_AT)?;
    let length = usize::from(length);
    if length == 0 || length > FOLDER_BYTES_MAX || !length.is_multiple_of(2) {
        return None;
    }
    let mut bytes = vec![0u8; length];
    copied(process, text, &mut bytes)?;
    Some(bytes)
}

fn unchanged<T: PartialEq>(mut read: impl FnMut() -> Option<T>) -> Option<T> {
    let first = read()?;
    (read()? == first).then_some(first)
}

pub fn folder_of(
    process: u32,
    trusted: impl FnOnce(io::Result<Identity>) -> bool,
) -> Option<PathBuf> {
    let handle = readable(process)?;
    if !trusted(Identity::of_handle(&handle)) {
        return None;
    }
    let block = environment_block_of(&handle)?;
    let parameters = address_at(&handle, block, PARAMETERS_AT)?;
    let bytes = unchanged(|| folder_text(&handle, parameters))?;
    let units: Vec<u16> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_ne_bytes(*pair))
        .collect();
    (!units.contains(&0))
        .then(|| PathBuf::from(OsString::from_wide(without_the_last_separator(&units))))
}

pub fn shutting_down() -> bool {
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

pub fn build_number() -> u32 {
    let mut version: OSVERSIONINFOW = unsafe { zeroed() };
    version.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
    unsafe { RtlGetVersion(&mut version) };
    version.dwBuildNumber
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;
    use std::process::{Child, Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    fn waiting_in(program: &Path, folder: &Path) -> Child {
        Command::new(program)
            .args(["/d", "/c", "set /p answer="])
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    fn told_folder(process: u32) -> Option<PathBuf> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let found = folder_of(process, |_| true);
            if found.is_some() || Instant::now() >= deadline {
                return found;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn ended(mut child: Child) {
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn the_folder_of_a_process_started_elsewhere_is_read() {
        let place = env::temp_dir().join(format!("drover-folder-{}", std::process::id()));
        let folder = place.join("a project, été");
        fs::create_dir_all(&folder).unwrap();
        let child = waiting_in(Path::new(&env::var_os("ComSpec").unwrap()), &folder);
        let found = told_folder(child.id()).unwrap();
        ended(child);
        assert!(!found.to_string_lossy().ends_with('\\'), "{found:?}");
        assert_eq!(
            fs::canonicalize(found).unwrap(),
            fs::canonicalize(folder).unwrap()
        );
        fs::remove_dir_all(place).unwrap();
    }

    #[test]
    fn the_root_of_a_drive_keeps_its_separator() {
        let units: Vec<u16> = r"C:\".encode_utf16().collect();
        assert_eq!(without_the_last_separator(&units), units);
    }

    #[test]
    fn no_folder_is_told_of_no_process_or_of_a_32_bit_one() {
        assert_eq!(folder_of(0, |_| true), None);
        let root = PathBuf::from(env::var_os("SystemRoot").unwrap());
        let child = waiting_in(&root.join("SysWOW64").join("cmd.exe"), &env::temp_dir());
        thread::sleep(Duration::from_secs(1));
        let found = folder_of(child.id(), |_| true);
        ended(child);
        assert_eq!(found, None);
    }

    #[test]
    fn nothing_is_read_of_a_process_whose_identity_is_refused() {
        let child = waiting_in(
            Path::new(&env::var_os("ComSpec").unwrap()),
            &env::temp_dir(),
        );
        let readable = told_folder(child.id());
        let mut asked = None;
        let refused = folder_of(child.id(), |theirs| {
            asked = theirs.ok();
            false
        });
        ended(child);
        assert!(readable.is_some());
        assert_eq!(refused, None);
        assert_eq!(asked, Some(Identity::current().unwrap()));
    }

    #[test]
    fn a_text_that_changes_between_two_reads_is_not_kept() {
        assert_eq!(unchanged(|| Some(1)), Some(1));
        let mut reads = 0;
        assert_eq!(
            unchanged(|| {
                reads += 1;
                Some(reads)
            }),
            None
        );
        assert_eq!(unchanged(|| None::<u8>), None);
    }

    #[test]
    fn of_two_processes_the_one_started_last_is_chosen() {
        let shell = env::var_os("ComSpec").unwrap();
        let first = waiting_in(Path::new(&shell), &env::temp_dir());
        thread::sleep(Duration::from_millis(100));
        let second = waiting_in(Path::new(&shell), &env::temp_dir());
        let (earlier, later) = (first.id(), second.id());
        let chosen = [
            latest_started([earlier, later]),
            latest_started([later, earlier]),
        ];
        ended(first);
        ended(second);
        assert_eq!(chosen, [Some(later), Some(later)]);
        assert_eq!(latest_started([0]), None);
    }

    #[test]
    fn a_job_that_ends_its_processes_and_keeps_them_in_is_fatal() {
        let (kill, away, silent) = (
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_BREAKAWAY_OK,
            JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
        );
        assert_eq!(confinement_of(kill), Confinement::Fatal);
        assert_eq!(confinement_of(kill | away), Confinement::Escapable);
        assert_eq!(confinement_of(kill | silent), Confinement::Free);
        assert_eq!(confinement_of(0), Confinement::Free);
        assert!(confinement().is_ok());
    }

    #[test]
    fn this_process_is_listed_and_the_system_has_a_build() {
        let own = std::process::id();
        let listed = processes().unwrap();
        let found = listed.iter().find(|process| process.id == own).unwrap();
        assert!(found.program.to_lowercase().ends_with(".exe"));
        let image = image_of(own).unwrap();
        assert_eq!(image, std::env::current_exe().unwrap());
        assert!(!shutting_down());
        assert!(build_number() >= 14393, "{}", build_number());
    }
}
