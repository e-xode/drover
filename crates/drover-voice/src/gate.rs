use crate::dictation::TICK;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

#[derive(Default)]
pub(crate) struct Gate {
    taken: Mutex<bool>,
    freed: Condvar,
}

pub(crate) struct Turnstile(Arc<Gate>);

impl Gate {
    pub(crate) fn enter(gate: &Arc<Self>, given_up: impl Fn() -> bool) -> Option<Turnstile> {
        let mut taken = gate.taken.lock().unwrap_or_else(PoisonError::into_inner);
        while !given_up() {
            if !*taken {
                *taken = true;
                return Some(Turnstile(gate.clone()));
            }
            taken = gate
                .freed
                .wait_timeout(taken, TICK)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        None
    }
}

impl Drop for Turnstile {
    fn drop(&mut self) {
        *self.0.taken.lock().unwrap_or_else(PoisonError::into_inner) = false;
        self.0.freed.notify_all();
    }
}
