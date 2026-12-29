use crate::error::CoreError;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const EARLIER_IDENTIFIER: &str = "dev.exode.drover";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Nothing,
    Moved,
    Kept,
}

fn holds_something(folder: &Path) -> Result<bool, CoreError> {
    match fs::read_dir(folder) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn remove_if_empty(folder: &Path) -> Result<(), CoreError> {
    match fs::remove_dir(folder) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

pub fn take_over(earlier: &Path, current: &Path) -> Result<Taken, CoreError> {
    if !holds_something(earlier)? {
        return Ok(Taken::Nothing);
    }
    if holds_something(current)? {
        return Ok(Taken::Kept);
    }
    remove_if_empty(current)?;
    fs::rename(earlier, current)?;
    Ok(Taken::Moved)
}

pub fn take_over_under(
    roots: impl IntoIterator<Item = PathBuf>,
    identifier: &str,
) -> Result<(), CoreError> {
    if identifier == EARLIER_IDENTIFIER {
        return Ok(());
    }
    for root in roots {
        take_over(&root.join(EARLIER_IDENTIFIER), &root.join(identifier))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURRENT: &str = "net.e-xode.drover";

    fn earlier_with(root: &Path, files: &[(&str, &str)]) -> PathBuf {
        let folder = root.join(EARLIER_IDENTIFIER);
        for (name, text) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        folder
    }

    #[test]
    fn the_folder_of_the_earlier_identifier_becomes_the_current_one() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(
            root.path(),
            &[
                ("device_key", "sealed"),
                ("device_key.storage", "passphrase"),
                (
                    "EBWebView/Default/Local Storage/leveldb/000003.log",
                    "folded",
                ),
            ],
        );
        let current = root.path().join(CURRENT);

        assert_eq!(take_over(&earlier, &current).unwrap(), Taken::Moved);

        assert!(!earlier.exists());
        assert_eq!(
            fs::read_to_string(current.join("device_key")).unwrap(),
            "sealed"
        );
        assert_eq!(
            fs::read_to_string(current.join("device_key.storage")).unwrap(),
            "passphrase"
        );
        assert_eq!(
            fs::read_to_string(current.join("EBWebView/Default/Local Storage/leveldb/000003.log"))
                .unwrap(),
            "folded"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_moved_key_file_keeps_its_rights() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);
        fs::set_permissions(
            earlier.join("device_key"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        let current = root.path().join(CURRENT);

        take_over(&earlier, &current).unwrap();

        let mode = fs::metadata(current.join("device_key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn an_empty_current_folder_does_not_hide_the_earlier_one() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);
        let current = root.path().join(CURRENT);
        fs::create_dir(&current).unwrap();

        assert_eq!(take_over(&earlier, &current).unwrap(), Taken::Moved);

        assert_eq!(
            fs::read_to_string(current.join("device_key")).unwrap(),
            "sealed"
        );
    }

    #[test]
    fn a_current_folder_in_use_is_never_replaced() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "older")]);
        let current = root.path().join(CURRENT);
        fs::create_dir(&current).unwrap();
        fs::write(current.join("device_key"), "newer").unwrap();

        assert_eq!(take_over(&earlier, &current).unwrap(), Taken::Kept);

        assert_eq!(
            fs::read_to_string(current.join("device_key")).unwrap(),
            "newer"
        );
        assert_eq!(
            fs::read_to_string(earlier.join("device_key")).unwrap(),
            "older"
        );
    }

    #[test]
    fn nothing_is_created_where_no_earlier_version_ran() {
        let root = tempfile::tempdir().unwrap();
        let earlier = root.path().join(EARLIER_IDENTIFIER);
        let current = root.path().join(CURRENT);

        assert_eq!(take_over(&earlier, &current).unwrap(), Taken::Nothing);
        fs::create_dir(&earlier).unwrap();
        assert_eq!(take_over(&earlier, &current).unwrap(), Taken::Nothing);

        assert!(!current.exists());
    }

    #[test]
    fn a_second_start_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);
        let current = root.path().join(CURRENT);
        take_over(&earlier, &current).unwrap();

        assert_eq!(take_over(&earlier, &current).unwrap(), Taken::Nothing);

        assert_eq!(
            fs::read_to_string(current.join("device_key")).unwrap(),
            "sealed"
        );
    }

    #[test]
    fn a_folder_that_cannot_be_moved_is_an_error_and_stays_whole() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);
        let current = root.path().join("missing").join(CURRENT);

        assert!(take_over(&earlier, &current).is_err());

        assert_eq!(
            fs::read_to_string(earlier.join("device_key")).unwrap(),
            "sealed"
        );
        assert!(!current.exists());
    }

    #[test]
    fn every_root_is_taken_over_and_one_listed_twice_is_harmless() {
        let roaming = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        earlier_with(roaming.path(), &[("device_key.storage", "keyring")]);
        earlier_with(local.path(), &[("EBWebView/state", "hidden")]);
        let roots = [
            roaming.path().to_path_buf(),
            local.path().to_path_buf(),
            local.path().to_path_buf(),
        ];

        take_over_under(roots, CURRENT).unwrap();

        assert_eq!(
            fs::read_to_string(roaming.path().join(CURRENT).join("device_key.storage")).unwrap(),
            "keyring"
        );
        assert_eq!(
            fs::read_to_string(local.path().join(CURRENT).join("EBWebView/state")).unwrap(),
            "hidden"
        );
        assert!(!roaming.path().join(EARLIER_IDENTIFIER).exists());
        assert!(!local.path().join(EARLIER_IDENTIFIER).exists());
    }

    #[test]
    fn an_application_still_under_the_earlier_identifier_moves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);

        take_over_under([root.path().to_path_buf()], EARLIER_IDENTIFIER).unwrap();

        assert_eq!(
            fs::read_to_string(earlier.join("device_key")).unwrap(),
            "sealed"
        );
    }
}
