use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};

pub fn wide(text: impl AsRef<OsStr>) -> io::Result<Vec<u16>> {
    let units: Vec<u16> = text.as_ref().encode_wide().collect();
    if units.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(units.into_iter().chain(Some(0)).collect())
}

pub fn last() -> io::Error {
    io::Error::last_os_error()
}

pub fn failed(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

pub fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(last());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub fn raw(handle: &OwnedHandle) -> HANDLE {
    handle.as_raw_handle()
}

pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
