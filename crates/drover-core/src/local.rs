use crate::ask::{self, Reply};
use crate::engine_bundle::{BundledEngine, ConsoleFile};
use crate::engine_cli::{self, Survey, Version, CONVERSING};
use crate::error::CoreError;
use crate::images;
use crate::keys::write_private;
use crate::shared::{Due, Held, HELD_MAX};
use crate::windows_cli;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

pub const LINUX: &str = "Linux x86_64";
pub const WINDOWS: &str = "Windows x86_64";
const APPIMAGE_ROOT: &str = "APPDIR";
const APPIMAGE_OWN: [&str; 6] = [
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
    "GDK_BACKEND",
    "GTK_THEME",
];
const LIST_SEPARATOR: char = ':';
const REPLIES_MAX: usize = 1024 * 1024;
const READ_SIZE: usize = 64 * 1024;
const INCOMING: &str = ".incoming";
const ASIDE: &str = ".aside";
const PASTED: &str = "paste-";
const IMAGE_AGE: Duration = Duration::from_secs(24 * 3600);
const RUNTIME_VARIABLE: &str = "DROVER_ENGINE_RUNTIME_DIR";
const VERSION_MAX: u64 = 256;
const NAMES_FOLDER: &str = ".local/share/drover/machine";
const MACHINE_ID_FILE: &str = "/etc/machine-id";
const MACHINE_ID_LENGTH: usize = 32;
const UNNAMED_MACHINE: &str = "default";
const COMPUTER_VARIABLE: &str = "COMPUTERNAME";
const VERSION_PATIENCE: Duration = Duration::from_secs(10);
const BUSY_ATTEMPTS: u32 = 50;
const BUSY_PAUSE: Duration = Duration::from_millis(10);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn system() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(LINUX)
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(WINDOWS)
    } else {
        None
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn under(root: &str, entry: &str) -> bool {
    entry
        .strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn outside(root: &str, value: &str) -> Option<String> {
    let kept: Vec<&str> = value
        .split(LIST_SEPARATOR)
        .filter(|entry| !under(root, entry))
        .collect();
    (!kept.is_empty()).then(|| kept.join(&LIST_SEPARATOR.to_string()))
}

pub fn clean_environment(
    variables: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    let variables: Vec<(OsString, OsString)> = variables.into_iter().collect();
    let root = variables
        .iter()
        .find(|(name, _)| name == APPIMAGE_ROOT)
        .and_then(|(_, value)| value.to_str())
        .map(|value| value.trim_end_matches('/').to_string())
        .filter(|value| value.starts_with('/') && value.len() > 1);
    let Some(root) = root else {
        return variables;
    };
    let cleaned = variables.into_iter().filter_map(|(name, value)| {
        if APPIMAGE_OWN.iter().any(|own| name == *own) {
            return None;
        }
        match value.to_str() {
            Some(text) if text.contains(&root) => {
                outside(&root, text).map(|kept| (name, OsString::from(kept)))
            }
            _ => Some((name, value)),
        }
    });
    cleaned.collect()
}

#[cfg(windows)]
fn without_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn without_window(_command: &mut Command) {}

fn engine_command(file: &Path, words: &[String]) -> Command {
    let mut command = Command::new(file);
    command
        .args(words)
        .env_clear()
        .envs(clean_environment(std::env::vars_os()))
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    if let Some(folder) = file.parent() {
        command.current_dir(folder);
    }
    without_window(&mut command);
    command
}

fn started(command: &mut Command) -> io::Result<Child> {
    let mut attempts = 0;
    loop {
        match command.spawn() {
            Err(error)
                if error.kind() == ErrorKind::ExecutableFileBusy && attempts < BUSY_ATTEMPTS =>
            {
                attempts += 1;
                thread::sleep(BUSY_PAUSE);
            }
            outcome => return outcome,
        }
    }
}

fn first_words(said: ChildStdout) -> io::Result<String> {
    let mut words = String::new();
    said.take(VERSION_MAX).read_to_string(&mut words)?;
    Ok(words)
}

fn says_version_within(file: &Path, patience: Duration) -> Result<String, CoreError> {
    let mut command = engine_command(file, &["version".to_string()]);
    let mut child =
        started(command.stdout(Stdio::piped())).map_err(|_| CoreError::EngineUnusable)?;
    let said = child.stdout.take().ok_or(CoreError::EngineUnusable)?;
    let (sender, heard) = channel();
    thread::Builder::new().spawn(move || {
        let _ = sender.send(first_words(said));
    })?;
    let words = match heard.recv_timeout(patience) {
        Ok(words) => words,
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CoreError::EngineUnusable);
        }
    };
    let ended = child.wait().map_err(|_| CoreError::EngineUnusable)?;
    match words {
        Ok(words) if ended.success() => Ok(words.trim().to_string()),
        _ => Err(CoreError::EngineUnusable),
    }
}

fn says_version(file: &Path) -> Result<String, CoreError> {
    says_version_within(file, VERSION_PATIENCE)
}

#[cfg(unix)]
fn reserve(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn reserve(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

fn write_new(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    reserve(path, 0o700)?;
    file.write_all(content)?;
    file.sync_all()
}

fn forget(path: &Path) -> Result<(), CoreError> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn entries_named(folder: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
        .map(|entry| entry.path())
        .collect()
}

fn older_than(path: &Path, age: Duration) -> bool {
    let modified = fs::metadata(path).and_then(|metadata| metadata.modified());
    modified.is_ok_and(|time| SystemTime::now().duration_since(time).unwrap_or_default() > age)
}

fn swap(incoming: &Path, file: &Path, in_one_step: bool) -> io::Result<()> {
    if in_one_step {
        return fs::rename(incoming, file);
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let aside = file.with_file_name(format!("{ASIDE}.{}.{name}", process::id()));
    fs::rename(file, &aside)?;
    if let Err(error) = fs::rename(incoming, file) {
        fs::rename(&aside, file)?;
        return Err(error);
    }
    if let Err(error) = fs::remove_file(&aside) {
        if error.kind() != ErrorKind::PermissionDenied {
            return Err(error);
        }
    }
    Ok(())
}

struct NameFiles {
    name: PathBuf,
    rank: PathBuf,
    account: String,
}

impl NameFiles {
    fn in_folder(folder: &Path, stem: &str, account: String) -> Self {
        Self {
            name: folder.join(format!("{stem}.name")),
            rank: folder.join(format!("{stem}.rank")),
            account,
        }
    }

    fn of_a_windows_computer(folder: &Path, computer: &str) -> Self {
        let account = if computer.is_empty() {
            String::new()
        } else {
            format!("{computer}|{}", folder.display())
        };
        Self::in_folder(folder, "machine", account)
    }

    fn of_an_account(home: &Path, written_id: &str) -> Self {
        let written = written_id.trim();
        let valid = written.len() == MACHINE_ID_LENGTH
            && written.bytes().all(|byte| byte.is_ascii_hexdigit());
        let id = if valid { written } else { UNNAMED_MACHINE };
        let account = format!("{id}|{}", home.display());
        Self::in_folder(&home.join(NAMES_FOLDER), id, account)
    }
}

fn first_line(path: &Path) -> Result<String, CoreError> {
    match fs::metadata(path) {
        Ok(found) if found.is_file() => {}
        Ok(_) => return Ok(String::new()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(error.into()),
    }
    let mut content = Vec::new();
    fs::File::open(path)?
        .take(HELD_MAX)
        .read_to_end(&mut content)?;
    let text = String::from_utf8_lossy(&content);
    let line = text.split('\n').next().unwrap_or_default();
    Ok(line.strip_suffix('\r').unwrap_or(line).to_string())
}

fn write_over(path: &Path, value: &str, over: &[String]) -> Result<(), CoreError> {
    let current = first_line(path)?;
    if current.is_empty() || current == value || over.contains(&current) {
        write_private(path, format!("{value}\n").as_bytes())?;
    }
    Ok(())
}

struct Helper {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Helper {
    fn answers(&mut self, requests: &[String]) -> io::Result<String> {
        self.input.write_all(requests.concat().as_bytes())?;
        self.input.flush()?;
        let mut answered = String::new();
        let mut ended = 0;
        while ended < requests.len() {
            let from = answered.len();
            let room = (REPLIES_MAX - from) as u64;
            let read = (&mut self.output).take(room).read_line(&mut answered)?;
            if read == 0 || !answered.ends_with('\n') {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            if ask::is_end(&answered[from..]) {
                ended += 1;
            }
        }
        Ok(answered)
    }

    fn exchange(&mut self, requests: &[String]) -> Result<Vec<Reply>, CoreError> {
        let answered = self
            .answers(requests)
            .map_err(|_| CoreError::EngineUnreachable)?;
        let replies = ask::replies(&answered);
        if replies.len() == requests.len() {
            Ok(replies)
        } else {
            Err(CoreError::EngineUnreachable)
        }
    }
}

pub struct LocalTerminal {
    frames: Sender<Vec<u8>>,
    attached: Arc<Mutex<Child>>,
}

impl LocalTerminal {
    fn send(&self, frames: Vec<u8>) -> Result<(), CoreError> {
        self.frames
            .send(frames)
            .map_err(|_| CoreError::TerminalNotFound)
    }

    pub fn write(&self, data: &[u8]) -> Result<(), CoreError> {
        self.send(ask::input_frames(data))
    }

    pub fn resize(&self, cols: u32, rows: u32) -> Result<(), CoreError> {
        self.send(ask::resize_frame(cols, rows))
    }

    pub fn close(&self) {
        let _ = locked(&self.attached).kill();
    }
}

fn type_frames(mut keys: ChildStdin, frames: impl IntoIterator<Item = Vec<u8>>) {
    for frame in frames {
        if keys.write_all(&frame).is_err() {
            break;
        }
    }
}

fn relay_screen(
    mut screen: ChildStdout,
    attached: &Mutex<Child>,
    mut output: impl FnMut(Option<Vec<u8>>),
) {
    let mut buffer = vec![0u8; READ_SIZE];
    loop {
        match screen.read(&mut buffer) {
            Ok(read) if read > 0 => output(Some(buffer[..read].to_vec())),
            _ => break,
        }
    }
    let _ = locked(attached).wait();
    output(None);
}

pub struct LocalEngine {
    system: &'static str,
    file: PathBuf,
    images: PathBuf,
    names: Option<NameFiles>,
    runtime: Option<PathBuf>,
    helper: Mutex<Option<Helper>>,
    running: Mutex<Option<Child>>,
    lowering_fails: AtomicBool,
}

fn written_whole(incoming: &Path, binary: &[u8]) -> Result<(), CoreError> {
    write_new(incoming, binary).map_err(|_| engine_cli::install_failure("write"))?;
    if fs::read(incoming).ok().as_deref() != Some(binary) {
        return Err(engine_cli::install_failure("digest"));
    }
    Ok(())
}

impl LocalEngine {
    pub fn at(system: &'static str, file: PathBuf, images: PathBuf) -> Self {
        Self {
            system,
            file,
            images,
            names: None,
            runtime: None,
            helper: Mutex::new(None),
            running: Mutex::new(None),
            lowering_fails: AtomicBool::new(false),
        }
    }

    pub fn keeping_the_names_of_an_account(mut self, home: &Path, machine_id: &str) -> Self {
        self.names = Some(NameFiles::of_an_account(home, machine_id));
        self
    }

    pub fn held(&self) -> Result<Option<Held>, CoreError> {
        let Some(files) = &self.names else {
            return Ok(None);
        };
        Ok(Some(Held {
            account: files.account.clone(),
            name: first_line(&files.name)?,
            rank: first_line(&files.rank)?,
        }))
    }

    pub fn hold(&self, due: &Due) -> Result<Held, CoreError> {
        let files = self.names.as_ref().ok_or(CoreError::EngineUnsupported)?;
        if let Some(write) = &due.name {
            write_over(&files.name, &write.value, &write.replaceable())?;
        }
        if let Some(write) = &due.rank {
            write_over(&files.rank, &write.value.to_string(), &write.replaceable())?;
        }
        self.held()?.ok_or(CoreError::EngineUnsupported)
    }

    pub fn keeping_its_runtime_in(mut self, folder: &Path) -> Self {
        self.runtime = Some(folder.to_path_buf());
        self
    }

    fn command(&self, file: &Path, words: &[String]) -> Command {
        let mut command = engine_command(file, words);
        if let Some(folder) = &self.runtime {
            command.env(RUNTIME_VARIABLE, folder);
        }
        command
    }

    pub fn of_this_computer(home: &Path, local_data: &Path) -> Option<Self> {
        let system = system()?;
        let (file, images, names) = if system == LINUX {
            let written_id = fs::read_to_string(MACHINE_ID_FILE).unwrap_or_default();
            (
                home.join(".local/share/drover/engine/drover-engine"),
                home.join(".cache/drover/images"),
                NameFiles::of_an_account(home, &written_id),
            )
        } else {
            let folder = local_data.join("drover-engine");
            let computer = std::env::var(COMPUTER_VARIABLE).unwrap_or_default();
            (
                folder.join("drover-engine.exe"),
                folder.join("images"),
                NameFiles::of_a_windows_computer(&folder, &computer),
            )
        };
        let mut engine = Self::at(system, file, images);
        engine.names = Some(names);
        Some(engine)
    }

    pub fn system(&self) -> &'static str {
        self.system
    }

    pub fn stop(&self) {
        if let Some(mut helper) = locked(&self.running).take() {
            let _ = helper.kill();
            let _ = helper.wait();
        }
    }

    fn present(&self) -> Result<bool, CoreError> {
        match fs::symlink_metadata(&self.file) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn start(&self) -> Result<Helper, CoreError> {
        self.stop();
        if !self.present()? {
            return Err(CoreError::EngineRequired);
        }
        let mut command = self.command(&self.file, &[ask::WORD.to_string()]);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = started(&mut command).map_err(|_| CoreError::EngineUnusable)?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        *locked(&self.running) = Some(child);
        let (input, output) = pipes.ok_or(CoreError::EngineUnusable)?;
        let mut helper = Helper {
            input,
            output: BufReader::new(output),
        };
        match helper.exchange(&[ask::version()]) {
            Ok(_) => Ok(helper),
            Err(_) => {
                self.stop();
                Err(CoreError::EngineRequired)
            }
        }
    }

    pub fn ask(&self, requests: &[String]) -> Result<Vec<Reply>, CoreError> {
        self.asked(requests, ask::only_reads(requests))
    }

    pub fn ask_once(&self, requests: &[String]) -> Result<Vec<Reply>, CoreError> {
        self.asked(requests, false)
    }

    fn asked(&self, requests: &[String], repeatable: bool) -> Result<Vec<Reply>, CoreError> {
        let mut slot = locked(&self.helper);
        let replies = self.ask_the_helper(&mut slot, requests)?;
        if !self.released_if_elevated(&mut slot, &replies) {
            self.lowering_fails.store(false, Ordering::Relaxed);
            return Ok(replies);
        }
        if !repeatable || self.lowering_fails.load(Ordering::Relaxed) {
            return Ok(replies);
        }
        let again = self.ask_the_helper(&mut slot, requests)?;
        let still_elevated = self.released_if_elevated(&mut slot, &again);
        self.lowering_fails.store(still_elevated, Ordering::Relaxed);
        Ok(again)
    }

    fn ask_the_helper(
        &self,
        slot: &mut Option<Helper>,
        requests: &[String],
    ) -> Result<Vec<Reply>, CoreError> {
        let helper = match slot {
            Some(helper) => helper,
            None => slot.insert(self.start()?),
        };
        let outcome = helper.exchange(requests);
        if outcome.is_err() {
            self.release(slot);
        }
        outcome
    }

    fn released_if_elevated(&self, slot: &mut Option<Helper>, replies: &[Reply]) -> bool {
        let elevated = replies.iter().any(ask::not_lowered);
        if elevated {
            self.release(slot);
        }
        elevated
    }

    fn release(&self, slot: &mut Option<Helper>) {
        *slot = None;
        self.stop();
    }

    pub fn open_terminal(
        &self,
        words: &[String],
        output: impl FnMut(Option<Vec<u8>>) + Send + 'static,
    ) -> Result<LocalTerminal, CoreError> {
        let mut command = self.command(&self.file, words);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = started(&mut command).map_err(|_| CoreError::EngineUnreachable)?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let attached = Arc::new(Mutex::new(child));
        let (frames, typed) = channel();
        let terminal = LocalTerminal {
            frames,
            attached: attached.clone(),
        };
        let started = pipes.ok_or(CoreError::EngineUnreachable).and_then(|pipes| {
            let (keys, screen) = pipes;
            thread::Builder::new().spawn(move || type_frames(keys, typed))?;
            thread::Builder::new().spawn(move || relay_screen(screen, &attached, output))?;
            Ok(())
        });
        if let Err(error) = started {
            terminal.close();
            return Err(error);
        }
        Ok(terminal)
    }

    fn installed(&self) -> Result<Option<String>, CoreError> {
        if !self.present()? {
            return Ok(None);
        }
        if !fs::symlink_metadata(&self.file)?.is_file() {
            return Err(engine_cli::install_failure("absent"));
        }
        says_version(&self.file).map(Some)
    }

    pub fn needed(&self) -> Version {
        if self.system == WINDOWS {
            windows_cli::NEEDED
        } else {
            CONVERSING
        }
    }

    pub fn needs_update(&self) -> bool {
        let installed = self.installed().ok().flatten();
        installed
            .and_then(|line| engine_cli::read_version(&line).ok())
            .is_some_and(|installed| installed < self.needed())
    }

    fn folder(&self) -> Result<&Path, CoreError> {
        self.file
            .parent()
            .ok_or_else(|| engine_cli::install_failure("directory"))
    }

    fn incoming(&self) -> Result<PathBuf, CoreError> {
        let ending = self
            .file
            .extension()
            .map(|extension| format!(".{}", extension.to_string_lossy()))
            .unwrap_or_default();
        let name = format!("{INCOMING}.{}{ending}", process::id());
        Ok(self.folder()?.join(name))
    }

    fn reserved_folder(&self) -> Result<&Path, CoreError> {
        let folder = self.folder()?;
        fs::create_dir_all(folder)
            .and_then(|()| reserve(folder, 0o700))
            .map_err(|_| engine_cli::install_failure("directory"))?;
        Ok(folder)
    }

    fn place_beside(&self, file: &ConsoleFile, replacing: bool) -> Result<(), CoreError> {
        let folder = self.reserved_folder()?;
        let path = folder.join(file.name);
        let present = fs::symlink_metadata(&path).is_ok();
        let same = fs::read(&path).is_ok_and(|found| found == file.binary);
        if same || (present && !replacing) {
            return Ok(());
        }
        let incoming = folder.join(format!("{INCOMING}.{}.{}", process::id(), file.name));
        forget(&incoming)?;
        let placed = written_whole(&incoming, file.binary).and_then(|()| {
            let moved = if present {
                swap(&incoming, &path, !cfg!(windows))
            } else {
                fs::hard_link(&incoming, &path)
            };
            moved.map_err(|_| engine_cli::install_failure("place"))
        });
        let cleared = forget(&incoming);
        placed.and(cleared)
    }

    fn repair_beside(&self, engine: &BundledEngine, found: Option<&str>) -> Result<(), CoreError> {
        let offered = engine_cli::offered_version(engine.version)?;
        if found.map(engine_cli::read_version).transpose()? != Some(offered) {
            return Ok(());
        }
        engine
            .console
            .iter()
            .try_for_each(|file| self.place_beside(file, true))
    }

    fn bring(
        &self,
        engine: &BundledEngine,
        incoming: &Path,
        found: Option<&str>,
    ) -> Result<(), CoreError> {
        let expected = engine_cli::version_line(engine_cli::offered_version(engine.version)?);
        self.reserved_folder()?;
        written_whole(incoming, engine.binary)?;
        let said = says_version(incoming).map_err(|_| engine_cli::install_failure("run"))?;
        if said != expected && !said.starts_with(&format!("{expected} build ")) {
            return Err(engine_cli::install_failure("run"));
        }
        if found.is_none() {
            return fs::hard_link(incoming, &self.file).map_err(|error| {
                let reason = match error.kind() {
                    ErrorKind::AlreadyExists => "present",
                    _ => "place",
                };
                engine_cli::install_failure(reason)
            });
        }
        if self.installed()?.as_deref() != found {
            return Err(engine_cli::install_failure("changed"));
        }
        swap(incoming, &self.file, !cfg!(windows)).map_err(|_| engine_cli::install_failure("place"))
    }

    pub fn install(&self, engine: &BundledEngine) -> Result<(), CoreError> {
        self.install_needing(engine, self.needed())
    }

    pub fn install_needing(&self, engine: &BundledEngine, floor: Version) -> Result<(), CoreError> {
        if engine.system != self.system {
            return Err(CoreError::EngineUnsupported);
        }
        let found = self.installed()?;
        let needed = self.needed().max(floor);
        let judged = engine_cli::judge_needing(found.as_deref(), engine.version, needed)?;
        if judged == Survey::Installed {
            return self.repair_beside(engine, found.as_deref());
        }
        for left in entries_named(self.folder()?, ASIDE) {
            let _ = fs::remove_file(&left);
        }
        for file in engine.console {
            self.place_beside(file, found.is_some())?;
        }
        let incoming = self.incoming()?;
        forget(&incoming)?;
        let brought = self.bring(engine, &incoming, found.as_deref());
        let cleared = forget(&incoming);
        *locked(&self.helper) = None;
        self.stop();
        brought.and(cleared)
    }

    pub fn save_image(&self, file_name: &str, data: &[u8]) -> Result<String, CoreError> {
        fs::create_dir_all(&self.images)?;
        reserve(&self.images, 0o700)?;
        for old in entries_named(&self.images, PASTED) {
            if older_than(&old, IMAGE_AGE) {
                forget(&old)?;
            }
        }
        let path = self.images.join(file_name);
        write_private(&path, data)?;
        let path = path.to_str().ok_or(CoreError::ImageUnsupported)?;
        Ok(if self.system == WINDOWS {
            images::typed_in_powershell(path)
        } else {
            images::typed(path)
        })
    }
}

impl Drop for LocalEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    }

    #[test]
    fn what_an_appimage_adds_does_not_reach_the_engine() {
        let inside = variables(&[
            ("APPDIR", "/tmp/.mount_Drover1/"),
            ("APPIMAGE", "/home/dev/Drover.AppImage"),
            ("ARGV0", "Drover.AppImage"),
            ("OWD", "/home/dev"),
            ("GDK_BACKEND", "x11"),
            (
                "PATH",
                "/tmp/.mount_Drover1/usr/bin:/usr/local/bin:/usr/bin",
            ),
            (
                "LD_LIBRARY_PATH",
                "/tmp/.mount_Drover1/usr/lib:/tmp/.mount_Drover1",
            ),
            ("XDG_DATA_DIRS", "/tmp/.mount_Drover1/usr/share:/usr/share"),
            ("GTK_PATH", "/tmp/.mount_Drover1/usr/lib/gtk-3.0"),
            ("NEAR", "/tmp/.mount_Drover12/bin"),
            ("HOME", "/home/dev"),
            ("LANG", "fr_FR.UTF-8"),
        ]);
        assert_eq!(
            clean_environment(inside),
            variables(&[
                ("PATH", "/usr/local/bin:/usr/bin"),
                ("XDG_DATA_DIRS", "/usr/share"),
                ("NEAR", "/tmp/.mount_Drover12/bin"),
                ("HOME", "/home/dev"),
                ("LANG", "fr_FR.UTF-8"),
            ])
        );
        let outside = variables(&[
            ("PATH", "/usr/local/bin:/usr/bin"),
            ("GTK_THEME", "Adwaita:dark"),
            ("ARGV0", "kept"),
        ]);
        assert_eq!(clean_environment(outside.clone()), outside);
        let odd = variables(&[("APPDIR", "/"), ("PATH", "/usr/bin")]);
        assert_eq!(clean_environment(odd.clone()), odd);
    }

    #[test]
    fn the_engine_of_this_computer_has_its_own_place() {
        let home = Path::new("/home/dev");
        let Some(engine) = LocalEngine::of_this_computer(home, Path::new("/data")) else {
            return assert_eq!(system(), None);
        };
        if engine.system() == LINUX {
            assert_eq!(
                engine.file,
                home.join(".local/share/drover/engine/drover-engine")
            );
        } else {
            assert!(engine.file.ends_with("drover-engine/drover-engine.exe"));
        }
    }

    #[test]
    fn a_windows_computer_says_its_account_as_the_engine_does() {
        let named = NameFiles::of_a_windows_computer(Path::new("drover-engine"), "DESK");
        assert_eq!(named.account, "DESK|drover-engine");
        assert_eq!(named.name, Path::new("drover-engine").join("machine.name"));
        assert_eq!(named.rank, Path::new("drover-engine").join("machine.rank"));
        let unnamed = NameFiles::of_a_windows_computer(Path::new("drover-engine"), "");
        assert_eq!(unnamed.account, "");
    }

    #[test]
    fn a_name_file_edited_by_hand_is_read_and_written_like_any_other() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("machine.name");
        let write = |over: &str| write_over(&file, "Next", &[over.to_string()]);
        fs::write(&file, "Mine\r\n").unwrap();
        assert_eq!(first_line(&file).unwrap(), "Mine");
        write("Other").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "Mine\r\n");
        for content in ["Mine\r\n", "\nleft\n", "\r\nleft\n"] {
            fs::write(&file, content).unwrap();
            write("Mine").unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), "Next\n", "{content:?}");
        }
    }

    #[cfg(unix)]
    mod on_this_computer {
        use super::*;
        use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

        const EARLIER: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.8.0 contract 1'\n";
        const NEWER: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.9.0 contract 1'\n";
        const CONVERSING: &[u8] = b"#!/bin/sh\n[ \"$1\" = ask ] || { echo 'drover-engine 0.9.0 contract 1'; exit 0; }\nwhile read -r line; do case \"$line\" in version) printf 'ok\\ndrover-engine 0.9.0 contract 1\\n//end\\n';; list) printf 'ok\\n//|drv_a_bash_1|0|5|1|||||/srv\\n__drover_now|9\\n//end\\n';; *) printf 'no protocol\\n//end\\n';; esac; done\n";

        const LATEST: &[u8] = b"#!/bin/sh\n[ \"$1\" = ask ] || { echo 'drover-engine 0.29.0 contract 1'; exit 0; }\nwhile read -r line; do case \"$line\" in version) printf 'ok\\ndrover-engine 0.29.0 contract 1\\n//end\\n';; list) printf 'ok\\n//|drv_a_bash_1|0|5|1|||||/srv\\n__drover_now|9\\n//end\\n';; *) printf 'no protocol\\n//end\\n';; esac; done\n";

        struct Computer {
            home: tempfile::TempDir,
            engine: LocalEngine,
        }

        fn empty() -> Computer {
            let home = tempfile::tempdir().unwrap();
            let file = home.path().join("share/engine/drover-engine");
            let engine = LocalEngine::at(LINUX, file, home.path().join("images"));
            Computer { home, engine }
        }

        fn carried(binary: &'static [u8], version: &'static str) -> BundledEngine {
            BundledEngine {
                system: LINUX,
                version,
                binary,
                sha256: "",
                console: &[],
            }
        }

        impl Computer {
            fn holding(binary: &[u8]) -> Self {
                let computer = empty();
                fs::create_dir_all(computer.engine.file.parent().unwrap()).unwrap();
                fs::write(&computer.engine.file, binary).unwrap();
                reserve(&computer.engine.file, 0o700).unwrap();
                computer
            }

            fn folder(&self) -> Vec<String> {
                let entries = fs::read_dir(self.engine.file.parent().unwrap()).unwrap();
                entries
                    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                    .collect()
            }

            fn identity(&self) -> (u64, Vec<u8>) {
                let file = &self.engine.file;
                (
                    fs::symlink_metadata(file).unwrap().ino(),
                    fs::read(file).unwrap(),
                )
            }
        }

        #[test]
        fn the_engine_is_written_checked_and_reserved_to_the_user() {
            let computer = empty();
            assert_eq!(
                computer.engine.ask(&[ask::list()]).unwrap_err().code(),
                "engine_required"
            );
            assert!(!computer.home.path().join("share").exists());
            computer.engine.install(&carried(NEWER, "0.9.0")).unwrap();
            assert_eq!(fs::read(&computer.engine.file).unwrap(), NEWER);
            let rights = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
            assert_eq!(rights(&computer.engine.file), 0o700);
            assert_eq!(rights(computer.engine.file.parent().unwrap()), 0o700);
            assert_eq!(computer.folder(), ["drover-engine"]);
            let kept = computer.identity();
            computer.engine.install(&carried(NEWER, "0.9.0")).unwrap();
            assert_eq!(computer.identity(), kept);
            let other = computer.engine.install(&BundledEngine {
                system: WINDOWS,
                ..carried(NEWER, "0.9.0")
            });
            assert_eq!(other.unwrap_err().code(), "engine_unsupported");
        }

        #[test]
        fn an_older_engine_is_replaced_only_by_a_newer_one_that_runs() {
            let computer = Computer::holding(EARLIER);
            let kept = computer.identity();
            let silent: &[u8] = b"#!/bin/sh\nexit 0\n";
            let other_contract: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.9.0 contract 2'\n";
            let not_a_program: &[u8] = b"\x7fELF and nothing that runs";
            for (binary, version) in [
                (silent, "0.9.0"),
                (other_contract, "0.9.0"),
                (not_a_program, "0.9.0"),
                (NEWER, "0.9.1"),
            ] {
                let refused = computer.engine.install(&carried(binary, version));
                assert_eq!(refused.unwrap_err().code(), "engine_install_failed");
                assert_eq!(computer.identity(), kept);
                assert_eq!(computer.folder(), ["drover-engine"]);
            }
            for older in ["0.8.0", "0.7.0"] {
                computer.engine.install(&carried(NEWER, older)).unwrap();
                assert_eq!(computer.identity(), kept);
            }
            assert!(computer.engine.install(&carried(NEWER, "0.9; id")).is_err());
            computer.engine.install(&carried(NEWER, "0.9.0")).unwrap();
            assert_eq!(fs::read(&computer.engine.file).unwrap(), NEWER);
            assert_eq!(computer.folder(), ["drover-engine"]);
        }

        #[test]
        fn the_engine_of_a_windows_computer_is_updated_to_one_with_one_list_of_tabs() {
            let keeping: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.29.0 contract 1'\n";
            let on_windows = |computer: Computer| Computer {
                engine: LocalEngine::at(
                    WINDOWS,
                    computer.engine.file.clone(),
                    computer.engine.images.clone(),
                ),
                home: computer.home,
            };
            let linux = Computer::holding(LATEST);
            assert_eq!(linux.engine.needed(), (0, 29, 0));
            assert!(!linux.engine.needs_update());
            let kept = linux.identity();
            linux.engine.install(&carried(keeping, "0.29.0")).unwrap();
            assert_eq!(linux.identity(), kept);
            let windows = on_windows(Computer::holding(NEWER));
            assert_eq!(windows.engine.needed(), (0, 29, 0));
            assert!(windows.engine.needs_update());
            let bundled = BundledEngine {
                system: WINDOWS,
                ..carried(keeping, "0.29.0")
            };
            windows.engine.install(&bundled).unwrap();
            assert_eq!(fs::read(&windows.engine.file).unwrap(), keeping);
            assert!(!windows.engine.needs_update());
            assert_eq!(windows.folder(), ["drover-engine"]);
        }

        const CONSOLE: [ConsoleFile; 2] = [
            ConsoleFile {
                name: "conpty.dll",
                binary: b"the library of the console",
                sha256: "",
            },
            ConsoleFile {
                name: "OpenConsole.exe",
                binary: b"the program of the console",
                sha256: "",
            },
        ];

        fn with_its_console(binary: &'static [u8], version: &'static str) -> BundledEngine {
            BundledEngine {
                console: &CONSOLE,
                ..carried(binary, version)
            }
        }

        fn sorted(mut names: Vec<String>) -> Vec<String> {
            names.sort();
            names
        }

        #[test]
        fn the_console_files_come_with_the_engine_and_one_in_place_is_kept() {
            let whole = ["OpenConsole.exe", "conpty.dll", "drover-engine"];
            let computer = empty();
            let folder = computer.engine.file.parent().unwrap().to_path_buf();
            computer
                .engine
                .install(&with_its_console(LATEST, "0.29.0"))
                .unwrap();
            assert_eq!(sorted(computer.folder()), whole);
            for file in CONSOLE {
                assert_eq!(fs::read(folder.join(file.name)).unwrap(), file.binary);
            }

            let other = empty();
            let folder = other.engine.file.parent().unwrap().to_path_buf();
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("conpty.dll"), b"another library").unwrap();
            other
                .engine
                .install(&with_its_console(LATEST, "0.29.0"))
                .unwrap();
            assert_eq!(sorted(other.folder()), whole);
            assert_eq!(
                fs::read(folder.join("conpty.dll")).unwrap(),
                b"another library"
            );
            assert_eq!(
                fs::read(folder.join("OpenConsole.exe")).unwrap(),
                CONSOLE[1].binary
            );
        }

        #[test]
        fn only_the_update_of_the_engine_replaces_a_console_file_that_differs() {
            let whole = ["OpenConsole.exe", "conpty.dll", "drover-engine"];
            let computer = Computer::holding(NEWER);
            let folder = computer.engine.file.parent().unwrap().to_path_buf();
            fs::write(folder.join("conpty.dll"), b"another library").unwrap();
            fs::write(folder.join("OpenConsole.exe"), CONSOLE[1].binary).unwrap();
            let kept = fs::symlink_metadata(folder.join("OpenConsole.exe")).unwrap();
            computer
                .engine
                .install(&with_its_console(LATEST, "0.29.0"))
                .unwrap();
            assert_eq!(fs::read(&computer.engine.file).unwrap(), LATEST);
            for file in CONSOLE {
                assert_eq!(fs::read(folder.join(file.name)).unwrap(), file.binary);
            }
            let after = fs::symlink_metadata(folder.join("OpenConsole.exe")).unwrap();
            assert_eq!(after.modified().unwrap(), kept.modified().unwrap());
            assert_eq!(sorted(computer.folder()), whole);

            fs::write(folder.join("conpty.dll"), b"changed since").unwrap();
            computer
                .engine
                .install(&with_its_console(NEWER, "0.9.0"))
                .unwrap();
            assert_eq!(
                fs::read(folder.join("conpty.dll")).unwrap(),
                b"changed since"
            );
        }

        #[test]
        fn installing_the_same_version_again_repairs_its_console_files() {
            let whole = ["OpenConsole.exe", "conpty.dll", "drover-engine"];
            let computer = empty();
            let folder = computer.engine.file.parent().unwrap().to_path_buf();
            let engine = with_its_console(LATEST, "0.29.0");
            computer.engine.install(&engine).unwrap();
            fs::write(folder.join("conpty.dll"), b"cut sho").unwrap();
            fs::remove_file(folder.join("OpenConsole.exe")).unwrap();
            computer.engine.install(&engine).unwrap();
            for file in CONSOLE {
                assert_eq!(fs::read(folder.join(file.name)).unwrap(), file.binary);
            }
            assert_eq!(fs::read(&computer.engine.file).unwrap(), LATEST);
            assert_eq!(sorted(computer.folder()), whole);
        }

        const LEFT_ELEVATED: &[u8] = b"#!/bin/sh\n[ \"$1\" = ask ] || exit 0\necho started >> \"$0.starts\"\nif [ -e \"$0.lowered\" ]; then said=ok; else said='no not_lowered'; [ -e \"$0.stuck\" ] || : > \"$0.lowered\"; fi\nwhile read -r line; do case \"$line\" in version) printf 'ok\\ndrover-engine 0.26.0 contract 1\\n//end\\n';; list) printf '%s\\n//end\\n' \"$said\"; [ \"$said\" = ok ] || exit 0;; *) printf '%s\\n//end\\n' \"$said\";; esac; done\n";

        fn starts(computer: &Computer) -> usize {
            let written = computer.engine.file.with_file_name("drover-engine.starts");
            fs::read_to_string(written).unwrap().lines().count()
        }

        #[test]
        fn a_helper_left_elevated_is_replaced_and_asked_again_for_a_listing() {
            let computer = Computer::holding(LEFT_ELEVATED);
            let listed = computer.engine.ask(&[ask::version(), ask::list()]).unwrap();
            assert_eq!(listed[1], Ok(String::new()));
            assert_eq!(starts(&computer), 2);
            computer.engine.ask(&[ask::list()]).unwrap();
            assert_eq!(starts(&computer), 2);
        }

        #[test]
        fn a_change_refused_by_a_helper_left_elevated_is_never_sent_again() {
            let computer = Computer::holding(LEFT_ELEVATED);
            let kill = ask::kill("drv_a_bash_1").unwrap();
            let replies = computer.engine.ask(&[kill]).unwrap();
            assert_eq!(replies, [Err("not_lowered".to_string())]);
            assert_eq!(starts(&computer), 1);
            let listed = computer.engine.ask(&[ask::list()]).unwrap();
            assert_eq!(listed, [Ok(String::new())]);
            assert_eq!(starts(&computer), 2);
        }

        #[test]
        fn an_engine_that_never_lowers_itself_is_started_once_for_each_listing() {
            let computer = Computer::holding(LEFT_ELEVATED);
            let beside = |name: &str| computer.engine.file.with_file_name(name);
            let refused = [Err("not_lowered".to_string())];
            fs::write(beside("drover-engine.stuck"), "").unwrap();
            for expected in [2, 3, 4] {
                assert_eq!(computer.engine.ask(&[ask::list()]).unwrap(), refused);
                assert_eq!(starts(&computer), expected);
            }
            fs::remove_file(beside("drover-engine.stuck")).unwrap();
            assert_eq!(computer.engine.ask(&[ask::list()]).unwrap(), refused);
            let listed = [Ok(String::new())];
            assert_eq!(computer.engine.ask(&[ask::list()]).unwrap(), listed);
            assert_eq!(starts(&computer), 6);

            fs::remove_file(beside("drover-engine.lowered")).unwrap();
            computer.engine.stop();
            assert!(computer.engine.ask(&[ask::list()]).is_err());
            assert_eq!(computer.engine.ask(&[ask::list()]).unwrap(), listed);
            assert_eq!(starts(&computer), 8);
        }

        #[test]
        fn an_engine_that_cannot_converse_is_updated_by_one_that_can() {
            let computer = Computer::holding(NEWER);
            let before = computer.engine.ask(&[ask::list()]).unwrap_err();
            assert_eq!(before.code(), "engine_required");
            assert!(computer.engine.needs_update());
            let same = carried(CONVERSING, "0.9.0");
            computer.engine.install(&same).unwrap();
            assert_eq!(fs::read(&computer.engine.file).unwrap(), NEWER);
            computer.engine.install(&carried(LATEST, "0.29.0")).unwrap();
            assert_eq!(fs::read(&computer.engine.file).unwrap(), LATEST);
            assert!(!computer.engine.needs_update());
            let listed = computer.engine.ask(&[ask::list()]).unwrap();
            assert!(listed[0].as_ref().unwrap().contains("drv_a_bash_1"));
            assert_eq!(computer.folder(), ["drover-engine"]);
            assert!(!empty().engine.needs_update());
        }

        #[test]
        fn an_engine_that_never_answers_is_not_waited_for() {
            let silent = Computer::holding(b"#!/bin/sh\nexec sleep 30\n");
            let asked = std::time::Instant::now();
            let heard = says_version_within(&silent.engine.file, Duration::from_millis(300));
            assert_eq!(heard.unwrap_err().code(), "engine_unusable");
            assert!(asked.elapsed() < Duration::from_secs(10));
            let endless = Computer::holding(b"#!/bin/sh\nexec yes drover-engine\n");
            assert!(says_version(&endless.engine.file).is_err());
            let unending = Computer::holding(
                b"#!/bin/sh\n[ \"$1\" = ask ] || exit 0\nread -r line; exec yes | tr -d '\\n'\n",
            );
            let asked = unending.engine.ask(&[ask::list()]);
            assert_eq!(asked.unwrap_err().code(), "engine_required");
        }

        #[test]
        fn an_engine_of_another_contract_or_a_link_is_never_replaced() {
            let other: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.8.0 contract 2'\n";
            let foreign = Computer::holding(other);
            let kept = foreign.identity();
            let refused = foreign.engine.install(&carried(NEWER, "0.9.0"));
            assert_eq!(refused.unwrap_err().code(), "engine_version");
            assert_eq!(foreign.identity(), kept);

            let linked = empty();
            let aside = linked.home.path().join("aside");
            fs::write(&aside, EARLIER).unwrap();
            reserve(&aside, 0o700).unwrap();
            fs::create_dir_all(linked.engine.file.parent().unwrap()).unwrap();
            symlink(&aside, &linked.engine.file).unwrap();
            let refused = linked.engine.install(&carried(NEWER, "0.9.0"));
            assert_eq!(refused.unwrap_err().code(), "engine_install_failed");
            assert_eq!(fs::read(&aside).unwrap(), EARLIER);
        }

        #[test]
        fn a_replacement_in_two_steps_puts_the_old_file_back_when_the_new_one_is_missing() {
            let computer = Computer::holding(EARLIER);
            let file = &computer.engine.file;
            let incoming = file.with_file_name(".incoming.1");
            assert!(swap(&incoming, file, false).is_err());
            assert_eq!(fs::read(file).unwrap(), EARLIER);
            assert_eq!(computer.folder(), ["drover-engine"]);
            fs::write(&incoming, NEWER).unwrap();
            swap(&incoming, file, false).unwrap();
            assert_eq!(fs::read(file).unwrap(), NEWER);
            assert_eq!(computer.folder(), ["drover-engine"]);
        }

        #[test]
        fn one_helper_answers_every_request_until_it_is_stopped() {
            let computer = Computer::holding(CONVERSING);
            let asked = [ask::version(), ask::list(), "run\tid\n".to_string()];
            let replies = computer.engine.ask(&asked).unwrap();
            assert_eq!(
                replies[0],
                Ok("drover-engine 0.9.0 contract 1\n".to_string())
            );
            assert!(replies[1].as_ref().unwrap().starts_with("//|drv_a_bash_1|"));
            assert_eq!(replies[2], Err("protocol".to_string()));
            let helper = locked(&computer.engine.running).as_ref().unwrap().id();
            computer.engine.ask(&[ask::list()]).unwrap();
            assert_eq!(
                locked(&computer.engine.running).as_ref().unwrap().id(),
                helper
            );
            computer.engine.stop();
            assert_eq!(
                computer.engine.ask(&[ask::list()]).unwrap_err().code(),
                "engine_unreachable"
            );
            computer.engine.ask(&[ask::list()]).unwrap();
            assert_ne!(
                locked(&computer.engine.running).as_ref().unwrap().id(),
                helper
            );
        }

        #[test]
        fn an_engine_that_cannot_converse_or_run_is_not_an_empty_list() {
            let earlier = Computer::holding(EARLIER);
            assert_eq!(
                earlier.engine.ask(&[ask::list()]).unwrap_err().code(),
                "engine_required"
            );
            let broken = Computer::holding(b"\x7fELF and nothing that runs");
            assert_eq!(
                broken.engine.ask(&[ask::list()]).unwrap_err().code(),
                "engine_unusable"
            );
        }

        #[test]
        fn a_pasted_image_is_kept_for_the_user_only_and_old_ones_leave() {
            let computer = empty();
            let typed = computer.engine.save_image("paste-1.png", b"image").unwrap();
            let path = computer.home.path().join("images/paste-1.png");
            assert_eq!(typed, path.to_str().unwrap());
            assert_eq!(fs::read(&path).unwrap(), b"image");
            let rights = fs::metadata(&path).unwrap().permissions().mode() & 0o7777;
            assert_eq!(rights, 0o600);
            let old = fs::File::options().write(true).open(&path).unwrap();
            old.set_modified(SystemTime::now() - 2 * IMAGE_AGE).unwrap();
            computer.engine.save_image("paste-2.png", b"next").unwrap();
            assert!(!path.exists());
        }
    }
}
