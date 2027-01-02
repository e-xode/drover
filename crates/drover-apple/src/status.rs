pub(crate) const SUCCESS: i32 = 0;
pub(crate) const INVALID_PARAMETER: i32 = -50;
pub(crate) const USER_CANCELED: i32 = -128;
pub(crate) const AUTH_FAILED: i32 = -25293;
pub(crate) const DUPLICATE_ITEM: i32 = -25299;
pub(crate) const ITEM_NOT_FOUND: i32 = -25300;
pub(crate) const INTERACTION_NOT_ALLOWED: i32 = -25308;

pub(crate) const AUTHENTICATION_FAILED: isize = -1;
pub(crate) const USER_CANCEL: isize = -2;
pub(crate) const USER_FALLBACK: isize = -3;
pub(crate) const SYSTEM_CANCEL: isize = -4;
pub(crate) const PASSCODE_NOT_SET: isize = -5;
pub(crate) const APP_CANCEL: isize = -9;
pub(crate) const NOT_INTERACTIVE: isize = -1004;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AppleError {
    #[error("the keychain item is locked")]
    Locked,
    #[error("no passcode is set on this device")]
    NoPasscode,
    #[error("the device authentication was asked without a reason")]
    NoReason,
    #[error("the keychain failed with status {0}")]
    Keychain(i32),
    #[error("the device authentication failed with code {0}")]
    Authentication(isize),
    #[error("the keychain was used before the data folder was known")]
    NotSettled,
    #[error("the secrets of an earlier installation were not erased: status {0}")]
    Leftover(i32),
    #[error("the record of this installation failed: {0}")]
    Record(std::io::ErrorKind),
    #[error("the data folder was not kept out of the backups: code {0}")]
    Backup(isize),
}

pub(crate) fn of_status(status: i32) -> Result<(), AppleError> {
    match status {
        SUCCESS => Ok(()),
        USER_CANCELED | AUTH_FAILED | INTERACTION_NOT_ALLOWED => Err(AppleError::Locked),
        other => Err(AppleError::Keychain(other)),
    }
}

pub(crate) fn presence(status: i32) -> Result<bool, AppleError> {
    match status {
        ITEM_NOT_FOUND => Ok(false),
        other => of_status(other).map(|()| true),
    }
}

pub(crate) fn of_authentication(code: isize) -> AppleError {
    match code {
        AUTHENTICATION_FAILED
        | USER_CANCEL
        | USER_FALLBACK
        | SYSTEM_CANCEL
        | APP_CANCEL
        | NOT_INTERACTIVE => AppleError::Locked,
        PASSCODE_NOT_SET => AppleError::NoPasscode,
        other => AppleError::Authentication(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keychain_that_wants_the_user_is_locked() {
        for status in [-128, -25293, -25308] {
            assert_eq!(of_status(status), Err(AppleError::Locked));
            assert_eq!(presence(status), Err(AppleError::Locked));
        }
    }

    #[test]
    fn an_absent_item_is_not_a_failure() {
        assert_eq!(presence(0), Ok(true));
        assert_eq!(presence(-25300), Ok(false));
        assert_eq!(of_status(0), Ok(()));
        assert_eq!(of_status(-25300), Err(AppleError::Keychain(-25300)));
    }

    #[test]
    fn any_other_status_keeps_its_number_only() {
        for status in [-34018, -25291, -25299, -26275, -50] {
            assert_eq!(of_status(status), Err(AppleError::Keychain(status)));
        }
        assert_eq!(
            AppleError::Keychain(-34018).to_string(),
            "the keychain failed with status -34018"
        );
    }

    #[test]
    fn a_refused_authentication_can_be_tried_again() {
        for code in [-1, -2, -3, -4, -9, -1004] {
            assert_eq!(of_authentication(code), AppleError::Locked);
        }
        assert_eq!(of_authentication(-5), AppleError::NoPasscode);
        assert_eq!(of_authentication(-8), AppleError::Authentication(-8));
    }
}
