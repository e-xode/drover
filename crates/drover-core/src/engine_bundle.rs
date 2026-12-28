use crate::error::CoreError;

#[derive(Clone, Copy)]
pub struct BundledEngine {
    pub system: &'static str,
    pub version: &'static str,
    pub binary: &'static [u8],
    pub sha256: &'static str,
}

#[cfg(feature = "bundled-engine")]
mod carried {
    const DIGEST_LENGTH: usize = 64;
    const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];

    pub const SYSTEM: &str = "Linux x86_64";
    pub const BINARY: &[u8] = include_bytes!(concat!(
        env!("DROVER_ENGINE_DIR"),
        "/drover-engine-linux-x86_64"
    ));
    const CHECKSUM_LINE: &str = include_str!(concat!(
        env!("DROVER_ENGINE_DIR"),
        "/drover-engine-linux-x86_64.sha256"
    ));

    const fn starts_with_digest(line: &[u8]) -> bool {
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

    const fn is_elf(binary: &[u8]) -> bool {
        binary.len() > ELF_MAGIC.len()
            && binary[0] == ELF_MAGIC[0]
            && binary[1] == ELF_MAGIC[1]
            && binary[2] == ELF_MAGIC[2]
            && binary[3] == ELF_MAGIC[3]
    }

    const _: () = assert!(is_elf(BINARY), "the session engine is not a Linux binary");
    const _: () = assert!(
        starts_with_digest(CHECKSUM_LINE.as_bytes()),
        "the checksum of the session engine is not a SHA-256"
    );

    pub fn sha256() -> &'static str {
        CHECKSUM_LINE.split_at(DIGEST_LENGTH).0
    }
}

#[cfg(feature = "bundled-engine")]
pub fn bundled_engine() -> Result<BundledEngine, CoreError> {
    Ok(BundledEngine {
        system: carried::SYSTEM,
        version: env!("CARGO_PKG_VERSION"),
        binary: carried::BINARY,
        sha256: carried::sha256(),
    })
}

#[cfg(not(feature = "bundled-engine"))]
pub fn bundled_engine() -> Result<BundledEngine, CoreError> {
    Err(CoreError::EngineNotBundled)
}

pub fn bundled_engine_for(system: &str) -> Result<BundledEngine, CoreError> {
    bundled_engine().and_then(|engine| {
        if engine.system == system {
            Ok(engine)
        } else {
            Err(CoreError::EngineNotBundled)
        }
    })
}

pub fn bundled_system() -> Option<&'static str> {
    bundled_engine().ok().map(|engine| engine.system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "bundled-engine"))]
    #[test]
    fn a_build_without_the_engine_says_so() {
        let Err(error) = bundled_engine() else {
            panic!("this build carries an engine");
        };
        assert_eq!(error.code(), "engine_not_bundled");
        assert!(bundled_engine_for("Linux x86_64").is_err());
    }

    #[cfg(feature = "bundled-engine")]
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
        assert_eq!(engine.system, "Linux x86_64");
        assert!(engine.binary.starts_with(b"\x7fELF"));
        assert_eq!(sha256_of(engine.binary), engine.sha256);
        assert!(bundled_engine_for("Linux x86_64").is_ok());
        let other = bundled_engine_for("Windows x86_64").err();
        assert_eq!(other.map(|error| error.code()), Some("engine_not_bundled"));
    }
}
