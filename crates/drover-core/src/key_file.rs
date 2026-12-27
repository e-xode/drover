use crate::error::CoreError;
use russh::keys::{decode_secret_key, Algorithm, PrivateKey};
use serde::Serialize;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const MAX_KEY_FILE: u64 = 64 * 1024;
const COMMENT_MAX: usize = 64;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCandidate {
    pub name: String,
    pub path: String,
    pub encrypted: bool,
}

pub fn candidates(ssh_dir: &Path) -> Vec<KeyCandidate> {
    let Ok(entries) = std::fs::read_dir(ssh_dir) else {
        return Vec::new();
    };
    let mut found: Vec<KeyCandidate> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| candidate(&entry.path()))
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn candidate(path: &Path) -> Option<KeyCandidate> {
    let text = read_text(path).ok()?;
    looks_private(&text).then(|| KeyCandidate {
        name: file_name(path),
        path: path.display().to_string(),
        encrypted: is_encrypted(&text),
    })
}

pub fn resolve_path(input: &str, home: &Path) -> PathBuf {
    let unquoted = input.trim().trim_matches('"').trim();
    match unquoted
        .strip_prefix("~/")
        .or_else(|| unquoted.strip_prefix("~\\"))
    {
        Some(rest) => home.join(rest),
        None => PathBuf::from(unquoted),
    }
}

pub fn read_key(path: &Path, passphrase: Option<&str>) -> Result<PrivateKey, CoreError> {
    let text = read_text(path)?;
    if !looks_private(&text) {
        return Err(CoreError::KeyFileUnsupported);
    }
    let encrypted = is_encrypted(&text);
    let passphrase = passphrase.filter(|value| encrypted && !value.is_empty());
    if encrypted && passphrase.is_none() {
        return Err(CoreError::KeyFileLocked);
    }
    let mut key = decode_secret_key(&text, passphrase).map_err(|_| {
        if encrypted {
            CoreError::BadPassphrase
        } else {
            CoreError::KeyFileUnsupported
        }
    })?;
    if !matches!(
        key.algorithm(),
        Algorithm::Ed25519 | Algorithm::Ecdsa { .. } | Algorithm::Rsa { .. }
    ) {
        return Err(CoreError::KeyFileUnsupported);
    }
    let comment = clean_comment(key.comment().as_ref(), &file_name(path));
    key.set_comment(comment);
    Ok(key)
}

fn read_text(path: &Path) -> Result<Zeroizing<String>, CoreError> {
    let metadata = std::fs::metadata(path).map_err(|_| CoreError::KeyFileUnreadable)?;
    if !metadata.is_file() {
        return Err(CoreError::KeyFileUnreadable);
    }
    if metadata.len() > MAX_KEY_FILE {
        return Err(CoreError::KeyFileUnsupported);
    }
    let bytes = Zeroizing::new(std::fs::read(path).map_err(|_| CoreError::KeyFileUnreadable)?);
    let text = std::str::from_utf8(&bytes).map_err(|_| CoreError::KeyFileUnsupported)?;
    Ok(Zeroizing::new(
        text.trim_start_matches('\u{feff}').to_string(),
    ))
}

fn looks_private(text: &str) -> bool {
    let start = text.trim_start();
    start.starts_with("PuTTY-User-Key-File-")
        || (start.starts_with("-----BEGIN ") && start.contains("PRIVATE KEY-----"))
}

fn is_encrypted(text: &str) -> bool {
    if let Ok(key) = PrivateKey::from_openssh(text.as_bytes()) {
        return key.is_encrypted();
    }
    if text.trim_start().starts_with("PuTTY-User-Key-File-") {
        return text
            .lines()
            .filter_map(|line| line.strip_prefix("Encryption:"))
            .any(|value| value.trim() != "none");
    }
    text.contains("ENCRYPTED")
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn clean_comment(comment: &str, fallback: &str) -> String {
    let printable = |value: &str| -> String {
        value
            .chars()
            .filter(|c| c.is_ascii_graphic() || *c == ' ')
            .take(COMMENT_MAX)
            .collect()
    };
    let cleaned = printable(comment);
    if cleaned.trim().is_empty() {
        printable(fallback)
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::keys::ssh_key::LineEnding;

    fn generated() -> PrivateKey {
        PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
    }

    #[test]
    fn keys_of_a_directory_are_listed_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let clear = generated();
        let protected = generated()
            .encrypt(&mut rand::rng(), "file passphrase")
            .unwrap();
        let clear_path = dir.path().join("id_clear");
        let protected_path = dir.path().join("id_protected");
        std::fs::write(&clear_path, &*clear.to_openssh(LineEnding::LF).unwrap()).unwrap();
        std::fs::write(
            &protected_path,
            &*protected.to_openssh(LineEnding::CRLF).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("id_clear.pub"),
            clear.public_key().to_openssh().unwrap(),
        )
        .unwrap();

        let found = candidates(dir.path());
        let summary: Vec<_> = found
            .iter()
            .map(|c| (c.name.as_str(), c.encrypted))
            .collect();
        assert_eq!(summary, [("id_clear", false), ("id_protected", true)]);

        let read = read_key(&clear_path, None).unwrap();
        assert_eq!(read.public_key().key_data(), clear.public_key().key_data());
        assert_eq!(read.comment().to_string(), "id_clear");
        assert!(matches!(
            read_key(&protected_path, None),
            Err(CoreError::KeyFileLocked)
        ));
        assert!(matches!(
            read_key(&protected_path, Some("wrong")),
            Err(CoreError::BadPassphrase)
        ));
        assert!(read_key(&protected_path, Some("file passphrase")).is_ok());
        assert!(matches!(
            read_key(&dir.path().join("id_clear.pub"), None),
            Err(CoreError::KeyFileUnsupported)
        ));
        assert!(matches!(
            read_key(&dir.path().join("absent"), None),
            Err(CoreError::KeyFileUnreadable)
        ));
        assert!(matches!(
            read_key(dir.path(), None),
            Err(CoreError::KeyFileUnreadable)
        ));
    }

    #[test]
    fn pasted_paths_are_understood() {
        let home = Path::new("/home/dev");
        assert_eq!(
            resolve_path(" \"/keys/id_rsa\" ", home),
            PathBuf::from("/keys/id_rsa")
        );
        assert_eq!(
            resolve_path("~/.ssh/id_rsa", home),
            home.join(".ssh/id_rsa")
        );
    }
}
