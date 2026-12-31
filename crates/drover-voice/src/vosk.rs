use crate::judge::Judge;
use drover_core::CoreError;
use libloading::Library;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::ffi::{c_char, c_float, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::OnceLock;

pub const MODEL: &str = "vosk-model-small-fr-0.22";

const MODEL_MARK: &str = "am/final.mdl";
const RATE: c_float = 16_000.0;
const READ: usize = 1_600;
const NO_LOG: c_int = -1;

#[cfg(target_os = "windows")]
const LIBRARIES: &[(&str, &str)] = &[
    (
        "libgcc_s_seh-1.dll",
        "201bf8a54ebb490f93ea4beb20740a483bf67036b90b5720f32d0c746a72d1e9",
    ),
    (
        "libwinpthread-1.dll",
        "92caeb8a4ea281c674003462a233f3b445b685b0a6f93eb11254feda2dda9cde",
    ),
    (
        "libstdc++-6.dll",
        "a1d96a848a567d7657e152cfe92e2fd62da412968cc11ec8bdb04bf20ebc5747",
    ),
    (
        "libvosk.dll",
        "9331c2f6a32cf77141af27c9750e79532718f51bbc2e3cea3c60f14ca4251e4e",
    ),
];

#[cfg(not(target_os = "windows"))]
const LIBRARIES: &[(&str, &str)] = &[(
    "libvosk.so",
    "85c4654de3acdeb99abab86eeb2a6e603927d37089597c0fcc33d8638dc2ccaf",
)];

type Handle = *mut c_void;

struct Api {
    model_new: unsafe extern "C" fn(*const c_char) -> Handle,
    model_free: unsafe extern "C" fn(Handle),
    recognizer_new: unsafe extern "C" fn(Handle, c_float, *const c_char) -> Handle,
    recognizer_free: unsafe extern "C" fn(Handle),
    set_words: unsafe extern "C" fn(Handle, c_int),
    accept: unsafe extern "C" fn(Handle, *const i16, c_int) -> c_int,
    result: unsafe extern "C" fn(Handle) -> *const c_char,
    partial: unsafe extern "C" fn(Handle) -> *const c_char,
    _library: Library,
}

static API: OnceLock<Api> = OnceLock::new();

fn refused<E>(_: E) -> CoreError {
    CoreError::KeywordModel
}

fn verified(folder: &Path) -> Result<PathBuf, CoreError> {
    let mut last = None;
    for (name, expected) in LIBRARIES {
        let path = folder.join(name);
        let content = std::fs::read(&path).map_err(refused)?;
        let digest: String = Sha256::digest(&content)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if digest != *expected {
            return Err(CoreError::KeywordModel);
        }
        last = Some(path);
    }
    let path = last.ok_or(CoreError::KeywordModel)?;
    std::path::absolute(path).map_err(refused)
}

#[cfg(target_os = "windows")]
fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    use libloading::os::windows::{
        Library as System, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
    unsafe { System::load_with_flags(path, flags) }.map(Library::from)
}

#[cfg(not(target_os = "windows"))]
fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    unsafe { Library::new(path) }
}

unsafe fn symbol<T: Copy>(library: &Library, name: &str) -> Result<T, CoreError> {
    unsafe { library.get::<T>(name) }
        .map(|found| *found)
        .map_err(refused)
}

impl Api {
    fn load(folder: &Path) -> Result<Self, CoreError> {
        let library = open_library(&verified(folder)?).map_err(refused)?;
        unsafe {
            let set_log_level: unsafe extern "C" fn(c_int) =
                symbol(&library, "vosk_set_log_level")?;
            set_log_level(NO_LOG);
            Ok(Self {
                model_new: symbol(&library, "vosk_model_new")?,
                model_free: symbol(&library, "vosk_model_free")?,
                recognizer_new: symbol(&library, "vosk_recognizer_new_grm")?,
                recognizer_free: symbol(&library, "vosk_recognizer_free")?,
                set_words: symbol(&library, "vosk_recognizer_set_words")?,
                accept: symbol(&library, "vosk_recognizer_accept_waveform_s")?,
                result: symbol(&library, "vosk_recognizer_result")?,
                partial: symbol(&library, "vosk_recognizer_partial_result")?,
                _library: library,
            })
        }
    }
}

fn api(folder: &Path) -> Result<&'static Api, CoreError> {
    if let Some(api) = API.get() {
        return Ok(api);
    }
    let loaded = Api::load(folder)?;
    Ok(API.get_or_init(|| loaded))
}

fn plain(path: &str) -> Cow<'_, str> {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        Cow::Owned(format!(r"\\{share}"))
    } else {
        Cow::Borrowed(path.strip_prefix(r"\\?\").unwrap_or(path))
    }
}

struct Model {
    api: &'static Api,
    handle: NonNull<c_void>,
}

impl Model {
    fn open(api: &'static Api, folder: &Path) -> Result<Self, CoreError> {
        let path = folder.to_str().ok_or(CoreError::KeywordModel)?;
        let path = CString::new(plain(path).as_ref()).map_err(refused)?;
        let handle = unsafe { (api.model_new)(path.as_ptr()) };
        let handle = NonNull::new(handle).ok_or(CoreError::KeywordModel)?;
        Ok(Self { api, handle })
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        unsafe { (self.api.model_free)(self.handle.as_ptr()) }
    }
}

struct Recognizer {
    api: &'static Api,
    handle: NonNull<c_void>,
}

impl Recognizer {
    fn open(model: &Model, grammar: &str) -> Result<Self, CoreError> {
        let api = model.api;
        let grammar = CString::new(grammar).map_err(refused)?;
        let handle = unsafe { (api.recognizer_new)(model.handle.as_ptr(), RATE, grammar.as_ptr()) };
        let handle = NonNull::new(handle).ok_or(CoreError::KeywordModel)?;
        unsafe { (api.set_words)(handle.as_ptr(), 1) };
        Ok(Self { api, handle })
    }

    fn judged(&mut self, block: &[i16], judge: &mut Judge) -> Result<bool, CoreError> {
        let length = c_int::try_from(block.len()).map_err(refused)?;
        let handle = self.handle.as_ptr();
        match unsafe { (self.api.accept)(handle, block.as_ptr(), length) } {
            0 => Ok(judge.so_far(&self.text(self.api.partial)?)),
            1 => Ok(judge.settled(&self.text(self.api.result)?)),
            _ => Err(CoreError::KeywordModel),
        }
    }

    fn text(
        &mut self,
        ask: unsafe extern "C" fn(Handle) -> *const c_char,
    ) -> Result<String, CoreError> {
        let answer = unsafe { ask(self.handle.as_ptr()) };
        if answer.is_null() {
            return Err(CoreError::KeywordModel);
        }
        Ok(unsafe { CStr::from_ptr(answer) }
            .to_string_lossy()
            .into_owned())
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        unsafe { (self.api.recognizer_free)(self.handle.as_ptr()) }
    }
}

pub struct Watcher {
    recognizer: Recognizer,
    _model: Model,
    judge: Judge,
    waiting: Vec<i16>,
}

unsafe impl Send for Watcher {}

pub fn present(folder: &Path) -> bool {
    LIBRARIES
        .iter()
        .all(|(name, _)| folder.join(name).is_file())
        && folder.join(MODEL).join(MODEL_MARK).is_file()
}

impl Watcher {
    pub fn open(folder: &Path, keyword: &str) -> Result<Self, CoreError> {
        let judge =
            Judge::new(keyword).ok_or_else(|| CoreError::InvalidInput("keyword".to_string()))?;
        if !present(folder) {
            return Err(CoreError::KeywordModel);
        }
        let folder = std::path::absolute(folder).map_err(refused)?;
        let model = Model::open(api(&folder)?, &folder.join(MODEL))?;
        let recognizer = Recognizer::open(&model, &judge.grammar())?;
        Ok(Self {
            recognizer,
            _model: model,
            judge,
            waiting: Vec::with_capacity(READ),
        })
    }

    pub fn hear(&mut self, block: &[i16]) -> Result<bool, CoreError> {
        self.waiting.extend_from_slice(block);
        let mut used = 0;
        let mut heard = false;
        for read in self.waiting.as_chunks::<READ>().0 {
            used += READ;
            heard = self.recognizer.judged(read, &mut self.judge)?;
            if heard {
                used = self.waiting.len();
                break;
            }
        }
        self.waiting.drain(..used);
        Ok(heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder_with(content: &[u8]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().expect("a folder");
        for (name, _) in LIBRARIES {
            std::fs::write(folder.path().join(name), content).expect("a library");
        }
        let model = folder.path().join(MODEL).join("am");
        std::fs::create_dir_all(&model).expect("a model folder");
        std::fs::write(model.join("final.mdl"), b"model").expect("a model");
        folder
    }

    fn refusal(folder: &Path) -> Option<CoreError> {
        Watcher::open(folder, "ok majordome").err()
    }

    #[test]
    fn an_altered_library_is_refused_before_loading() {
        let folder = folder_with(b"not the pinned library");
        assert!(present(folder.path()));
        assert!(matches!(
            verified(folder.path()),
            Err(CoreError::KeywordModel)
        ));
        assert!(matches!(
            refusal(folder.path()),
            Some(CoreError::KeywordModel)
        ));
        assert!(API.get().is_none());
    }

    #[test]
    fn a_missing_file_gives_keyword_model() {
        let empty = tempfile::tempdir().expect("a folder");
        assert!(!present(empty.path()));
        assert!(matches!(
            refusal(empty.path()),
            Some(CoreError::KeywordModel)
        ));
        let folder = folder_with(b"library");
        std::fs::remove_dir_all(folder.path().join(MODEL)).expect("no model");
        assert!(!present(folder.path()));
        assert!(matches!(
            refusal(folder.path()),
            Some(CoreError::KeywordModel)
        ));
    }

    #[test]
    fn an_unlisted_keyword_is_refused_before_any_file_is_read() {
        let empty = tempfile::tempdir().expect("a folder");
        assert!(matches!(
            Watcher::open(empty.path(), "open sesame").err(),
            Some(CoreError::InvalidInput(_))
        ));
    }

    #[test]
    fn a_verbatim_windows_path_is_given_in_its_plain_form() {
        assert_eq!(plain(r"\\?\C:\Drover\voice"), r"C:\Drover\voice");
        assert_eq!(plain(r"\\?\UNC\host\share\voice"), r"\\host\share\voice");
        assert_eq!(plain("/usr/lib/drover/voice"), "/usr/lib/drover/voice");
    }

    #[test]
    #[ignore = "needs the files of scripts/fetch-voice.mjs: DROVER_VOICE_DIR=src-tauri/voice"]
    fn the_real_library_and_model_listen_to_silence_and_noise() {
        let folder = std::env::var("DROVER_VOICE_DIR").expect("DROVER_VOICE_DIR");
        let folder = Path::new(&folder);
        assert!(present(folder));
        for keyword in ["majordome", "ok majordome", "ok capitaine"] {
            let mut watcher = Watcher::open(folder, keyword).expect("a watcher");
            let mut seed = 1u32;
            let noise: Vec<i16> = (0..RATE as usize * 10)
                .map(|_| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    (seed >> 20) as i16 - 2_048
                })
                .collect();
            for block in vec![0; RATE as usize * 5].chunks(700) {
                assert!(!watcher.hear(block).expect("silence"), "{keyword}");
            }
            for block in noise.chunks(4_096) {
                assert!(!watcher.hear(block).expect("noise"), "{keyword}");
            }
            assert!(watcher.waiting.len() < READ);
        }
    }
}
