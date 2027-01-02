use crate::status::AppleError;
use std::fs::File;
use std::path::{Path, PathBuf};

const MARKER: &str = "keychain.installed";
const DRAFT: &str = "keychain.installed.tmp";

pub(crate) struct Installation {
    data_dir: Option<PathBuf>,
    settled: bool,
}

fn record(err: std::io::Error) -> AppleError {
    AppleError::Record(err.kind())
}

impl Installation {
    pub(crate) const fn unknown() -> Self {
        Self {
            data_dir: None,
            settled: false,
        }
    }

    pub(crate) fn belongs_to(&mut self, data_dir: &Path) {
        self.data_dir = Some(data_dir.to_path_buf());
        self.settled = false;
    }

    pub(crate) fn settle(
        &mut self,
        erase: impl FnOnce() -> Result<(), i32>,
    ) -> Result<(), AppleError> {
        if self.settled {
            return Ok(());
        }
        let dir = self.data_dir.as_deref().ok_or(AppleError::NotSettled)?;
        let marker = dir.join(MARKER);
        if !marker.try_exists().map_err(record)? {
            let draft = dir.join(DRAFT);
            File::create(&draft)
                .and_then(|file| file.sync_all())
                .map_err(record)?;
            erase().map_err(AppleError::Leftover)?;
            std::fs::rename(&draft, &marker)
                .and_then(|()| File::open(dir)?.sync_all())
                .map_err(record)?;
        }
        self.settled = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const REFUSED: i32 = -25308;

    #[derive(Default)]
    struct Erasure(Cell<usize>);

    impl Erasure {
        fn answering(&self, answer: Result<(), i32>) -> impl FnOnce() -> Result<(), i32> + '_ {
            move || {
                self.0.set(self.0.get() + 1);
                answer
            }
        }

        fn count(&self) -> usize {
            self.0.get()
        }
    }

    fn of(data_dir: &Path) -> Installation {
        let mut installation = Installation::unknown();
        installation.belongs_to(data_dir);
        installation
    }

    fn settles_nothing(data_dir: &Path) {
        let erasure = Erasure::default();
        let mut installation = of(data_dir);
        for _ in 0..2 {
            assert!(matches!(
                installation.settle(erasure.answering(Ok(()))),
                Err(AppleError::Record(_))
            ));
        }
        assert_eq!(erasure.count(), 0);
    }

    #[test]
    fn a_first_launch_erases_once_and_leaves_an_empty_marker() {
        let dir = tempfile::tempdir().unwrap();
        let erasure = Erasure::default();
        let mut installation = of(dir.path());
        installation.settle(erasure.answering(Ok(()))).unwrap();
        installation.settle(erasure.answering(Ok(()))).unwrap();

        assert_eq!(erasure.count(), 1);
        assert_eq!(std::fs::metadata(dir.path().join(MARKER)).unwrap().len(), 0);
        assert!(!dir.path().join(DRAFT).exists());

        of(dir.path()).settle(erasure.answering(Ok(()))).unwrap();
        assert_eq!(erasure.count(), 1);
    }

    #[test]
    fn the_files_of_an_earlier_version_are_left_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.json");
        let key = dir.path().join("device_key");
        std::fs::write(&config, "machines").unwrap();
        std::fs::write(&key, "encrypted").unwrap();

        let erasure = Erasure::default();
        of(dir.path()).settle(erasure.answering(Ok(()))).unwrap();

        assert_eq!(erasure.count(), 1);
        assert_eq!(std::fs::read_to_string(config).unwrap(), "machines");
        assert_eq!(std::fs::read_to_string(key).unwrap(), "encrypted");
    }

    #[test]
    fn a_failed_erasure_is_not_a_locked_keychain_and_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let erasure = Erasure::default();
        let mut installation = of(dir.path());

        let refused = installation.settle(erasure.answering(Err(REFUSED)));
        assert_eq!(refused, Err(AppleError::Leftover(REFUSED)));
        assert_ne!(refused, Err(AppleError::Locked));
        assert!(!dir.path().join(MARKER).exists());

        installation.settle(erasure.answering(Ok(()))).unwrap();
        assert_eq!(erasure.count(), 2);
        assert!(dir.path().join(MARKER).exists());
    }

    #[test]
    fn a_data_folder_that_is_a_file_erases_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::write(&data, "").unwrap();
        settles_nothing(&data);
    }

    #[test]
    fn a_missing_data_folder_erases_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        settles_nothing(&data);
        assert!(!data.exists());
    }

    #[test]
    fn a_draft_that_cannot_be_written_erases_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(DRAFT)).unwrap();
        settles_nothing(dir.path());
    }

    #[cfg(unix)]
    #[test]
    fn a_marker_that_cannot_be_looked_at_erases_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(MARKER, dir.path().join(MARKER)).unwrap();
        settles_nothing(dir.path());
    }

    #[test]
    fn nothing_is_erased_before_the_data_folder_is_known() {
        let erasure = Erasure::default();
        let settled = Installation::unknown().settle(erasure.answering(Ok(())));
        assert_eq!(settled, Err(AppleError::NotSettled));
        assert_eq!(erasure.count(), 0);
    }

    #[test]
    fn a_marker_that_is_there_never_asks_for_an_erasure() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MARKER), "").unwrap();
        let erasure = Erasure::default();
        of(dir.path())
            .settle(erasure.answering(Err(REFUSED)))
            .unwrap();
        assert_eq!(erasure.count(), 0);
    }

    #[test]
    fn a_marker_that_was_not_written_keeps_the_keychain_closed() {
        let dir = tempfile::tempdir().unwrap();
        let mut installation = of(dir.path());
        let draft = dir.path().join(DRAFT);
        let stopped = installation.settle(|| std::fs::remove_file(draft).map_err(|_| REFUSED));
        assert!(matches!(stopped, Err(AppleError::Record(_))));

        let erasure = Erasure::default();
        installation.settle(erasure.answering(Ok(()))).unwrap();
        assert_eq!(erasure.count(), 1);
    }
}
