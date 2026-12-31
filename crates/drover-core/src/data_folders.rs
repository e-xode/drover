use crate::trial;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

pub const EARLIER_IDENTIFIER: &str = "dev.exode.drover";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    Current,
    Earlier,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Settled {
    pub home: Home,
    pub remarks: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Patience {
    pub attempts: u32,
    pub pause: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    Nothing,
    Moved,
    Kept,
}

fn holds_something(folder: &Path) -> io::Result<bool> {
    match fs::read_dir(folder) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(false)
        }
        Err(err) => Err(err),
    }
}

fn in_use(folder: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(folder) {
        Ok(metadata) if metadata.is_dir() => holds_something(folder),
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

fn remove_if_empty(folder: &Path) -> io::Result<()> {
    match fs::remove_dir(folder) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn insisting(patience: Patience, mut attempt: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut left = patience.attempts;
    loop {
        match attempt() {
            Err(_) if left > 1 => {
                left -= 1;
                thread::sleep(patience.pause);
            }
            outcome => return outcome,
        }
    }
}

fn take_over(
    earlier: &Path,
    current: &Path,
    rename: &mut impl FnMut(&Path, &Path) -> io::Result<()>,
) -> io::Result<Taken> {
    if !holds_something(earlier)? {
        return Ok(Taken::Nothing);
    }
    if in_use(current)? {
        return Ok(Taken::Kept);
    }
    remove_if_empty(current)?;
    rename(earlier, current)?;
    Ok(Taken::Moved)
}

fn pairs(roots: impl IntoIterator<Item = PathBuf>, identifier: &str) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    for root in roots {
        let pair = (root.join(EARLIER_IDENTIFIER), root.join(identifier));
        if !pairs.contains(&pair) {
            pairs.push(pair);
        }
    }
    pairs
}

fn put_back(
    moved: &[&(PathBuf, PathBuf)],
    rename: &mut impl FnMut(&Path, &Path) -> io::Result<()>,
    remarks: &mut Vec<String>,
) {
    for (earlier, current) in moved.iter().rev() {
        if let Err(err) = rename(current, earlier) {
            remarks.push(format!(
                "{} could not be put back to {} ({err})",
                current.display(),
                earlier.display()
            ));
        }
    }
}

fn settle_with(
    roots: impl IntoIterator<Item = PathBuf>,
    identifier: &str,
    mut rename: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Settled {
    let mut remarks = Vec::new();
    if identifier == EARLIER_IDENTIFIER || identifier == trial::IDENTIFIER {
        return Settled {
            home: Home::Current,
            remarks,
        };
    }
    let pairs = pairs(roots, identifier);
    let keys_already_moved = pairs
        .last()
        .is_some_and(|(_, keys)| in_use(keys).unwrap_or(false));
    let mut moved = Vec::new();
    for pair in &pairs {
        let (earlier, current) = pair;
        match take_over(earlier, current, &mut rename) {
            Ok(Taken::Nothing) => {}
            Ok(Taken::Moved) => moved.push(pair),
            Ok(Taken::Kept) => remarks.push(format!(
                "{} and {} both hold data: the second is used, the first is left as it is",
                earlier.display(),
                current.display()
            )),
            Err(err) if keys_already_moved => remarks.push(format!(
                "{} could not be taken over ({err}): it is left as it is",
                earlier.display()
            )),
            Err(err) => {
                put_back(&moved, &mut rename, &mut remarks);
                remarks.push(format!(
                    "{} could not be renamed to {} ({err}): this run keeps the earlier folders, the next start tries again",
                    earlier.display(),
                    current.display()
                ));
                return Settled {
                    home: Home::Earlier,
                    remarks,
                };
            }
        }
    }
    Settled {
        home: Home::Current,
        remarks,
    }
}

pub fn settle(
    roots: impl IntoIterator<Item = PathBuf>,
    identifier: &str,
    patience: Patience,
) -> Settled {
    settle_with(roots, identifier, |from, to| {
        insisting(patience, || fs::rename(from, to))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const CURRENT: &str = "net.e-xode.drover";
    const AT_ONCE: Patience = Patience {
        attempts: 1,
        pause: Duration::ZERO,
    };

    fn earlier_with(root: &Path, files: &[(&str, &str)]) -> PathBuf {
        let folder = root.join(EARLIER_IDENTIFIER);
        for (name, text) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        folder
    }

    fn settle_in(root: &Path) -> Settled {
        settle([root.to_path_buf()], CURRENT, AT_ONCE)
    }

    #[test]
    fn the_test_application_takes_nothing_from_an_earlier_folder() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "kept")]);
        let settled = settle([root.path().to_path_buf()], trial::IDENTIFIER, AT_ONCE);
        assert_eq!(settled.home, Home::Current);
        assert!(settled.remarks.is_empty());
        assert_eq!(fs::read(earlier.join("device_key")).unwrap(), b"kept");
        assert!(!root.path().join(trial::IDENTIFIER).exists());
    }

    fn text(file: PathBuf) -> String {
        fs::read_to_string(file).unwrap()
    }

    fn refusing(refused: &Path) -> impl FnMut(&Path, &Path) -> io::Result<()> + '_ {
        move |from, to| {
            if from.starts_with(refused) {
                return Err(io::Error::new(ErrorKind::PermissionDenied, "held"));
            }
            fs::rename(from, to)
        }
    }

    #[test]
    fn the_folder_of_the_earlier_identifier_becomes_the_current_one() {
        let root = tempfile::tempdir().unwrap();
        let state = "EBWebView/Default/Local Storage/leveldb/000003.log";
        let earlier = earlier_with(
            root.path(),
            &[
                ("device_key", "sealed"),
                ("device_key.storage", "passphrase"),
                (state, "folded"),
            ],
        );
        let current = root.path().join(CURRENT);

        let settled = settle_in(root.path());

        assert_eq!(settled.home, Home::Current);
        assert!(settled.remarks.is_empty());
        assert!(!earlier.exists());
        assert_eq!(text(current.join("device_key")), "sealed");
        assert_eq!(text(current.join("device_key.storage")), "passphrase");
        assert_eq!(text(current.join(state)), "folded");
    }

    #[cfg(unix)]
    #[test]
    fn a_moved_key_file_keeps_its_rights() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);
        let rights = fs::Permissions::from_mode(0o600);
        fs::set_permissions(earlier.join("device_key"), rights).unwrap();

        settle_in(root.path());

        let moved = root.path().join(CURRENT).join("device_key");
        let mode = fs::metadata(moved).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn an_empty_current_folder_does_not_hide_the_earlier_one() {
        let root = tempfile::tempdir().unwrap();
        earlier_with(root.path(), &[("device_key", "sealed")]);
        let current = root.path().join(CURRENT);
        fs::create_dir(&current).unwrap();

        assert_eq!(settle_in(root.path()).home, Home::Current);

        assert_eq!(text(current.join("device_key")), "sealed");
    }

    #[test]
    fn a_current_folder_in_use_is_never_replaced_and_it_is_said() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "older")]);
        let current = root.path().join(CURRENT);
        fs::create_dir(&current).unwrap();
        fs::write(current.join("device_key"), "newer").unwrap();

        let settled = settle_in(root.path());

        assert_eq!(settled.home, Home::Current);
        assert_eq!(settled.remarks.len(), 1);
        assert!(settled.remarks[0].contains("both hold data"));
        assert_eq!(text(current.join("device_key")), "newer");
        assert_eq!(text(earlier.join("device_key")), "older");
    }

    #[test]
    fn nothing_is_created_where_no_earlier_version_ran() {
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join(CURRENT);

        assert_eq!(settle_in(root.path()).home, Home::Current);
        fs::create_dir(root.path().join(EARLIER_IDENTIFIER)).unwrap();
        assert_eq!(settle_in(root.path()).home, Home::Current);

        assert!(!current.exists());
    }

    #[test]
    fn a_second_start_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        earlier_with(root.path(), &[("device_key", "sealed")]);
        settle_in(root.path());

        let again = settle_in(root.path());

        assert_eq!(again.home, Home::Current);
        assert!(again.remarks.is_empty());
        assert_eq!(text(root.path().join(CURRENT).join("device_key")), "sealed");
    }

    #[test]
    fn a_folder_that_cannot_be_renamed_keeps_this_run_on_the_earlier_folders() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);

        let settled = settle_with([root.path().to_path_buf()], CURRENT, refusing(root.path()));

        assert_eq!(settled.home, Home::Earlier);
        assert_eq!(settled.remarks.len(), 1);
        assert_eq!(text(earlier.join("device_key")), "sealed");
        assert!(!root.path().join(CURRENT).exists());
    }

    #[test]
    fn a_refusal_on_one_root_puts_back_what_another_root_had_moved() {
        let local = tempfile::tempdir().unwrap();
        let roaming = tempfile::tempdir().unwrap();
        earlier_with(local.path(), &[("EBWebView/state", "hidden")]);
        earlier_with(roaming.path(), &[("device_key", "sealed")]);
        let roots = [local.path().to_path_buf(), roaming.path().to_path_buf()];
        let mut renames = 0;
        let held = roaming.path().join(EARLIER_IDENTIFIER);

        let settled = settle_with(roots, CURRENT, |from, to| {
            renames += 1;
            if from == held {
                return Err(io::Error::new(ErrorKind::PermissionDenied, "held"));
            }
            fs::rename(from, to)
        });

        assert_eq!(settled.home, Home::Earlier);
        assert_eq!(renames, 3);
        assert_eq!(
            text(
                local
                    .path()
                    .join(EARLIER_IDENTIFIER)
                    .join("EBWebView/state")
            ),
            "hidden"
        );
        assert_eq!(text(held.join("device_key")), "sealed");
        assert!(!local.path().join(CURRENT).exists());
        assert!(!roaming.path().join(CURRENT).exists());
    }

    #[test]
    fn what_cannot_be_put_back_still_keeps_this_run_on_the_keys() {
        let local = tempfile::tempdir().unwrap();
        let roaming = tempfile::tempdir().unwrap();
        earlier_with(local.path(), &[("EBWebView/state", "hidden")]);
        earlier_with(roaming.path(), &[("device_key", "sealed")]);
        let roots = [local.path().to_path_buf(), roaming.path().to_path_buf()];
        let mut renames = 0;

        let settled = settle_with(roots, CURRENT, |from, to| {
            renames += 1;
            if renames > 1 {
                return Err(io::Error::new(ErrorKind::PermissionDenied, "held"));
            }
            fs::rename(from, to)
        });

        assert_eq!(settled.home, Home::Earlier);
        assert_eq!(settled.remarks.len(), 2);
        assert_eq!(
            text(roaming.path().join(EARLIER_IDENTIFIER).join("device_key")),
            "sealed"
        );
    }

    #[test]
    fn once_settled_a_leftover_that_cannot_be_renamed_never_brings_the_earlier_folders_back() {
        let local = tempfile::tempdir().unwrap();
        let roaming = tempfile::tempdir().unwrap();
        fs::create_dir(roaming.path().join(CURRENT)).unwrap();
        fs::write(roaming.path().join(CURRENT).join("device_key"), "newer").unwrap();
        let leftover = earlier_with(local.path(), &[("EBWebView/state", "older")]);
        let roots = [local.path().to_path_buf(), roaming.path().to_path_buf()];

        let settled = settle_with(roots, CURRENT, refusing(local.path()));

        assert_eq!(settled.home, Home::Current);
        assert_eq!(settled.remarks.len(), 1);
        assert_eq!(text(leftover.join("EBWebView/state")), "older");
    }

    #[test]
    fn a_moved_view_folder_does_not_make_a_run_leave_the_keys_behind() {
        let local = tempfile::tempdir().unwrap();
        let roaming = tempfile::tempdir().unwrap();
        fs::create_dir(local.path().join(CURRENT)).unwrap();
        fs::write(local.path().join(CURRENT).join("state"), "moved").unwrap();
        let earlier = earlier_with(roaming.path(), &[("device_key", "sealed")]);
        let roots = [local.path().to_path_buf(), roaming.path().to_path_buf()];

        let settled = settle_with(roots, CURRENT, refusing(roaming.path()));

        assert_eq!(settled.home, Home::Earlier);
        assert_eq!(text(earlier.join("device_key")), "sealed");
        assert!(!roaming.path().join(CURRENT).exists());
    }

    #[test]
    fn every_root_is_taken_over_and_one_listed_twice_is_harmless() {
        let roaming = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        earlier_with(roaming.path(), &[("device_key.storage", "keyring")]);
        earlier_with(local.path(), &[("EBWebView/state", "hidden")]);
        let roots = [
            local.path().to_path_buf(),
            roaming.path().to_path_buf(),
            local.path().to_path_buf(),
        ];

        let settled = settle(roots, CURRENT, AT_ONCE);

        assert_eq!(settled.home, Home::Current);
        assert!(settled.remarks.is_empty());
        assert_eq!(
            text(roaming.path().join(CURRENT).join("device_key.storage")),
            "keyring"
        );
        assert_eq!(
            text(local.path().join(CURRENT).join("EBWebView/state")),
            "hidden"
        );
        assert!(!roaming.path().join(EARLIER_IDENTIFIER).exists());
        assert!(!local.path().join(EARLIER_IDENTIFIER).exists());
    }

    #[test]
    fn an_application_still_under_the_earlier_identifier_moves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);

        let settled = settle([root.path().to_path_buf()], EARLIER_IDENTIFIER, AT_ONCE);

        assert_eq!(settled.home, Home::Current);
        assert_eq!(text(earlier.join("device_key")), "sealed");
    }

    #[test]
    fn a_rename_is_tried_again_until_it_passes() {
        let attempts = Cell::new(0);
        let patience = Patience {
            attempts: 5,
            pause: Duration::ZERO,
        };

        let outcome = insisting(patience, || {
            attempts.set(attempts.get() + 1);
            if attempts.get() < 3 {
                return Err(io::Error::new(ErrorKind::PermissionDenied, "held"));
            }
            Ok(())
        });

        assert!(outcome.is_ok());
        assert_eq!(attempts.get(), 3);
    }

    #[test]
    fn a_rename_that_never_passes_is_given_up_after_the_last_attempt() {
        let attempts = Cell::new(0);
        let patience = Patience {
            attempts: 4,
            pause: Duration::ZERO,
        };

        let outcome = insisting(patience, || {
            attempts.set(attempts.get() + 1);
            Err(io::Error::new(ErrorKind::PermissionDenied, "held"))
        });

        assert!(outcome.is_err());
        assert_eq!(attempts.get(), 4);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_is_no_data_to_take_over() {
        let root = tempfile::tempdir().unwrap();
        let earlier = root.path().join(EARLIER_IDENTIFIER);
        std::os::unix::fs::symlink(root.path().join("gone"), &earlier).unwrap();

        let settled = settle_in(root.path());

        assert_eq!(settled.home, Home::Current);
        assert!(settled.remarks.is_empty());
        assert!(fs::symlink_metadata(&earlier).is_ok());
        assert!(fs::symlink_metadata(root.path().join(CURRENT)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_under_the_current_name_is_the_user_s_and_stays() {
        for target_exists in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let earlier = earlier_with(root.path(), &[("device_key", "sealed")]);
            let elsewhere = root.path().join("elsewhere");
            if target_exists {
                fs::create_dir(&elsewhere).unwrap();
            }
            let current = root.path().join(CURRENT);
            std::os::unix::fs::symlink(&elsewhere, &current).unwrap();

            let settled = settle_in(root.path());

            assert_eq!(settled.home, Home::Current);
            assert_eq!(settled.remarks.len(), 1);
            assert_eq!(text(earlier.join("device_key")), "sealed");
            assert!(fs::symlink_metadata(&current)
                .unwrap()
                .file_type()
                .is_symlink());
        }
    }

    #[test]
    fn a_file_under_the_earlier_name_is_no_data_to_take_over() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(EARLIER_IDENTIFIER), "not a folder").unwrap();

        let settled = settle_in(root.path());

        assert_eq!(settled.home, Home::Current);
        assert!(!root.path().join(CURRENT).exists());
    }
}
