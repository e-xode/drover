use std::io::{Read, Write};

use crate::noise::{Noise, Verifier};
use crate::sys;

const CHUNK: usize = 65536;

pub fn source(size: u64) -> i32 {
    let mut output = sys::raw_stdout();
    let mut noise = Noise::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut left = size;
    while left > 0 {
        let count = left.min(CHUNK as u64) as usize;
        noise.fill(&mut buffer[..count]);
        if let Err(error) = output.write_all(&buffer[..count]) {
            eprintln!("source stopped {} bytes early: {error}", left);
            return 1;
        }
        left -= count as u64;
    }
    0
}

pub fn sink(size: u64) -> i32 {
    let mut input = sys::raw_stdin();
    let mut check = Verifier::new();
    let mut buffer = vec![0u8; CHUNK];
    while check.mismatch.is_none() {
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => check.feed(&buffer[..count]),
            Err(error) => {
                eprintln!("sink input not read: {error}");
                break;
            }
        }
    }
    let mismatch = check
        .mismatch
        .map(|offset| offset.to_string())
        .unwrap_or_else(|| "none".to_string());
    println!("sink bytes={} first_mismatch={mismatch}", check.count);
    i32::from(check.count != size || check.mismatch.is_some())
}

pub fn echo() -> i32 {
    let mut input = sys::raw_stdin();
    let mut output = sys::raw_stdout();
    let mut buffer = vec![0u8; CHUNK];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => return 0,
            Ok(count) => {
                if let Err(error) = output.write_all(&buffer[..count]) {
                    eprintln!("echo output not written: {error}");
                    return 1;
                }
            }
            Err(error) => {
                eprintln!("echo input not read: {error}");
                return 1;
            }
        }
    }
}
