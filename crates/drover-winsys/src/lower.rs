use crate::console::{Attributes, Job};
use crate::handle::{last, owned, raw, wide};
use crate::identity::{information, Identity, Level, Sid};
use crate::pipe::Descriptor;
use crate::process::{confinement, Confinement};
use std::env;
use std::ffi::c_void;
use std::io;
use std::mem::{size_of, size_of_val, zeroed};
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::slice;
use windows_sys::Win32::Foundation::{
    DuplicateHandle, DUPLICATE_SAME_ACCESS, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, EqualSid, GetLengthSid, GetSecurityDescriptorDacl,
    SetKernelObjectSecurity, SetTokenInformation, TokenDefaultDacl, TokenGroups,
    TokenIntegrityLevel, TokenOwner, ACL, DACL_SECURITY_INFORMATION, DISABLE_MAX_PRIVILEGE,
    LUA_TOKEN, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DEFAULT_DACL, TOKEN_DUPLICATE, TOKEN_GROUPS, TOKEN_INFORMATION_CLASS,
    TOKEN_MANDATORY_LABEL, TOKEN_OWNER, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFileType, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_CHAR, FILE_TYPE_DISK,
    FILE_TYPE_PIPE, OPEN_EXISTING, WRITE_DAC,
};
use windows_sys::Win32::System::Console::{
    GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Environment::GetCommandLineW;
use windows_sys::Win32::System::SystemServices::{
    SE_GROUP_ENABLED, SE_GROUP_INTEGRITY, SE_GROUP_USE_FOR_DENY_ONLY,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, ResumeThread,
    TerminateProcess, WaitForSingleObject, CREATE_SUSPENDED, DETACHED_PROCESS,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

const MEDIUM_LABEL: &str = "S-1-16-8192";
const ADMINISTRATORS: &str = "S-1-5-32-544";
const NOTHING: &str = "NUL";
const ENDED: u32 = 1;
const RESUME_FAILED: u32 = u32::MAX;

struct Streams {
    input: OwnedHandle,
    output: OwnedHandle,
    error: OwnedHandle,
}

struct Lowered {
    process: OwnedHandle,
    _ends_with_this_one: Option<Job>,
}

impl Lowered {
    fn wait(&self) -> io::Result<u32> {
        if unsafe { WaitForSingleObject(raw(&self.process), INFINITE) } != WAIT_OBJECT_0 {
            return Err(last());
        }
        let mut code = 0;
        if unsafe { GetExitCodeProcess(raw(&self.process), &mut code) } == 0 {
            return Err(last());
        }
        Ok(code)
    }
}

fn refused(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}

fn done(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(last())
    } else {
        Ok(())
    }
}

fn token_of(process: HANDLE, rights: u32) -> io::Result<OwnedHandle> {
    let mut token: HANDLE = null_mut();
    done(unsafe { OpenProcessToken(process, rights, &mut token) })?;
    owned(token)
}

fn reserved_to(sid: &str) -> io::Result<Descriptor> {
    Descriptor::written(&format!("D:(A;;GA;;;{sid})(A;;GA;;;SY)"))
}

fn set<T>(
    token: &OwnedHandle,
    class: TOKEN_INFORMATION_CLASS,
    value: &T,
    beside: u32,
) -> io::Result<()> {
    let length = size_of::<T>() as u32 + beside;
    done(unsafe { SetTokenInformation(raw(token), class, (&raw const *value).cast(), length) })
}

fn default_rights(token: &OwnedHandle, sid: &str) -> io::Result<()> {
    let descriptor = reserved_to(sid)?;
    let (mut present, mut defaulted) = (0, 0);
    let mut list: *mut ACL = null_mut();
    done(unsafe {
        GetSecurityDescriptorDacl(
            descriptor.pointer(),
            &mut present,
            &mut list,
            &mut defaulted,
        )
    })?;
    if present == 0 || list.is_null() {
        return Err(refused("no access list for the lowered token"));
    }
    set(
        token,
        TokenDefaultDacl,
        &TOKEN_DEFAULT_DACL { DefaultDacl: list },
        0,
    )
}

fn holds_administrator_rights(token: &OwnedHandle) -> io::Result<bool> {
    let storage = information(raw(token), TokenGroups)?;
    let groups = unsafe { &*storage.as_ptr().cast::<TOKEN_GROUPS>() };
    let listed =
        unsafe { slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize) };
    let administrators = Sid::of(ADMINISTRATORS)?;
    Ok(listed.iter().any(|group| {
        let theirs = unsafe { EqualSid(group.Sid, administrators.pointer()) } != 0;
        let attributes = group.Attributes as i32;
        theirs
            && (attributes & SE_GROUP_ENABLED != 0 || attributes & SE_GROUP_USE_FOR_DENY_ONLY == 0)
    }))
}

fn check_lowered(token: &OwnedHandle, own: &Identity) -> io::Result<()> {
    let lowered = Identity::of_token(token)?;
    if lowered.sid != own.sid || lowered.level != Level::Medium {
        return Err(refused("the token was not lowered to the medium level"));
    }
    if holds_administrator_rights(token)? {
        return Err(refused("the lowered token keeps administrator rights"));
    }
    Ok(())
}

fn lowered_token(own: &Identity) -> io::Result<OwnedHandle> {
    let elevated = token_of(
        unsafe { GetCurrentProcess() },
        TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT,
    )?;
    let mut restricted: HANDLE = null_mut();
    done(unsafe {
        CreateRestrictedToken(
            raw(&elevated),
            LUA_TOKEN | DISABLE_MAX_PRIVILEGE,
            0,
            null(),
            0,
            null(),
            0,
            null(),
            &mut restricted,
        )
    })?;
    let token = owned(restricted)?;
    let medium = Sid::of(MEDIUM_LABEL)?;
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: medium.pointer(),
            Attributes: SE_GROUP_INTEGRITY as u32,
        },
    };
    let length = unsafe { GetLengthSid(medium.pointer()) };
    set(&token, TokenIntegrityLevel, &label, length)?;
    let user = Sid::of(&own.sid)?;
    let owner = TOKEN_OWNER {
        Owner: user.pointer(),
    };
    set(&token, TokenOwner, &owner, 0)?;
    default_rights(&token, &own.sid)?;
    check_lowered(&token, own)?;
    Ok(token)
}

fn inheritable(handle: HANDLE) -> io::Result<OwnedHandle> {
    let mut copy: HANDLE = null_mut();
    let process = unsafe { GetCurrentProcess() };
    done(unsafe {
        DuplicateHandle(
            process,
            handle,
            process,
            &mut copy,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        )
    })?;
    owned(copy)
}

fn nothing() -> io::Result<OwnedHandle> {
    let name = wide(NOTHING)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    owned(unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &attributes,
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    })
}

fn passed(which: STD_HANDLE, carries_the_answer: bool) -> io::Result<OwnedHandle> {
    passed_on(unsafe { GetStdHandle(which) }, carries_the_answer)
}

fn passed_on(handle: HANDLE, carries_the_answer: bool) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return nothing();
    }
    let kind = unsafe { GetFileType(handle) };
    if kind == FILE_TYPE_PIPE {
        return inheritable(handle);
    }
    let mut mode = 0;
    let console = kind == FILE_TYPE_CHAR && unsafe { GetConsoleMode(handle, &mut mode) } != 0;
    if carries_the_answer && (console || kind == FILE_TYPE_DISK) {
        return Err(refused(
            "the answer of a lowered engine goes to a pipe only, not to a console or a file",
        ));
    }
    nothing()
}

fn own_streams() -> io::Result<Streams> {
    Ok(Streams {
        input: passed(STD_INPUT_HANDLE, false)?,
        output: passed(STD_OUTPUT_HANDLE, true)?,
        error: passed(STD_ERROR_HANDLE, false)?,
    })
}

fn secure(process: &OwnedHandle, own: &Identity, rights: &Descriptor) -> io::Result<()> {
    let token = token_of(raw(process), TOKEN_QUERY | WRITE_DAC)?;
    done(unsafe {
        SetKernelObjectSecurity(raw(&token), DACL_SECURITY_INFORMATION, rights.pointer())
    })?;
    check_lowered(&token, own)
}

fn tied(process: &OwnedHandle) -> Option<Job> {
    let hides_no_fatal_job = !matches!(confinement(), Ok(Confinement::Fatal) | Err(_));
    let job = hides_no_fatal_job.then(|| Job::letting_go(process.as_handle()))?;
    job.inspect_err(|error| eprintln!("drover-engine: the lowered engine is not tied: {error}"))
        .ok()
}

fn start(program: &Path, mut line: Vec<u16>, streams: Streams) -> io::Result<Lowered> {
    let own = Identity::current()?;
    let token = lowered_token(&own)?;
    let application = wide(program)?;
    let list = [
        raw(&streams.input),
        raw(&streams.output),
        raw(&streams.error),
    ];
    let mut attributes = Attributes::holding(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        list.as_ptr().cast::<c_void>(),
        size_of_val(&list),
    )?;
    let rights = reserved_to(&own.sid)?;
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: rights.pointer(),
        bInheritHandle: 0,
    };
    let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = list[0];
    startup.StartupInfo.hStdOutput = list[1];
    startup.StartupInfo.hStdError = list[2];
    startup.lpAttributeList = attributes.list();
    let mut started: PROCESS_INFORMATION = unsafe { zeroed() };
    done(unsafe {
        CreateProcessAsUserW(
            raw(&token),
            application.as_ptr(),
            line.as_mut_ptr(),
            &security,
            &security,
            1,
            DETACHED_PROCESS | EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED,
            null(),
            null(),
            &startup.StartupInfo,
            &mut started,
        )
    })?;
    let process = owned(started.hProcess)?;
    let thread = owned(started.hThread)?;
    let job = tied(&process);
    let resumed = secure(&process, &own, &rights).and_then(|()| {
        if unsafe { ResumeThread(raw(&thread)) } == RESUME_FAILED {
            Err(last())
        } else {
            Ok(())
        }
    });
    if let Err(error) = resumed {
        unsafe { TerminateProcess(raw(&process), ENDED) };
        return Err(error);
    }
    Ok(Lowered {
        process,
        _ends_with_this_one: job,
    })
}

fn own_command_line() -> Vec<u16> {
    let line = unsafe { GetCommandLineW() };
    let length = (0..)
        .take_while(|index| unsafe { *line.add(*index) } != 0)
        .count();
    let mut copy = unsafe { slice::from_raw_parts(line, length) }.to_vec();
    copy.push(0);
    copy
}

pub fn run_lowered() -> io::Result<u32> {
    let program = env::current_exe()?;
    let child = start(&program, own_command_line(), own_streams()?)?;
    child.wait()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::{Read, Write};
    use std::os::windows::io::AsRawHandle;
    use std::process;
    use windows_sys::Win32::Foundation::LUID;
    use windows_sys::Win32::Security::{
        LookupPrivilegeValueW, TokenPrivileges, SE_CHANGE_NOTIFY_NAME, TOKEN_PRIVILEGES,
    };
    use windows_sys::Win32::System::Console::AllocConsole;
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};

    const PROBE: &str = "DROVER_WINSYS_LOWERED_PROBE";
    const PROBE_TEST: &str = "lower::tests::probe_as_a_lowered_child";
    const PROBE_STATUS: i32 = 7;

    fn anyone_inherits() -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: 1,
        }
    }

    fn pipe() -> (OwnedHandle, OwnedHandle) {
        let (mut read, mut write): (HANDLE, HANDLE) = (null_mut(), null_mut());
        let attributes = anyone_inherits();
        done(unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) }).unwrap();
        (owned(read).unwrap(), owned(write).unwrap())
    }

    fn privileges_of(token: &OwnedHandle) -> Vec<(u32, i32)> {
        let storage = information(raw(token), TokenPrivileges).unwrap();
        let held = unsafe { &*storage.as_ptr().cast::<TOKEN_PRIVILEGES>() };
        let listed = unsafe {
            slice::from_raw_parts(held.Privileges.as_ptr(), held.PrivilegeCount as usize)
        };
        listed
            .iter()
            .map(|privilege| (privilege.Luid.LowPart, privilege.Luid.HighPart))
            .collect()
    }

    fn change_notify() -> (u32, i32) {
        let mut luid: LUID = unsafe { zeroed() };
        done(unsafe { LookupPrivilegeValueW(null(), SE_CHANGE_NOTIFY_NAME, &mut luid) }).unwrap();
        (luid.LowPart, luid.HighPart)
    }

    #[test]
    fn an_answer_goes_to_a_pipe_and_never_to_a_console_or_a_file() {
        let given = |handle: &dyn AsRawHandle, answer| {
            passed_on(handle.as_raw_handle() as HANDLE, answer).map(drop)
        };
        let (_read, write) = pipe();
        assert!(given(&write, true).is_ok());
        assert!(given(&nothing().unwrap(), true).is_ok());
        assert!(passed_on(null_mut(), true).is_ok());
        let path = env::temp_dir().join(format!("drover-lowered-{}.txt", process::id()));
        let file = File::create(&path).unwrap();
        unsafe { AllocConsole() };
        let console = File::options()
            .read(true)
            .write(true)
            .open("CONOUT$")
            .unwrap();
        for refused in [&file, &console] {
            assert!(given(refused, true).is_err());
            assert!(given(refused, false).is_ok());
        }
        drop(file);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn probe_as_a_lowered_child() {
        let Ok(value) = env::var(PROBE) else {
            return;
        };
        unsafe { SetEvent(value.parse::<usize>().unwrap() as HANDLE) };
        let own = Identity::current().unwrap();
        let token = token_of(unsafe { GetCurrentProcess() }, TOKEN_QUERY).unwrap();
        let administrator = holds_administrator_rights(&token).unwrap();
        let privileges = if privileges_of(&token) == [change_notify()] {
            "change-notify-only"
        } else {
            "others"
        };
        println!(
            "PROBE level={} administrator={administrator} privileges={privileges} end",
            own.level.word()
        );
        io::stdout().flush().unwrap();
        process::exit(PROBE_STATUS);
    }

    #[test]
    fn a_lowered_child_is_medium_without_administrator_rights_and_inherits_no_other_handle() {
        let attributes = anyone_inherits();
        let event = owned(unsafe { CreateEventW(&attributes, 1, 0, null()) }).unwrap();
        env::set_var(PROBE, (raw(&event) as usize).to_string());
        let (read, write) = pipe();
        let streams = Streams {
            input: nothing().unwrap(),
            output: write,
            error: nothing().unwrap(),
        };
        let program = env::current_exe().unwrap();
        let line = format!(
            "\"{}\" {PROBE_TEST} --exact --nocapture --test-threads=1",
            program.display()
        );
        let child = start(&program, wide(line).unwrap(), streams);
        env::remove_var(PROBE);
        let child = child.unwrap();
        let mut said = String::new();
        File::from(read).read_to_string(&mut said).unwrap();
        assert_eq!(child.wait().unwrap(), PROBE_STATUS as u32, "{said}");
        assert!(
            said.contains(
                "PROBE level=medium administrator=false privileges=change-notify-only end"
            ),
            "{said}"
        );
        assert_ne!(
            unsafe { WaitForSingleObject(raw(&event), 0) },
            WAIT_OBJECT_0,
            "the child was given a handle that is not one of its three"
        );
    }
}
