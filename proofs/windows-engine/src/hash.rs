const PRIMES: [u32; 64] = [
    2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97,
    101, 103, 107, 109, 113, 127, 131, 137, 139, 149, 151, 157, 163, 167, 173, 179, 181, 191, 193,
    197, 199, 211, 223, 227, 229, 233, 239, 241, 251, 257, 263, 269, 271, 277, 281, 283, 293, 307,
    311,
];

fn fraction_bits(value: f64) -> u32 {
    ((value - value.floor()) * 4_294_967_296.0) as u32
}

pub fn sha256(data: &[u8]) -> String {
    let mut state = [0u32; 8];
    for (slot, prime) in state.iter_mut().zip(PRIMES) {
        *slot = fraction_bits(f64::from(prime).sqrt());
    }
    let mut constants = [0u32; 64];
    for (slot, prime) in constants.iter_mut().zip(PRIMES) {
        *slot = fraction_bits(f64::from(prime).cbrt());
    }
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in message.as_chunks::<64>().0 {
        let mut words = [0u32; 64];
        for (index, bytes) in block.as_chunks::<4>().0.iter().enumerate() {
            words[index] = u32::from_be_bytes(*bytes);
        }
        for index in 16..64 {
            let low = words[index - 15];
            let high = words[index - 2];
            let first = low.rotate_right(7) ^ low.rotate_right(18) ^ (low >> 3);
            let second = high.rotate_right(17) ^ high.rotate_right(19) ^ (high >> 10);
            words[index] = words[index - 16]
                .wrapping_add(first)
                .wrapping_add(words[index - 7])
                .wrapping_add(second);
        }
        let mut work = state;
        for index in 0..64 {
            let [a, b, c, d, e, f, g, h] = work;
            let mix = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let left = h
                .wrapping_add(mix)
                .wrapping_add(choice)
                .wrapping_add(constants[index])
                .wrapping_add(words[index]);
            let blend = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let right = blend.wrapping_add(majority);
            work = [
                left.wrapping_add(right),
                a,
                b,
                c,
                d.wrapping_add(left),
                e,
                f,
                g,
            ];
        }
        for (slot, value) in state.iter_mut().zip(work) {
            *slot = slot.wrapping_add(value);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

pub fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in data.chunks(3) {
        let group = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let bits = u32::from(group[0]) << 16 | u32::from(group[1]) << 8 | u32::from(group[2]);
        for position in 0..4 {
            if position <= chunk.len() {
                text.push(ALPHABET[(bits >> (18 - 6 * position) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

pub fn tar_archive(path: &str, data: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];
    header[..path.len()].copy_from_slice(path.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].copy_from_slice(b"        ");
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut archive = header.to_vec();
    archive.extend_from_slice(data);
    archive.resize(archive.len().div_ceil(512) * 512 + 1024, 0);
    archive
}

pub fn encoded_script(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64(&bytes)
}

pub fn escape(data: &[u8], limit: usize) -> String {
    let mut text = String::new();
    for byte in data.iter().take(limit) {
        match byte {
            b'\\' => text.push_str("\\\\"),
            0x20..=0x7e => text.push(*byte as char),
            _ => text.push_str(&format!("\\x{byte:02x}")),
        }
    }
    if data.len() > limit {
        text.push_str(&format!("...({} bytes)", data.len()));
    }
    text
}

pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256(&[b'a'; 1000]),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }

    #[test]
    fn tar_archive_is_read_by_tar() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let folder = std::env::temp_dir().join(format!("proof-tar-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let data: Vec<u8> = (0..70_001u32).map(|value| (value % 251) as u8).collect();
        let mut tar = Command::new("tar")
            .args(["-xf", "-"])
            .current_dir(&folder)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        tar.stdin
            .take()
            .unwrap()
            .write_all(&tar_archive("a/b/file.bin", &data))
            .unwrap();
        assert!(tar.wait().unwrap().success());
        assert_eq!(std::fs::read(folder.join("a/b/file.bin")).unwrap(), data);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encoded_script("$a"), "JABhAA==");
    }
}
