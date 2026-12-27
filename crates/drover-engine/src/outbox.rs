use std::mem;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub const QUEUE_MAX: usize = 1 << 20;
pub const RATE: usize = 4 << 20;
pub const BURST: usize = 1 << 20;

pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Batch {
    Data(Vec<u8>),
    Resync,
    Closed,
}

struct Pending {
    bytes: Vec<u8>,
    resync: bool,
    closed: bool,
}

pub struct Outbox {
    pending: Mutex<Pending>,
    ready: Condvar,
    history: usize,
}

impl Outbox {
    pub fn new(history: usize) -> Self {
        Self {
            pending: Mutex::new(Pending {
                bytes: Vec::new(),
                resync: true,
                closed: false,
            }),
            ready: Condvar::new(),
            history,
        }
    }

    pub fn history(&self) -> usize {
        self.history
    }

    pub fn push(&self, bytes: &[u8]) {
        let mut pending = locked(&self.pending);
        if pending.closed || pending.resync {
            return;
        }
        if pending.bytes.len() + bytes.len() > QUEUE_MAX {
            pending.bytes = Vec::new();
            pending.resync = true;
        } else {
            pending.bytes.extend_from_slice(bytes);
        }
        self.ready.notify_one();
    }

    pub fn restart(&self) {
        let mut pending = locked(&self.pending);
        pending.bytes = Vec::new();
        pending.resync = false;
    }

    pub fn close(&self) {
        locked(&self.pending).closed = true;
        self.ready.notify_one();
    }

    pub fn next(&self) -> Batch {
        let mut pending = locked(&self.pending);
        loop {
            if pending.resync {
                return Batch::Resync;
            }
            if !pending.bytes.is_empty() {
                return Batch::Data(mem::take(&mut pending.bytes));
            }
            if pending.closed {
                return Batch::Closed;
            }
            pending = self
                .ready
                .wait(pending)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

pub struct Pace {
    allowance: f64,
    refilled: Instant,
}

impl Pace {
    pub fn new(now: Instant) -> Self {
        Self {
            allowance: BURST as f64,
            refilled: now,
        }
    }

    pub fn pause_after(&mut self, sent: usize, now: Instant) -> Duration {
        let earned = now.saturating_duration_since(self.refilled).as_secs_f64() * RATE as f64;
        self.allowance = (self.allowance + earned).min(BURST as f64) - sent as f64;
        self.refilled = now;
        if self.allowance < 0.0 {
            Duration::from_secs_f64(-self.allowance / RATE as f64)
        } else {
            Duration::ZERO
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_client_starts_with_a_snapshot() {
        let outbox = Outbox::new(100);
        outbox.push(b"before the snapshot");
        assert_eq!(outbox.next(), Batch::Resync);
        outbox.restart();
        outbox.push(b"after ");
        outbox.push(b"the snapshot");
        assert_eq!(outbox.next(), Batch::Data(b"after the snapshot".to_vec()));
    }

    #[test]
    fn a_queue_that_overflows_is_emptied_and_asks_for_a_snapshot() {
        let outbox = Outbox::new(100);
        outbox.restart();
        let block = vec![b'x'; 64 * 1024];
        for _ in 0..QUEUE_MAX / block.len() {
            outbox.push(&block);
        }
        assert_eq!(outbox.next(), Batch::Data(vec![b'x'; QUEUE_MAX]));
        for _ in 0..=QUEUE_MAX / block.len() {
            outbox.push(&block);
        }
        outbox.push(b"dropped until the snapshot");
        assert_eq!(outbox.next(), Batch::Resync);
        outbox.restart();
        outbox.push(b"fresh");
        assert_eq!(outbox.next(), Batch::Data(b"fresh".to_vec()));
    }

    #[test]
    fn what_was_queued_is_delivered_before_the_end() {
        let outbox = Outbox::new(100);
        outbox.restart();
        outbox.push(b"last words");
        outbox.close();
        outbox.push(b"too late");
        assert_eq!(outbox.next(), Batch::Data(b"last words".to_vec()));
        assert_eq!(outbox.next(), Batch::Closed);
    }

    #[test]
    fn a_client_that_fell_behind_still_gets_the_final_state() {
        let late = Outbox::new(100);
        late.close();
        assert_eq!(late.next(), Batch::Resync);
        late.restart();
        assert_eq!(late.next(), Batch::Closed);

        let slow = Outbox::new(100);
        slow.restart();
        slow.push(&vec![b'x'; QUEUE_MAX + 1]);
        slow.push(b"the end");
        slow.close();
        assert_eq!(slow.next(), Batch::Resync);
        slow.restart();
        assert_eq!(slow.next(), Batch::Closed);
    }

    #[test]
    fn ordinary_output_is_never_delayed() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        for step in 0..1000u32 {
            let now = start + Duration::from_millis(u64::from(step) * 10);
            assert_eq!(pace.pause_after(4096, now), Duration::ZERO);
        }
    }

    #[test]
    fn a_flood_is_held_to_the_rate() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let mut now = start;
        let chunk = 64 * 1024;
        let mut sent = 0;
        while now < start + Duration::from_secs(10) {
            now += pace.pause_after(chunk, now);
            sent += chunk;
        }
        assert!(sent <= 10 * RATE + BURST + chunk, "{sent}");
        assert!(sent >= 10 * RATE);
    }
}
