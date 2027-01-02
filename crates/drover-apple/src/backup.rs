use crate::status::AppleError;
use objc2_core_foundation::{kCFURLIsExcludedFromBackupKey, CFBoolean, CFError, CFRetained, CFURL};
use std::path::Path;
use std::ptr::{null_mut, NonNull};

pub fn exclude_from_backups(folder: &Path) -> Result<(), AppleError> {
    let url = CFURL::from_directory_path(folder).ok_or(AppleError::Backup(0))?;
    let mut error: *mut CFError = null_mut();
    let excluded = unsafe {
        url.set_resource_property_for_key(
            kCFURLIsExcludedFromBackupKey,
            Some(CFBoolean::new(true).as_ref()),
            &mut error,
        )
    };
    if excluded {
        return Ok(());
    }
    let code = NonNull::new(error)
        .map(|error| unsafe { CFRetained::from_raw(error) })
        .map_or(0, |error| error.code());
    Err(AppleError::Backup(code))
}
