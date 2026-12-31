use crate::microphone::{Block, Microphone};
use crate::vosk::Watcher;
use drover_core::CoreError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(50);
const STALL: Duration = Duration::from_secs(5);

pub const HEARD: &str = "heard";
pub const STOPPED: &str = "stopped";
pub const NO_MODEL: &str = "keyword_model";
pub const NO_MICROPHONE: &str = "keyword_microphone";

pub trait Detector {
    fn hear(&mut self, block: &[i16]) -> Result<bool, CoreError>;
}

impl Detector for Watcher {
    fn hear(&mut self, block: &[i16]) -> Result<bool, CoreError> {
        Watcher::hear(self, block)
    }
}

pub struct Keyword {
    asked: Mutex<Option<Arc<AtomicBool>>>,
    stall: Duration,
}

impl Default for Keyword {
    fn default() -> Self {
        Self {
            asked: Mutex::default(),
            stall: STALL,
        }
    }
}

fn hear(
    detector: &mut impl Detector,
    blocks: &Receiver<Block>,
    stopped: &AtomicBool,
    stall: Duration,
) -> &'static str {
    let mut last = Instant::now();
    while !stopped.load(Ordering::SeqCst) {
        match blocks.recv_timeout(TICK) {
            Ok(block) => {
                last = Instant::now();
                match detector.hear(&block) {
                    Ok(true) => return HEARD,
                    Ok(false) => {}
                    Err(err) => {
                        eprintln!("{err}");
                        return NO_MODEL;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) if last.elapsed() < stall => {}
            Err(_) => return NO_MICROPHONE,
        }
    }
    STOPPED
}

impl Keyword {
    pub fn watch<D: Detector>(
        &self,
        microphone: Arc<dyn Microphone>,
        load: impl FnOnce() -> Result<D, CoreError> + Send + 'static,
        ended: impl FnOnce(&'static str) + Send + 'static,
    ) -> Result<(), CoreError> {
        let stopped = Arc::new(AtomicBool::new(false));
        self.replace(Some(stopped.clone()));
        let stall = self.stall;
        let (ready, readied) = channel();
        std::thread::spawn(move || {
            let opened = load().and_then(|detector| {
                if stopped.load(Ordering::SeqCst) {
                    return Ok(None);
                }
                let (sender, blocks) = channel();
                let guard = microphone.open(sender).map_err(|err| {
                    eprintln!("{err}");
                    CoreError::KeywordMicrophone
                })?;
                Ok(Some((detector, guard, blocks)))
            });
            match opened {
                Err(err) => {
                    let _ = ready.send(Err(err));
                }
                Ok(listening) => {
                    let _ = ready.send(Ok(()));
                    let ending = match listening {
                        Some((mut detector, guard, blocks)) => {
                            let ending = hear(&mut detector, &blocks, &stopped, stall);
                            drop(guard);
                            ending
                        }
                        None => STOPPED,
                    };
                    ended(ending);
                }
            }
        });
        readied.recv().unwrap_or(Err(CoreError::KeywordModel))
    }

    fn replace(&self, next: Option<Arc<AtomicBool>>) {
        let former = std::mem::replace(
            &mut *self.asked.lock().unwrap_or_else(PoisonError::into_inner),
            next,
        );
        if let Some(former) = former {
            former.store(true, Ordering::SeqCst);
        }
    }

    pub fn stop(&self) {
        self.replace(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub::Voice;

    struct Waits(i16);

    impl Detector for Waits {
        fn hear(&mut self, block: &[i16]) -> Result<bool, CoreError> {
            match block.first() {
                Some(-1) => Err(CoreError::KeywordModel),
                first => Ok(first == Some(&self.0)),
            }
        }
    }

    fn watch(keyword: &Keyword, microphone: &Voice) -> Receiver<(&'static str, usize)> {
        let (ended, endings) = channel();
        let watched = microphone.clone();
        let started = keyword.watch(
            Arc::new(microphone.clone()),
            || Ok(Waits(7)),
            move |ending| {
                let _ = ended.send((ending, watched.open_now()));
            },
        );
        assert!(started.is_ok());
        endings
    }

    fn ending(endings: &Receiver<(&'static str, usize)>) -> (&'static str, usize) {
        endings
            .recv_timeout(Duration::from_secs(5))
            .expect("an ending")
    }

    #[test]
    fn closes_the_microphone_before_saying_the_keyword_was_heard() {
        let microphone = Voice::says(vec![vec![1; 160], vec![7; 160]]);
        let endings = watch(&Keyword::default(), &microphone);
        assert_eq!(ending(&endings), (HEARD, 0));
    }

    #[test]
    fn stops_when_asked_and_when_another_watch_starts() {
        let keyword = Keyword::default();
        let first = Voice::says(Vec::new());
        let former = watch(&keyword, &first);
        let endings = watch(&keyword, &Voice::says(Vec::new()));
        assert_eq!(ending(&former), (STOPPED, 0));
        keyword.stop();
        assert_eq!(ending(&endings), (STOPPED, 0));
    }

    #[test]
    fn a_stop_while_the_model_loads_leaves_the_microphone_closed() {
        let keyword = Arc::new(Keyword::default());
        let microphone = Voice::says(Vec::new());
        let stopping = keyword.clone();
        let (ended, endings) = channel();
        let started = keyword.watch(
            Arc::new(microphone.clone()),
            move || {
                stopping.stop();
                Ok(Waits(7))
            },
            move |ending| {
                let _ = ended.send(ending);
            },
        );
        assert!(started.is_ok());
        assert_eq!(endings.recv_timeout(Duration::from_secs(5)), Ok(STOPPED));
        assert_eq!(microphone.opened(), 0);
    }

    #[test]
    fn says_what_was_lost() {
        let keyword = Keyword {
            stall: Duration::from_millis(200),
            ..Keyword::default()
        };
        assert_eq!(ending(&watch(&keyword, &Voice::lost())).0, NO_MICROPHONE);
        assert_eq!(
            ending(&watch(&keyword, &Voice::says(Vec::new()))).0,
            NO_MICROPHONE
        );
        let failing = Voice::says(vec![vec![-1; 160]]);
        assert_eq!(ending(&watch(&keyword, &failing)).0, NO_MODEL);
    }

    #[test]
    fn passes_on_why_the_real_detector_does_not_open() {
        for (asked, expected) in [
            ("ok majordome", "keyword_model"),
            ("open sesame", "invalid_input"),
        ] {
            let folder = tempfile::tempdir().expect("a folder");
            let microphone = Voice::says(Vec::new());
            let refused = Keyword::default().watch(
                Arc::new(microphone.clone()),
                move || Watcher::open(folder.path(), asked),
                |_| {},
            );
            assert_eq!(refused.err().map(|err| err.code()), Some(expected));
            assert_eq!(microphone.opened(), 0);
        }
    }

    #[test]
    fn answers_an_error_when_it_cannot_start() {
        let keyword = Keyword::default();
        let microphone = Voice::says(Vec::new());
        let unloaded = keyword.watch(
            Arc::new(microphone.clone()),
            || Err::<Waits, _>(CoreError::KeywordModel),
            |_| {},
        );
        assert!(matches!(unloaded, Err(CoreError::KeywordModel)));
        assert_eq!(microphone.opened(), 0);
        let unheard = keyword.watch(Arc::new(Voice::broken()), || Ok(Waits(7)), |_| {});
        assert!(matches!(unheard, Err(CoreError::KeywordMicrophone)));
    }
}
