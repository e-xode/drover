pub struct Noise {
    state: u64,
    position: u64,
    word: [u8; 8],
}

impl Noise {
    pub fn new() -> Self {
        Noise {
            state: 0x9e37_79b9_7f4a_7c15,
            position: 0,
            word: [0; 8],
        }
    }

    fn next(&mut self) -> u8 {
        let position = self.position;
        self.position += 1;
        if position < 256 {
            return position as u8;
        }
        let slot = (position % 8) as usize;
        if slot == 0 {
            self.state ^= self.state << 13;
            self.state ^= self.state >> 7;
            self.state ^= self.state << 17;
            self.word = self.state.to_le_bytes();
        }
        self.word[slot]
    }

    pub fn fill(&mut self, buffer: &mut [u8]) {
        for byte in buffer {
            *byte = self.next();
        }
    }
}

pub struct Verifier {
    noise: Noise,
    pub count: u64,
    pub mismatch: Option<u64>,
}

impl Verifier {
    pub fn new() -> Self {
        Verifier {
            noise: Noise::new(),
            count: 0,
            mismatch: None,
        }
    }

    pub fn feed(&mut self, data: &[u8]) {
        if self.mismatch.is_none() {
            for (offset, byte) in data.iter().enumerate() {
                if *byte != self.noise.next() {
                    self.mismatch = Some(self.count + offset as u64);
                    break;
                }
            }
        }
        self.count += data.len() as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifier_accepts_the_stream_in_any_chunking() {
        let mut data = vec![0u8; 100_000];
        Noise::new().fill(&mut data);
        assert!((0..=255u8).all(|value| data[..256].contains(&value)));
        let mut check = Verifier::new();
        for chunk in data.chunks(777) {
            check.feed(chunk);
        }
        assert_eq!((check.count, check.mismatch), (100_000, None));
    }

    #[test]
    fn verifier_finds_the_first_changed_byte() {
        let mut data = vec![0u8; 5000];
        Noise::new().fill(&mut data);
        data[4321] ^= 1;
        let mut check = Verifier::new();
        check.feed(&data);
        assert_eq!(check.mismatch, Some(4321));
    }
}
