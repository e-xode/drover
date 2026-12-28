use crate::handle::{last, owned, raw, wide};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::io::OwnedHandle;
use std::path::Path;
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
    CreateProcessW, GetCurrentProcess, ResumeThread, TerminateProcess, CREATE_BREAKAWAY_FROM_JOB,
    CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, DETACHED_PROCESS,
    PROCESS_INFORMATION, STARTUPINFOW,
};

const NEVER_RESUMED: u32 = u32::MAX;
const REFUSED_STATUS: u32 = 1;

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

fn held_by_a_job(process: &OwnedHandle) -> io::Result<bool> {
    let mut inside = 0;
    if unsafe { IsProcessInJob(raw(process), null_mut(), &mut inside) } == 0 {
        return Err(last());
    }
    Ok(inside != 0)
}

fn release(process: &OwnedHandle, thread: &OwnedHandle) -> io::Result<bool> {
    if held_by_a_job(process)? {
        return Ok(false);
    }
    if unsafe { ResumeThread(raw(thread)) } == NEVER_RESUMED {
        return Err(last());
    }
    Ok(true)
}

pub fn start_detached(command: &str, directory: &Path, breakaway: bool) -> io::Result<Option<u32>> {
    let mut line = wide(command)?;
    let directory = wide(directory)?;
    let mut startup: STARTUPINFOW = unsafe { zeroed() };
    startup.cb = size_of::<STARTUPINFOW>() as u32;
    let mut started: PROCESS_INFORMATION = unsafe { zeroed() };
    let mut flags =
        DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED;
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
    let thread = owned(started.hThread)?;
    let process = owned(started.hProcess)?;
    match release(&process, &thread) {
        Ok(true) => Ok(Some(started.dwProcessId)),
        outcome => {
            unsafe { TerminateProcess(raw(&process), REFUSED_STATUS) };
            outcome.map(|_| None)
        }
    }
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
        assert!(build_number() >= 14393, "{}", build_number());
    }
}
