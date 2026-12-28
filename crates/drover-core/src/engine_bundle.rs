use crate::error::CoreError;

pub const LINUX: &str = "Linux x86_64";
pub const WINDOWS: &str = "Windows x86_64";
pub const CONSOLE_PACKAGE: &str = "Microsoft.Windows.Console.ConPTY 1.25.261218001";
pub const CONSOLE_FILES: [(&str, &str); 2] = [
    (
        "conpty.dll",
        "0942fb3251d93a0da10fdb14a67addd841ed884fa2e3198edebcf11a226d6a12",
    ),
    (
        "OpenConsole.exe",
        "df8593637a0609b291633c5652bdf887b3d7375c2e68194f56a6593525744980",
    ),
];

#[derive(Clone, Copy)]
pub struct ConsoleFile {
    pub name: &'static str,
    pub binary: &'static [u8],
    pub sha256: &'static str,
}

#[derive(Clone, Copy)]
pub struct BundledEngine {
    pub system: &'static str,
    pub version: &'static str,
    pub binary: &'static [u8],
    pub sha256: &'static str,
    pub console: &'static [ConsoleFile],
}

#[cfg(any(test, feature = "bundled-engine", feature = "bundled-windows-engine"))]
mod file_type {
    pub const DIGEST_LENGTH: usize = 64;

    pub const fn starts_with_digest(line: &[u8]) -> bool {
        if line.len() < DIGEST_LENGTH {
            return false;
        }
        let mut index = 0;
        while index < DIGEST_LENGTH {
            if !matches!(line[index], b'0'..=b'9' | b'a'..=b'f') {
                return false;
            }
            index += 1;
        }
        true
    }

    const fn holds(binary: &[u8], at: usize, expected: &[u8]) -> bool {
        if binary.len() < at + expected.len() {
            return false;
        }
        let mut index = 0;
        while index < expected.len() {
            if binary[at + index] != expected[index] {
                return false;
            }
            index += 1;
        }
        true
    }

    #[cfg(any(test, feature = "bundled-engine"))]
    pub const fn is_elf(binary: &[u8]) -> bool {
        const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
        holds(binary, 0, &ELF_MAGIC)
    }

    #[cfg(any(test, feature = "bundled-windows-engine"))]
    pub const fn is_windows_x86_64(binary: &[u8]) -> bool {
        const DOS_MAGIC: [u8; 2] = *b"MZ";
        const PE_OFFSET_AT: usize = 0x3c;
        const PE_MAGIC: [u8; 4] = *b"PE\0\0";
        const X86_64: [u8; 2] = [0x64, 0x86];
        if !holds(binary, 0, &DOS_MAGIC) || binary.len() < PE_OFFSET_AT + 4 {
            return false;
        }
        let header = u32::from_le_bytes([
            binary[PE_OFFSET_AT],
            binary[PE_OFFSET_AT + 1],
            binary[PE_OFFSET_AT + 2],
            binary[PE_OFFSET_AT + 3],
        ]) as usize;
        if header > binary.len() {
            return false;
        }
        holds(binary, header, &PE_MAGIC) && holds(binary, header + PE_MAGIC.len(), &X86_64)
    }
}

#[cfg(feature = "bundled-engine")]
mod carried_linux {
    use super::file_type::{is_elf, starts_with_digest, DIGEST_LENGTH};
    use super::{BundledEngine, LINUX};

    const BINARY: &[u8] = include_bytes!(concat!(
        env!("DROVER_ENGINE_DIR"),
        "/drover-engine-linux-x86_64"
    ));
    const CHECKSUM_LINE: &str = include_str!(concat!(
        env!("DROVER_ENGINE_DIR"),
        "/drover-engine-linux-x86_64.sha256"
    ));

    const _: () = assert!(is_elf(BINARY), "the session engine is not a Linux binary");
    const _: () = assert!(
        starts_with_digest(CHECKSUM_LINE.as_bytes()),
        "the checksum of the session engine is not a SHA-256"
    );

    pub fn engine() -> BundledEngine {
        BundledEngine {
            system: LINUX,
            version: env!("CARGO_PKG_VERSION"),
            binary: BINARY,
            sha256: CHECKSUM_LINE.split_at(DIGEST_LENGTH).0,
            console: &[],
        }
    }
}

#[cfg(feature = "bundled-windows-engine")]
mod carried_windows {
    use super::file_type::{is_windows_x86_64, starts_with_digest, DIGEST_LENGTH};
    use super::{BundledEngine, ConsoleFile, CONSOLE_FILES, WINDOWS};

    const BINARY: &[u8] = include_bytes!(concat!(
        env!("DROVER_ENGINE_DIR"),
        "/drover-engine-windows-x86_64.exe"
    ));
    const CHECKSUM_LINE: &str = include_str!(concat!(
        env!("DROVER_ENGINE_DIR"),
        "/drover-engine-windows-x86_64.exe.sha256"
    ));

    const _: () = assert!(
        is_windows_x86_64(BINARY),
        "the Windows session engine is not a Windows x86_64 program"
    );
    const _: () = assert!(
        starts_with_digest(CHECKSUM_LINE.as_bytes()),
        "the checksum of the Windows session engine is not a SHA-256"
    );
    const CONSOLE: [ConsoleFile; 2] = [
        ConsoleFile {
            name: CONSOLE_FILES[0].0,
            binary: include_bytes!(concat!(env!("DROVER_ENGINE_DIR"), "/conpty.dll")),
            sha256: CONSOLE_FILES[0].1,
        },
        ConsoleFile {
            name: CONSOLE_FILES[1].0,
            binary: include_bytes!(concat!(env!("DROVER_ENGINE_DIR"), "/OpenConsole.exe")),
            sha256: CONSOLE_FILES[1].1,
        },
    ];
    const _: () = assert!(
        is_windows_x86_64(CONSOLE[0].binary) && is_windows_x86_64(CONSOLE[1].binary),
        "the console files of the Windows session engine are not Windows x86_64 programs"
    );

    pub fn engine() -> BundledEngine {
        BundledEngine {
            system: WINDOWS,
            version: env!("CARGO_PKG_VERSION"),
            binary: BINARY,
            sha256: CHECKSUM_LINE.split_at(DIGEST_LENGTH).0,
            console: &CONSOLE,
        }
    }
}

#[cfg(feature = "bundled-engine")]
fn for_linux() -> Option<BundledEngine> {
    Some(carried_linux::engine())
}

#[cfg(not(feature = "bundled-engine"))]
fn for_linux() -> Option<BundledEngine> {
    None
}

#[cfg(feature = "bundled-windows-engine")]
fn for_windows() -> Option<BundledEngine> {
    Some(carried_windows::engine())
}

#[cfg(not(feature = "bundled-windows-engine"))]
fn for_windows() -> Option<BundledEngine> {
    None
}

pub fn bundled_engines() -> Vec<BundledEngine> {
    [for_linux(), for_windows()].into_iter().flatten().collect()
}

pub fn bundled_engine_for(system: &str) -> Result<BundledEngine, CoreError> {
    bundled_engines()
        .into_iter()
        .find(|engine| engine.system == system)
        .ok_or(CoreError::EngineNotBundled)
}

pub fn bundled_engine() -> Result<BundledEngine, CoreError> {
    bundled_engine_for(LINUX)
}

pub fn bundled_system() -> Option<&'static str> {
    bundled_engine().ok().map(|engine| engine.system)
}

pub fn bundled_systems() -> Vec<&'static str> {
    bundled_engines()
        .into_iter()
        .map(|engine| engine.system)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::file_type::{is_elf, is_windows_x86_64, starts_with_digest};
    use super::*;

    const PE_HEADER_AT: usize = 0x80;

    fn windows_program(machine: [u8; 2]) -> Vec<u8> {
        let mut program = vec![0u8; PE_HEADER_AT + 6];
        program[..2].copy_from_slice(b"MZ");
        program[0x3c..0x40].copy_from_slice(&(PE_HEADER_AT as u32).to_le_bytes());
        program[PE_HEADER_AT..PE_HEADER_AT + 4].copy_from_slice(b"PE\0\0");
        program[PE_HEADER_AT + 4..].copy_from_slice(&machine);
        program
    }

    #[test]
    fn only_a_windows_x86_64_program_passes_for_the_windows_engine() {
        let program = windows_program([0x64, 0x86]);
        assert!(is_windows_x86_64(&program));
        assert!(!is_elf(&program));

        assert!(!is_windows_x86_64(&windows_program([0x64, 0xaa])));
        assert!(!is_windows_x86_64(&windows_program([0x4c, 0x01])));
        assert!(!is_windows_x86_64(&program[..program.len() - 1]));
        assert!(!is_windows_x86_64(b"MZ"));
        assert!(!is_windows_x86_64(
            b"\x7fELF and the rest of a Linux binary"
        ));
        assert!(!is_windows_x86_64(&[]));

        let mut elsewhere = program.clone();
        elsewhere[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!is_windows_x86_64(&elsewhere));

        let mut renamed = program;
        renamed[PE_HEADER_AT] = b'N';
        assert!(!is_windows_x86_64(&renamed));
    }

    #[test]
    fn a_checksum_line_starts_with_a_lowercase_sha256() {
        let digest = "0123456789abcdef".repeat(4);
        assert!(starts_with_digest(
            format!("{digest} *engine.exe").as_bytes()
        ));
        assert!(!starts_with_digest(&digest.as_bytes()[1..]));
        assert!(!starts_with_digest(digest.to_uppercase().as_bytes()));
    }

    #[test]
    fn the_console_files_are_pinned_where_they_are_fetched() {
        let script = include_str!("../../../scripts/fetch-conpty.ps1");
        let (_, version) = CONSOLE_PACKAGE.split_once(' ').unwrap();
        assert!(script.contains(&format!("$Version = '{version}'")));
        for (name, digest) in CONSOLE_FILES {
            assert!(starts_with_digest(digest.as_bytes()) && digest.len() == 64);
            let pinned = format!("Name = '{name}'");
            let line = script.lines().find(|line| line.contains(&pinned)).unwrap();
            assert!(line.contains(&format!("Digest = '{digest}'")), "{line}");
        }
    }

    #[cfg(not(any(feature = "bundled-engine", feature = "bundled-windows-engine")))]
    #[test]
    fn a_build_without_the_engine_says_so() {
        let Err(error) = bundled_engine() else {
            panic!("this build carries an engine");
        };
        assert_eq!(error.code(), "engine_not_bundled");
        assert!(bundled_engine_for(LINUX).is_err());
        assert!(bundled_engine_for(WINDOWS).is_err());
        assert!(bundled_systems().is_empty());
        assert_eq!(bundled_system(), None);
    }

    #[cfg(any(feature = "bundled-engine", feature = "bundled-windows-engine"))]
    fn sha256_of(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[cfg(feature = "bundled-engine")]
    #[test]
    fn the_bundled_engine_matches_its_checksum() {
        let Ok(engine) = bundled_engine() else {
            panic!("this build carries no engine");
        };
        assert_eq!(engine.system, LINUX);
        assert!(engine.binary.starts_with(b"\x7fELF"));
        assert_eq!(sha256_of(engine.binary), engine.sha256);
        assert!(engine.console.is_empty());
        assert_eq!(bundled_system(), Some(LINUX));
        assert_eq!(bundled_systems().first(), Some(&LINUX));
    }

    #[cfg(all(feature = "bundled-engine", not(feature = "bundled-windows-engine")))]
    #[test]
    fn a_build_with_the_linux_engine_alone_carries_nothing_for_windows() {
        assert_eq!(bundled_systems(), [LINUX]);
        let other = bundled_engine_for(WINDOWS).err();
        assert_eq!(other.map(|error| error.code()), Some("engine_not_bundled"));
    }

    #[cfg(feature = "bundled-windows-engine")]
    #[test]
    fn the_bundled_windows_engine_matches_its_checksum() {
        let Ok(engine) = bundled_engine_for(WINDOWS) else {
            panic!("this build carries no Windows engine");
        };
        assert!(is_windows_x86_64(engine.binary));
        assert_eq!(sha256_of(engine.binary), engine.sha256);
        assert!(bundled_systems().contains(&WINDOWS));
    }

    #[cfg(feature = "bundled-windows-engine")]
    #[test]
    fn the_bundled_console_files_are_the_pinned_ones() {
        let Ok(engine) = bundled_engine_for(WINDOWS) else {
            panic!("this build carries no Windows engine");
        };
        let carried: Vec<(&str, String)> = engine
            .console
            .iter()
            .map(|file| (file.name, sha256_of(file.binary)))
            .collect();
        let pinned: Vec<(&str, String)> = CONSOLE_FILES
            .iter()
            .map(|(name, digest)| (*name, digest.to_string()))
            .collect();
        assert_eq!(carried, pinned);
        for file in engine.console {
            assert_eq!(file.sha256, sha256_of(file.binary));
            println!(
                "{CONSOLE_PACKAGE}: {} {} bytes {}",
                file.name,
                file.binary.len(),
                file.sha256
            );
        }
    }
}
