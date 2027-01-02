use crate::approval::{silent, with_approval};
use crate::installation::Installation;
use crate::status::{self, of_status, presence, AppleError};
use crate::{Protection, SERVICES};
use objc2::rc::Retained;
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType};
use objc2_local_authentication::LAContext;
use objc2_security as security;
use objc2_security::{SecAccessControl, SecAccessControlCreateFlags};
use std::path::Path;
use std::ptr::{null, null_mut, NonNull};
use std::sync::{Mutex, MutexGuard, PoisonError};
use zeroize::Zeroizing;

const _: () = assert!(
    security::errSecSuccess == status::SUCCESS
        && security::errSecParam == status::INVALID_PARAMETER
        && security::errSecUserCanceled == status::USER_CANCELED
        && security::errSecAuthFailed == status::AUTH_FAILED
        && security::errSecDuplicateItem == status::DUPLICATE_ITEM
        && security::errSecItemNotFound == status::ITEM_NOT_FOUND
        && security::errSecInteractionNotAllowed == status::INTERACTION_NOT_ALLOWED
);

struct Attributes<'a> {
    keys: Vec<&'a CFString>,
    values: Vec<&'a CFType>,
}

impl<'a> Attributes<'a> {
    fn new() -> Self {
        Self {
            keys: Vec::new(),
            values: Vec::new(),
        }
    }

    fn with(mut self, key: &'a CFString, value: &'a CFType) -> Self {
        self.keys.push(key);
        self.values.push(value);
        self
    }

    fn dictionary(&self) -> CFRetained<CFDictionary<CFString, CFType>> {
        CFDictionary::from_slices(&self.keys, &self.values)
    }
}

fn items_of(service: &CFString) -> Attributes<'_> {
    unsafe {
        Attributes::new()
            .with(
                security::kSecClass,
                security::kSecClassGenericPassword.as_ref(),
            )
            .with(security::kSecAttrService, service.as_ref())
            .with(
                security::kSecAttrSynchronizable,
                CFBoolean::new(false).as_ref(),
            )
    }
}

fn item<'a>(service: &'a CFString, account: &'a CFString) -> Attributes<'a> {
    unsafe { items_of(service).with(security::kSecAttrAccount, account.as_ref()) }
}

fn value_of(context: &Retained<LAContext>) -> &CFType {
    let object: *const LAContext = &**context;
    unsafe { &*object.cast::<CFType>() }
}

fn access_control() -> Result<CFRetained<SecAccessControl>, AppleError> {
    unsafe {
        SecAccessControl::with_flags(
            None,
            security::kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly.as_ref(),
            SecAccessControlCreateFlags::UserPresence,
            null_mut(),
        )
    }
    .ok_or(AppleError::Keychain(status::INVALID_PARAMETER))
}

fn protected<'a>(
    attributes: Attributes<'a>,
    control: &'a Option<CFRetained<SecAccessControl>>,
) -> Attributes<'a> {
    unsafe {
        match control {
            Some(control) => attributes.with(security::kSecAttrAccessControl, (**control).as_ref()),
            None => attributes.with(
                security::kSecAttrAccessible,
                security::kSecAttrAccessibleWhenUnlockedThisDeviceOnly.as_ref(),
            ),
        }
    }
}

fn taken(found: *const CFType) -> Result<Zeroizing<Vec<u8>>, AppleError> {
    let found = NonNull::new(found.cast_mut())
        .map(|found| unsafe { CFRetained::from_raw(found) })
        .and_then(|found| found.downcast::<CFData>().ok())
        .ok_or(AppleError::Keychain(status::INVALID_PARAMETER))?;
    Ok(Zeroizing::new(found.to_vec()))
}

static INSTALLATION: Mutex<Installation> = Mutex::new(Installation::unknown());

fn installation() -> MutexGuard<'static, Installation> {
    INSTALLATION.lock().unwrap_or_else(PoisonError::into_inner)
}

fn erase(service: &str) -> Result<(), i32> {
    let service = CFString::from_str(service);
    let context = silent();
    let query = unsafe {
        items_of(&service).with(security::kSecUseAuthenticationContext, value_of(&context))
    }
    .dictionary();
    match unsafe { security::SecItemDelete(query.as_opaque()) } {
        status::SUCCESS | status::ITEM_NOT_FOUND => Ok(()),
        other => Err(other),
    }
}

fn settled() -> Result<(), AppleError> {
    installation().settle(|| SERVICES.into_iter().try_for_each(erase))
}

pub fn start_in(data_dir: &Path) -> Result<(), AppleError> {
    installation().belongs_to(data_dir);
    settled()
}

pub fn read(service: &str, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>, AppleError> {
    settled()?;
    let service = CFString::from_str(service);
    let account = CFString::from_str(account);
    with_approval(|approved| {
        let context = approved.cloned().unwrap_or_else(silent);
        let query = unsafe {
            item(&service, &account)
                .with(security::kSecReturnData, CFBoolean::new(true).as_ref())
                .with(
                    security::kSecMatchLimit,
                    security::kSecMatchLimitOne.as_ref(),
                )
                .with(security::kSecUseAuthenticationContext, value_of(&context))
        }
        .dictionary();
        let mut found: *const CFType = null();
        let status = unsafe { security::SecItemCopyMatching(query.as_opaque(), &mut found) };
        if presence(status)? {
            taken(found).map(Some)
        } else {
            Ok(None)
        }
    })
}

pub fn write(
    service: &str,
    account: &str,
    secret: &[u8],
    protection: Protection,
) -> Result<(), AppleError> {
    settled()?;
    let service = CFString::from_str(service);
    let account = CFString::from_str(account);
    let data = CFData::from_bytes(secret);
    with_approval(|approved| {
        let (context, control) = match protection {
            Protection::UserPresence => (
                approved.cloned().ok_or(AppleError::Locked)?,
                Some(access_control()?),
            ),
            Protection::Unlocked => (silent(), None),
        };
        let existing = unsafe {
            item(&service, &account)
                .with(security::kSecUseAuthenticationContext, value_of(&context))
        };
        let value = (*data).as_ref();
        let changes = unsafe { Attributes::new().with(security::kSecValueData, value) };
        let changes = protected(changes, &control);
        let added = unsafe {
            item(&service, &account)
                .with(security::kSecUseAuthenticationContext, value_of(&context))
                .with(security::kSecValueData, value)
        };
        let added = protected(added, &control);
        let mut status =
            unsafe { security::SecItemAdd(added.dictionary().as_opaque(), null_mut()) };
        if status == status::DUPLICATE_ITEM {
            status = unsafe {
                security::SecItemUpdate(
                    existing.dictionary().as_opaque(),
                    changes.dictionary().as_opaque(),
                )
            };
        }
        of_status(status)
    })
}

pub fn remove(service: &str, account: &str) -> Result<(), AppleError> {
    settled()?;
    let service = CFString::from_str(service);
    let account = CFString::from_str(account);
    with_approval(|approved| {
        let context = approved.cloned().unwrap_or_else(silent);
        let query = unsafe {
            item(&service, &account)
                .with(security::kSecUseAuthenticationContext, value_of(&context))
        }
        .dictionary();
        let status = unsafe { security::SecItemDelete(query.as_opaque()) };
        presence(status).map(drop)
    })
}
