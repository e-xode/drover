use crate::handle::{failed, last, owned, raw, wide};
use std::io;
use std::mem::size_of;
use std::os::windows::io::OwnedHandle;
use std::ptr::null_mut;
use std::slice;
use windows_sys::Win32::Foundation::{LocalFree, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
    TokenUser, PSID, TOKEN_INFORMATION_CLASS, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, OpenProcess, OpenProcessToken, OpenThreadToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

const MEDIUM_FROM: u32 = 0x2000;
const HIGH_FROM: u32 = 0x3000;
const SYSTEM_FROM: u32 = 0x4000;
const UAC_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
const UAC_VALUE: &str = "EnableLUA";
const UAC_WHEN_UNSET: u32 = 1;
const BUILT_IN_ADMINISTRATOR: &str = "-500";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Low,
    Medium,
    High,
    System,
}

impl Level {
    fn of(rank: u32) -> Self {
        match rank {
            rank if rank >= SYSTEM_FROM => Level::System,
            rank if rank >= HIGH_FROM => Level::High,
            rank if rank >= MEDIUM_FROM => Level::Medium,
            _ => Level::Low,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
            Level::System => "system",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Level::Low => "LW",
            Level::Medium => "ME",
            Level::High => "HI",
            Level::System => "SI",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub sid: String,
    pub level: Level,
}

pub(crate) struct Sid(PSID);

impl Sid {
    pub(crate) fn of(text: &str) -> io::Result<Self> {
        let text = wide(text)?;
        let mut sid: PSID = null_mut();
        if unsafe { ConvertStringSidToSidW(text.as_ptr(), &mut sid) } == 0 {
            return Err(last());
        }
        Ok(Self(sid))
    }

    pub(crate) fn pointer(&self) -> PSID {
        self.0
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

pub(crate) fn information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
    let mut size = 0u32;
    unsafe { GetTokenInformation(token, class, null_mut(), 0, &mut size) };
    if size == 0 {
        return Err(last());
    }
    let mut storage = vec![0u64; (size as usize).div_ceil(8)];
    let read =
        unsafe { GetTokenInformation(token, class, storage.as_mut_ptr().cast(), size, &mut size) };
    if read == 0 {
        Err(last())
    } else {
        Ok(storage)
    }
}

fn text_of(sid: PSID) -> io::Result<String> {
    let mut text: *mut u16 = null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(last());
    }
    let length = (0..)
        .take_while(|index| unsafe { *text.add(*index) } != 0)
        .count();
    let written = String::from_utf16_lossy(unsafe { slice::from_raw_parts(text, length) });
    unsafe { LocalFree(text.cast()) };
    Ok(written)
}

pub(crate) fn level_of(sid: PSID) -> Level {
    let parts = unsafe { *GetSidSubAuthorityCount(sid) };
    if parts == 0 {
        return Level::Low;
    }
    Level::of(unsafe { *GetSidSubAuthority(sid, u32::from(parts) - 1) })
}

fn uac_setting() -> io::Result<u32> {
    let (key, value) = (wide(UAC_KEY)?, wide(UAC_VALUE)?);
    let mut read = 0u32;
    let mut size = size_of::<u32>() as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut read).cast(),
            &mut size,
        )
    };
    match code {
        ERROR_SUCCESS => Ok(read),
        ERROR_FILE_NOT_FOUND => Ok(UAC_WHEN_UNSET),
        other => Err(failed(other)),
    }
}

fn separates_levels(level: Level, sid: &str, uac: u32) -> bool {
    level == Level::High && uac != 0 && !sid.ends_with(BUILT_IN_ADMINISTRATOR)
}

impl Identity {
    pub(crate) fn of_token(token: &OwnedHandle) -> io::Result<Self> {
        let user = information(raw(token), TokenUser)?;
        let label = information(raw(token), TokenIntegrityLevel)?;
        let user = unsafe { &*user.as_ptr().cast::<TOKEN_USER>() };
        let label = unsafe { &*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>() };
        Ok(Self {
            sid: text_of(user.User.Sid)?,
            level: level_of(label.Label.Sid),
        })
    }

    pub fn current() -> io::Result<Self> {
        let mut token: HANDLE = null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(last());
        }
        Self::of_token(&owned(token)?)
    }

    pub fn of_process(id: u32) -> io::Result<Self> {
        let process = owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) })?;
        Self::of_handle(&process)
    }

    pub(crate) fn of_handle(process: &OwnedHandle) -> io::Result<Self> {
        let mut token: HANDLE = null_mut();
        if unsafe { OpenProcessToken(raw(process), TOKEN_QUERY, &mut token) } == 0 {
            return Err(last());
        }
        Self::of_token(&owned(token)?)
    }

    pub(crate) fn of_thread() -> io::Result<Self> {
        let mut token: HANDLE = null_mut();
        if unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) } == 0 {
            return Err(last());
        }
        Self::of_token(&owned(token)?)
    }

    pub fn steps_down(&self) -> io::Result<bool> {
        if self.level != Level::High {
            return Ok(false);
        }
        Ok(separates_levels(self.level, &self.sid, uac_setting()?))
    }

    pub fn trusts(&self, peer: &Identity) -> bool {
        peer.sid == self.sid && peer.level >= self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_the_integrity_ranks() {
        assert_eq!(Level::of(0x1000), Level::Low);
        assert_eq!(Level::of(0x2000), Level::Medium);
        assert_eq!(Level::of(0x2100), Level::Medium);
        assert_eq!(Level::of(0x3000), Level::High);
        assert_eq!(Level::of(0x4000), Level::System);
        assert!(Level::Low < Level::Medium && Level::Medium < Level::High);
    }

    #[test]
    fn only_an_elevated_session_of_an_account_with_two_levels_steps_down() {
        let admin = "S-1-5-21-1000-2000-3000-1001";
        let built_in = "S-1-5-21-1000-2000-3000-500";
        assert!(separates_levels(Level::High, admin, 1));
        assert!(separates_levels(Level::High, admin, 2));
        for (level, sid, uac) in [
            (Level::Low, admin, 1),
            (Level::Medium, admin, 1),
            (Level::System, "S-1-5-18", 1),
            (Level::High, admin, 0),
            (Level::High, built_in, 1),
        ] {
            assert!(!separates_levels(level, sid, uac), "{level:?} {sid} {uac}");
        }
        assert!(uac_setting().is_ok());
    }

    #[test]
    fn this_process_is_itself_and_trusts_no_lower_level_or_other_user() {
        let own = Identity::current().unwrap();
        assert!(own.sid.starts_with("S-1-5-"), "{}", own.sid);
        assert_eq!(Identity::of_process(std::process::id()).unwrap(), own);
        assert!(own.trusts(&own));
        let other = Identity {
            sid: format!("{}9", own.sid),
            level: own.level,
        };
        assert!(!own.trusts(&other));
        if own.level > Level::Low {
            let lower = Identity {
                sid: own.sid.clone(),
                level: Level::Low,
            };
            assert!(!own.trusts(&lower));
            assert!(lower.trusts(&own));
        }
        let sid = Sid::of(&own.sid).unwrap();
        assert_eq!(text_of(sid.pointer()).unwrap(), own.sid);
    }
}
