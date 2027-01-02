use crate::lifetime::Moment;
use crate::status::{self, of_authentication, AppleError};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAError, LAPolicy};
use std::sync::{mpsc, Mutex, MutexGuard, PoisonError};

const _: () = assert!(
    LAError::AuthenticationFailed.0 == status::AUTHENTICATION_FAILED
        && LAError::UserCancel.0 == status::USER_CANCEL
        && LAError::UserFallback.0 == status::USER_FALLBACK
        && LAError::SystemCancel.0 == status::SYSTEM_CANCEL
        && LAError::PasscodeNotSet.0 == status::PASSCODE_NOT_SET
        && LAError::AppCancel.0 == status::APP_CANCEL
        && LAError::NotInteractive.0 == status::NOT_INTERACTIVE
);

struct Approval {
    context: Retained<LAContext>,
    since: Moment,
}

unsafe impl Send for Approval {}

static APPROVAL: Mutex<Option<Approval>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<Approval>> {
    APPROVAL.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn available() -> Result<(), AppleError> {
    let context = unsafe { LAContext::new() };
    unsafe { context.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication) }
        .map_err(|err| of_authentication(err.code()))
}

pub fn approve(reason: &str) -> Result<(), AppleError> {
    if reason.trim().is_empty() {
        return Err(AppleError::NoReason);
    }
    let context = unsafe { LAContext::new() };
    evaluate(&context, reason)?;
    unsafe { context.setInteractionNotAllowed(true) };
    *held() = Some(Approval {
        context,
        since: Moment::now(),
    });
    Ok(())
}

fn evaluate(context: &LAContext, reason: &str) -> Result<(), AppleError> {
    let (sender, receiver) = mpsc::channel();
    let reply = RcBlock::new(move |success: Bool, error: *mut NSError| {
        let outcome = if success.as_bool() {
            Ok(())
        } else {
            let error = unsafe { error.as_ref() };
            Err(error.map_or(AppleError::Locked, |err| of_authentication(err.code())))
        };
        let _ = sender.send(outcome);
    });
    unsafe {
        context.evaluatePolicy_localizedReason_reply(
            LAPolicy::DeviceOwnerAuthentication,
            &NSString::from_str(reason),
            &reply,
        );
    }
    drop(reply);
    receiver.recv().unwrap_or(Err(AppleError::Locked))
}

pub(crate) fn approved() -> Option<Retained<LAContext>> {
    let mut held = held();
    let now = Moment::now();
    if held
        .as_ref()
        .is_some_and(|approval| !approval.since.still_open_at(now))
    {
        *held = None;
    }
    held.as_ref().map(|approval| approval.context.clone())
}

pub(crate) fn silent() -> Retained<LAContext> {
    let context = unsafe { LAContext::new() };
    unsafe { context.setInteractionNotAllowed(true) };
    context
}
