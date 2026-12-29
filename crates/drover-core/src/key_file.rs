use crate::error::CoreError;
use crate::keys::fingerprint_of;
use rand::RngExt;
use russh::keys::{decode_secret_key, Algorithm, PrivateKey};
use serde::Serialize;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

pub const MAX_KEY_FILE: u64 = 64 * 1024;
const COMMENT_MAX: usize = 64;
const PICKED_PREFIX: &str = "picked:";
const PICKED_FALLBACK: &str = "key";
const TOKEN_BYTES: usize = 16;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyPick {
    pub path: String,
    pub name: String,
    pub encrypted: bool,
    pub algorithm: Option<String>,
    pub fingerprint: Option<String>,
}

pub struct PickedKey {
    token: String,
    name: String,
    text: Zeroizing<String>,
}

impl PickedKey {
    pub fn new(bytes: Zeroizing<Vec<u8>>, hint: &str) -> Result<Self, CoreError> {
        let text = key_text(&bytes)?;
        if !looks_private(&text) {
            return Err(CoreError::KeyFileUnsupported);
        }
        let token: String = rand::rng()
            .random::<[u8; TOKEN_BYTES]>()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let public = PrivateKey::from_openssh(text.as_bytes()).ok();
        let comment = public
            .as_ref()
            .map(|key| clean_comment(key.comment().as_ref(), ""))
            .unwrap_or_default();
        let segment = last_segment(hint);
        let name = [comment.as_str(), segment.as_str(), PICKED_FALLBACK]
            .into_iter()
            .map(|candidate| clean_comment(candidate, ""))
            .find(|candidate| !candidate.trim().is_empty())
            .unwrap_or_default();
        Ok(Self { token, name, text })
    }

    pub fn describe(&self) -> KeyPick {
        let public = PrivateKey::from_openssh(self.text.as_bytes()).ok();
        KeyPick {
            path: format!("{PICKED_PREFIX}{}", self.token),
            name: self.name.clone(),
            encrypted: is_encrypted(&self.text),
            algorithm: public.as_ref().map(|key| key.algorithm().to_string()),
            fingerprint: public.as_ref().map(|key| fingerprint_of(key.public_key())),
        }
    }

    pub fn is_named_by(&self, path: &str) -> bool {
        path.strip_prefix(PICKED_PREFIX) == Some(self.token.as_str())
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn read(&self, passphrase: Option<&str>) -> Result<PrivateKey, CoreError> {
        parse_key(&self.text, &self.name, passphrase)
    }
}

fn last_segment(hint: &str) -> String {
    let decoded = percent_decoded(hint);
    decoded
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

fn percent_decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let escaped = (first == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match escaped {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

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
    parse_key(&read_text(path)?, &file_name(path), passphrase)
}

fn parse_key(
    text: &str,
    fallback: &str,
    passphrase: Option<&str>,
) -> Result<PrivateKey, CoreError> {
    if !looks_private(text) {
        return Err(CoreError::KeyFileUnsupported);
    }
    let encrypted = is_encrypted(text);
    let passphrase = passphrase.filter(|value| encrypted && !value.is_empty());
    if encrypted && passphrase.is_none() {
        return Err(CoreError::KeyFileLocked);
    }
    let mut key = decode_secret_key(text, passphrase).map_err(|_| {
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
    let comment = clean_comment(key.comment().as_ref(), fallback);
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
    key_text(&bytes)
}

fn key_text(bytes: &[u8]) -> Result<Zeroizing<String>, CoreError> {
    if bytes.len() as u64 > MAX_KEY_FILE {
        return Err(CoreError::KeyFileUnsupported);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| CoreError::KeyFileUnsupported)?;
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

    fn picked(text: &str, hint: &str) -> Result<PickedKey, CoreError> {
        PickedKey::new(Zeroizing::new(text.as_bytes().to_vec()), hint)
    }

    #[test]
    fn a_picked_key_reads_like_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut clear = generated();
        clear.set_comment("work laptop");
        let protected = generated()
            .encrypt(&mut rand::rng(), "file passphrase")
            .unwrap();
        let texts = [
            clear.to_openssh(LineEnding::LF).unwrap().to_string(),
            protected.to_openssh(LineEnding::CRLF).unwrap().to_string(),
        ];
        for (text, passphrase) in texts.iter().zip([None, Some("file passphrase")]) {
            let path = dir.path().join("id_file");
            std::fs::write(&path, text).unwrap();
            let from_file = read_key(&path, passphrase).unwrap();
            let pick =
                picked(text, "content://provider/document/primary%3AKeys%2Fid_file").unwrap();
            let from_pick = pick.read(passphrase).unwrap();
            assert_eq!(
                from_pick.public_key().key_data(),
                from_file.public_key().key_data()
            );
            assert_eq!(from_pick.comment(), from_file.comment());
            assert_eq!(pick.describe().encrypted, passphrase.is_some());
        }
    }

    #[test]
    fn a_picked_key_is_named_and_described_without_its_secret() {
        let mut clear = generated();
        clear.set_comment("work laptop");
        let text = clear.to_openssh(LineEnding::LF).unwrap();
        let named = picked(&text, "content://provider/document/42").unwrap();
        let shown = named.describe();
        assert_eq!(shown.name, "work laptop");
        assert_eq!(shown.algorithm.as_deref(), Some("ssh-ed25519"));
        assert_eq!(shown.fingerprint, Some(fingerprint_of(clear.public_key())));
        assert!(named.is_named_by(&shown.path));
        assert!(!named.is_named_by("picked:"));
        assert!(!named.is_named_by("/home/dev/.ssh/id_ed25519"));

        let bare = generated();
        let text = bare.to_openssh(LineEnding::LF).unwrap();
        let hinted = picked(
            &text,
            "content://provider/document/primary%3AKeys%2Fid_atelier",
        );
        assert_eq!(hinted.unwrap().describe().name, "id_atelier");
        assert_eq!(picked(&text, "").unwrap().describe().name, "key");
        let other = picked(&text, "").unwrap().describe().path;
        assert_ne!(other, picked(&text, "").unwrap().describe().path);

        let protected = generated()
            .encrypt(&mut rand::rng(), "file passphrase")
            .unwrap();
        let text = protected.to_openssh(LineEnding::LF).unwrap();
        let locked = picked(&text, "id_locked").unwrap();
        assert!(locked.describe().encrypted);
        assert!(locked.describe().fingerprint.is_some());
        assert!(matches!(locked.read(None), Err(CoreError::KeyFileLocked)));
        assert!(matches!(
            locked.read(Some("wrong")),
            Err(CoreError::BadPassphrase)
        ));
    }

    #[test]
    fn what_is_not_a_key_is_never_kept_as_a_pick() {
        let public = generated().public_key().to_openssh().unwrap();
        assert!(matches!(
            picked(&public, "id.pub"),
            Err(CoreError::KeyFileUnsupported)
        ));
        let text = generated().to_openssh(LineEnding::LF).unwrap();
        let padded = format!("{}{}", *text, " ".repeat(MAX_KEY_FILE as usize));
        assert!(matches!(
            picked(&padded, "id_large"),
            Err(CoreError::KeyFileUnsupported)
        ));
        assert!(matches!(
            PickedKey::new(Zeroizing::new(vec![0xff, 0xfe, 0x00]), "id_binary"),
            Err(CoreError::KeyFileUnsupported)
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
