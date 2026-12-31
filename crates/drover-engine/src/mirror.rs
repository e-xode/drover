use crate::emulator::Emulator;
use crate::outbox::Outbox;
use crate::protocol::Size;
use std::sync::Arc;

pub(crate) struct Subscriber {
    outbox: Arc<Outbox>,
    size: Size,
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

    pub fn subscribe(&mut self, history: usize, size: Size) -> Option<Arc<Outbox>> {
        if self.closed {
            return None;
        }
        let outbox = Arc::new(Outbox::new(history));
        self.clients.push(Subscriber {
            outbox: outbox.clone(),
            size,
            muted: false,
        });
        Some(outbox)
    }

    pub fn unsubscribe(&mut self, outbox: &Arc<Outbox>) {
        self.clients
            .retain(|client| !Arc::ptr_eq(&client.outbox, outbox));
        outbox.close();
    }

    pub fn latest(&mut self, outbox: &Outbox, size: Option<Size>) {
        let place = self
            .clients
            .iter()
            .position(|client| std::ptr::eq(&*client.outbox, outbox));
        if let Some(place) = place {
            let mut client = self.clients.remove(place);
            client.size = size.unwrap_or(client.size);
            self.clients.push(client);
        }
    }

    pub fn fit(&mut self) -> Option<Size> {
        let size = self.clients.last()?.size;
        self.emulator.resize(size).then_some(size)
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
    const WIDE: Size = Size {
        cols: 200,
        rows: 50,
    };
    const NARROW: Size = Size { cols: 45, rows: 30 };
    const TURNED: Size = Size { cols: 90, rows: 20 };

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
        let earlier = mirror.subscribe(100, SIZE).unwrap();
        let mut seen = delivered(&mut mirror, &earlier);
        let unfinished = format!("shown\x1b]52;c;{}", "A".repeat(2 * HELD_MAX));
        let mut rest = unfinished.as_bytes();
        while !rest.is_empty() {
            rest = &rest[mirror.absorb(rest)..];
        }
        let late = mirror.subscribe(100, SIZE).unwrap();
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
        let outbox = mirror.subscribe(100, SIZE).unwrap();
        assert!(mirror.close());
        assert!(!mirror.close());
        assert!(mirror.subscribe(100, SIZE).is_none());
        assert_eq!(outbox.next(), Batch::Resync);
        mirror.snapshot_for(&outbox);
        assert_eq!(outbox.next(), Batch::Closed);
    }

    #[test]
    fn a_slow_client_sees_the_end_of_a_tab_that_closes() {
        let mut mirror = Mirror::new(SIZE);
        let slow = mirror.subscribe(100, SIZE).unwrap();
        let first = mirror.subscribe(100, SIZE).unwrap();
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

    #[test]
    fn the_latest_client_gives_its_size_and_one_that_leaves_gives_it_back() {
        let mut mirror = Mirror::new(SIZE);
        assert_eq!(mirror.fit(), None);
        let wide = mirror.subscribe(100, WIDE).unwrap();
        assert_eq!(mirror.fit(), Some(WIDE));
        let narrow = mirror.subscribe(100, NARROW).unwrap();
        assert_eq!(mirror.fit(), Some(NARROW));
        mirror.latest(&wide, None);
        assert_eq!(mirror.fit(), Some(WIDE));
        assert_eq!(mirror.fit(), None);
        mirror.latest(&narrow, Some(TURNED));
        assert_eq!(mirror.fit(), Some(TURNED));
        mirror.unsubscribe(&narrow);
        assert_eq!(mirror.fit(), Some(WIDE));
    }

    #[test]
    fn the_size_goes_back_to_the_client_that_was_active_before_the_one_that_leaves() {
        let mut mirror = Mirror::new(SIZE);
        let first = mirror.subscribe(100, WIDE).unwrap();
        let second = mirror.subscribe(100, TURNED).unwrap();
        let third = mirror.subscribe(100, NARROW).unwrap();
        mirror.latest(&first, None);
        mirror.latest(&third, None);
        mirror.fit();
        mirror.unsubscribe(&third);
        assert_eq!(mirror.fit(), Some(WIDE));
        mirror.unsubscribe(&first);
        assert_eq!(mirror.fit(), Some(TURNED));
        mirror.unsubscribe(&second);
        assert_eq!(mirror.fit(), None);
    }

    #[test]
    fn a_client_that_only_watches_or_has_left_takes_no_size() {
        let mut mirror = Mirror::new(SIZE);
        let watching = mirror.subscribe(100, WIDE).unwrap();
        let typing = mirror.subscribe(100, NARROW).unwrap();
        mirror.fit();
        delivered(&mut mirror, &watching);
        mirror.absorb(b"output a passive client receives");
        assert_eq!(mirror.fit(), None);
        mirror.unsubscribe(&watching);
        mirror.latest(&watching, Some(TURNED));
        assert_eq!(mirror.fit(), None);
        mirror.unsubscribe(&typing);
        assert_eq!(mirror.fit(), None);
    }
}
