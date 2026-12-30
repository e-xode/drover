use crate::handle::{last, owned, raw, wide};
use std::ffi::OsString;
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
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
    CreateProcessW, GetCurrentProcess, OpenProcess, QueryFullProcessImageNameW,
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT,
    DETACHED_PROCESS, PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    STARTUPINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

const IMAGE_MAX: usize = 32 * 1024;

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
