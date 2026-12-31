pub const SAMPLE_RATE: u32 = 16_000;
pub(crate) const HEADER: usize = 44;
const SAMPLE_BYTES: u16 = 2;
pub(crate) const BYTES_PER_SECOND: usize = SAMPLE_RATE as usize * SAMPLE_BYTES as usize;

pub fn encode(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * usize::from(SAMPLE_BYTES)) as u32;
    let mut wav = Vec::with_capacity(HEADER + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(data + HEADER as u32 - 8).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * u32::from(SAMPLE_BYTES)).to_le_bytes());
    wav.extend_from_slice(&SAMPLE_BYTES.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_BYTES * 8).to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_mono_16_bit_16_khz_file() {
        let wav = encode(&[1, -2, 3]);
        let number =
            |at: usize| u32::from_le_bytes([wav[at], wav[at + 1], wav[at + 2], wav[at + 3]]);
        assert_eq!(wav.len(), HEADER + 6);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(number(4), 42);
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(&wav[20..24], [1, 0, 1, 0]);
        assert_eq!(number(24), SAMPLE_RATE);
        assert_eq!(number(28), 32_000);
        assert_eq!(&wav[32..40], [2, 0, 16, 0, b'd', b'a', b't', b'a']);
        assert_eq!(number(40), 6);
        assert_eq!(&wav[44..], [1, 0, 254, 255, 3, 0]);
    }
}
