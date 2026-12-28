use crate::emulator::Emulator;
use crate::outbox::Outbox;
use crate::protocol::Size;
use std::sync::Arc;

pub(crate) struct Subscriber {
    outbox: Arc<Outbox>,
    muted: bool,
}

pub struct Mirror {
    pub(crate) emulator: Emulator,
    pub(crate) clients: Vec<Subscriber>,
    released: Vec<u8>,
    pub(crate) closed: bool,
}

impl Mirror {
    pub fn new(size: Size) -> Self {
        Self {
            emulator: Emulator::new(size),
            clients: Vec::new(),
            released: Vec::new(),
            closed: false,
        }
    }

    pub fn absorb(&mut self, bytes: &[u8]) -> usize {
        let was_midway = self.emulator.midway();
        self.released.clear();
        let used = self.emulator.absorb(bytes, &mut self.released);
        let settled = !self.emulator.midway();
        for client in &mut self.clients {
            if !(client.muted && was_midway) && !self.released.is_empty() {
                client.outbox.push(&self.released);
            }
            client.muted &= !settled;
        }
        used
    }

    pub fn subscribe(&mut self, history: usize) -> Option<Arc<Outbox>> {
        if self.closed {
            return None;
        }
        let outbox = Arc::new(Outbox::new(history));
        self.clients.push(Subscriber {
            outbox: outbox.clone(),
            muted: false,
        });
        Some(outbox)
    }

    pub fn unsubscribe(&mut self, outbox: &Arc<Outbox>) {
        self.clients
            .retain(|client| !Arc::ptr_eq(&client.outbox, outbox));
        outbox.close();
    }

    pub fn snapshot_for(&mut self, outbox: &Outbox) -> Vec<u8> {
        let midway = self.emulator.midway();
        for client in &mut self.clients {
            if std::ptr::eq(&*client.outbox, outbox) {
                client.muted = midway;
            }
        }
        let snapshot = self.emulator.snapshot(outbox.history());
        outbox.restart();
        snapshot
    }

    pub(crate) fn close(&mut self) -> bool {
        let first = !self.closed;
        self.closed = true;
        for client in self.clients.drain(..) {
            client.outbox.close();
        }
        first
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulator::HELD_MAX;
    use crate::outbox::Batch;

    const SIZE: Size = Size { cols: 40, rows: 10 };

    fn delivered(mirror: &mut Mirror, outbox: &Outbox) -> Vec<u8> {
        match outbox.next() {
            Batch::Resync => mirror.snapshot_for(outbox),
            Batch::Data(bytes) => bytes,
            Batch::Closed => Vec::new(),
        }
    }

    #[test]
    fn a_client_that_arrives_inside_a_long_sequence_starts_after_it() {
        let mut mirror = Mirror::new(SIZE);
        let earlier = mirror.subscribe(100).unwrap();
        let mut seen = delivered(&mut mirror, &earlier);
        let unfinished = format!("shown\x1b]52;c;{}", "A".repeat(2 * HELD_MAX));
        let mut rest = unfinished.as_bytes();
        while !rest.is_empty() {
            rest = &rest[mirror.absorb(rest)..];
        }
        let late = mirror.subscribe(100).unwrap();
        let mut viewer = vt100::Parser::new(10.try_into().unwrap(), 40.try_into().unwrap(), 0);
        viewer.process(&delivered(&mut mirror, &late));
        let ending = b"AAAA\x07 and after";
        let mut rest = &ending[..];
        while !rest.is_empty() {
            rest = &rest[mirror.absorb(rest)..];
        }
        assert_eq!(delivered(&mut mirror, &late), b" and after");
        seen.extend(delivered(&mut mirror, &earlier));
        assert!(seen.ends_with(b"AAAA\x07 and after"));
        assert!(seen.len() > unfinished.len());
    }

    #[test]
    fn a_closed_tab_takes_no_client() {
        let mut mirror = Mirror::new(SIZE);
        let outbox = mirror.subscribe(100).unwrap();
        assert!(mirror.close());
        assert!(!mirror.close());
        assert!(mirror.subscribe(100).is_none());
        assert_eq!(outbox.next(), Batch::Resync);
        mirror.snapshot_for(&outbox);
        assert_eq!(outbox.next(), Batch::Closed);
    }

    #[test]
    fn a_slow_client_sees_the_end_of_a_tab_that_closes() {
        let mut mirror = Mirror::new(SIZE);
        let slow = mirror.subscribe(100).unwrap();
        let first = mirror.subscribe(100).unwrap();
        delivered(&mut mirror, &slow);
        let flood = "x".repeat(crate::outbox::QUEUE_MAX + 1);
        let mut rest = flood.as_bytes();
        while !rest.is_empty() {
            rest = &rest[mirror.absorb(rest)..];
        }
        mirror.absorb(b"\r\nlast words");
        mirror.close();
        for outbox in [slow, first] {
            let end = String::from_utf8(delivered(&mut mirror, &outbox)).unwrap();
            assert!(end.contains("last words"), "{end:?}");
            assert_eq!(outbox.next(), Batch::Closed);
        }
    }
}
