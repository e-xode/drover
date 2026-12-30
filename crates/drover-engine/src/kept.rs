use crate::failure::{report, Failure};
use crate::names::TabKind;
use crate::protocol::Request;
use crate::protocol::{directory, number, position, tab_name, title, NAMES_MAX};
use std::collections::BTreeSet;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::process;
use std::time::Duration;

pub const KEPT_ROW: &str = "//kept|1";
pub const UNSAVED_ROW: &str = "//unsaved|1";
pub const SIZE_MAX: u64 = 1 << 20;
const HEADER: &str = "drover-tabs 1";
const SEPARATOR: char = '\t';
const RESTORES_WITH_AGENTS: u32 = 3;
const RESTORE_PAUSE: Duration = Duration::from_secs(600);
const CONVERSATION_LENGTH: usize = 36;
const CONVERSATION_DASHES: [usize; 4] = [8, 13, 18, 23];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    Claude,
    Opencode,
}

impl Word {
    pub fn of(kind: TabKind) -> Option<Self> {
        match kind {
            TabKind::Claude => Some(Word::Claude),
            TabKind::Opencode => Some(Word::Opencode),
            TabKind::Bash => None,
        }
    }

    pub fn kind(self) -> TabKind {
        match self {
            Word::Claude => TabKind::Claude,
            Word::Opencode => TabKind::Opencode,
        }
    }

    pub fn as_str(self) -> &'static str {
        self.kind().as_str()
    }

    pub fn parse(value: &str) -> Option<Self> {
        TabKind::parse(value).and_then(Word::of)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub order: Option<u32>,
    pub title: String,
    pub directory: String,
    pub agent: Option<Word>,
    pub conversation: Option<String>,
}

fn optional<T>(value: &str, parse: impl Fn(&str) -> Option<T>) -> Option<Option<T>> {
    if value.is_empty() {
        Some(None)
    } else {
        parse(value).map(Some)
    }
}

pub fn valid_conversation(value: &str) -> bool {
    value.len() == CONVERSATION_LENGTH
        && value.bytes().enumerate().all(|(index, byte)| {
            if CONVERSATION_DASHES.contains(&index) {
                byte == b'-'
            } else {
                matches!(byte, b'0'..=b'9' | b'a'..=b'f')
            }
        })
}

impl Entry {
    pub fn parse(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split(SEPARATOR).collect();
        let [name, order, text, folder, agent, conversation] = fields[..] else {
            return None;
        };
        Some(Self {
            name: tab_name(name).ok()?,
            order: optional(order, |value| position(value).ok())?,
            title: title(text).ok()?,
            directory: directory(folder).ok()?,
            agent: optional(agent, Word::parse)?,
            conversation: optional(conversation, |value| {
                valid_conversation(value).then(|| value.to_string())
            })?,
        })
    }

    fn line(&self) -> String {
        let order = self.order.map(|position| position.to_string());
        [
            self.name.as_str(),
            order.as_deref().unwrap_or_default(),
            &self.title,
            &self.directory,
            self.agent.map_or("", Word::as_str),
            self.conversation.as_deref().unwrap_or_default(),
        ]
        .join(&SEPARATOR.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub starts: u32,
    pub entries: Vec<Entry>,
}

impl Kept {
    pub fn parse(content: &[u8]) -> Option<Self> {
        let mut lines = content
            .split(|byte| *byte == b'\n')
            .map(|line| std::str::from_utf8(line).ok());
        let starts = lines.next()??.strip_prefix(HEADER)?.strip_prefix(' ')?;
        let starts = number(starts).ok()?;
        let mut names = BTreeSet::new();
        let entries = lines
            .filter_map(|line| Entry::parse(line?))
            .filter(|entry| names.insert(entry.name.clone()))
            .take(NAMES_MAX)
            .collect();
        Some(Self { starts, entries })
    }

    pub fn rows(&self) -> String {
        let rows: String = self
            .entries
            .iter()
            .map(|entry| {
                format!(
                    "//|{}|0|0|0|-|{}|{}|{}|{}\n",
                    entry.name,
                    entry.agent.map_or("", Word::as_str),
                    entry
                        .order
                        .map(|position| position.to_string())
                        .unwrap_or_default(),
                    entry.title,
                    entry.directory
                )
            })
            .collect();
        format!("{rows}{KEPT_ROW}\n")
    }

    pub fn encode(&self) -> String {
        let mut text = format!("{HEADER} {}\n", self.starts);
        for entry in &self.entries {
            let line = entry.line();
            if Entry::parse(&line).as_ref() == Some(entry) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        text
    }
}

#[cfg(target_os = "linux")]
fn owned(metadata: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.uid() == crate::runtime::own_uid()
}

#[cfg(windows)]
fn owned(_metadata: &Metadata) -> bool {
    true
}

pub fn read(path: &Path) -> Result<Option<Kept>, Failure> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() || !owned(&metadata) || metadata.len() > SIZE_MAX {
        return Err(Failure::UnsafeRuntime);
    }
    let mut content = Vec::new();
    File::open(path)?.take(SIZE_MAX).read_to_end(&mut content)?;
    Kept::parse(&content)
        .map(Some)
        .ok_or(Failure::UnsafeRuntime)
}

#[cfg(target_os = "linux")]
fn private_folder(folder: &Path) -> io::Result<()> {
    use std::fs::{DirBuilder, Permissions};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let metadata = fs::symlink_metadata(folder)?;
    if !metadata.is_dir() || !owned(&metadata) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    if metadata.permissions().mode() & 0o777 != 0o700 {
        fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(windows)]
fn private_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}

#[cfg(target_os = "linux")]
fn new_private_file() -> OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    options
}

#[cfg(windows)]
fn new_private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    options
}

#[cfg(target_os = "linux")]
fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

#[cfg(windows)]
fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub fn write(path: &Path, text: &str) -> io::Result<()> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(ErrorKind::InvalidInput.into());
    };
    private_folder(folder)?;
    let temporary = folder.join(format!(".{}.{}", name.to_string_lossy(), process::id()));
    remove_if_there(&temporary)?;
    let written = new_private_file()
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, path));
    if let Err(error) = written {
        if let Err(left) = remove_if_there(&temporary) {
            report(left);
        }
        return Err(error);
    }
    sync_folder(folder)
}

pub fn delete(path: &Path) {
    if matches!(read(path), Ok(Some(_))) {
        if let Err(error) = remove_if_there(path) {
            report(error);
        }
    }
}

pub fn age(path: &Path) -> Duration {
    fs::symlink_metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|written| written.elapsed().ok())
        .unwrap_or_default()
}

pub fn types_agents(starts: u32) -> bool {
    starts < RESTORES_WITH_AGENTS
}

pub fn may_start(starts: u32, age: Duration) -> bool {
    types_agents(starts) || age >= RESTORE_PAUSE
}

pub fn waiting(path: &Path) -> Option<Kept> {
    read(path).ok()?.filter(|kept| !kept.entries.is_empty())
}

fn at_rest(own: &Path, above: Option<&Path>) -> Option<Kept> {
    let lists = [Some(own), above].into_iter().flatten();
    let (kept, youngest) = lists
        .filter_map(|path| waiting(path).map(|kept| (kept, age(path))))
        .reduce(|(own, young), (above, age)| (merged(own, &above), young.min(age)))?;
    (!may_start(kept.starts, youngest)).then_some(kept)
}

fn numbered(name: &str) -> Option<&str> {
    name.rsplit_once('_').map(|(stem, _)| stem)
}

fn same_but_the_number(one: &Entry, other: &Entry) -> bool {
    numbered(&one.name) == numbered(&other.name)
        && Entry {
            name: other.name.clone(),
            ..one.clone()
        } == *other
}

fn claim(own: &[Entry], claimed: &mut [bool], matches: impl Fn(&Entry) -> bool) -> bool {
    let found = own
        .iter()
        .zip(claimed.iter_mut())
        .find(|(held, claimed)| !**claimed && matches(held));
    found.map(|(_, claimed)| *claimed = true).is_some()
}

fn renamed_before(entry: &Entry, own: &[Entry], claimed: &mut [bool]) -> bool {
    let another_under_its_name = own
        .iter()
        .any(|held| held.name == entry.name && held != entry);
    another_under_its_name && claim(own, claimed, |held| same_but_the_number(held, entry))
}

fn free_name(name: &str, taken: &[&[Entry]]) -> Option<String> {
    let free = |candidate: &str| {
        !taken
            .iter()
            .any(|entries| entries.iter().any(|entry| entry.name == candidate))
    };
    if free(name) {
        return Some(name.to_string());
    }
    let stem = numbered(name)?;
    (1..=u32::MAX)
        .map(|number| format!("{stem}_{number}"))
        .find(|candidate| free(candidate))
}

pub fn merged(mut own: Kept, above: &Kept) -> Kept {
    let before = own.entries.clone();
    let mut claimed = vec![false; before.len()];
    let unchanged: Vec<bool> = above
        .entries
        .iter()
        .map(|entry| claim(&before, &mut claimed, |held| held == entry))
        .collect();
    for (entry, unchanged) in above.entries.iter().zip(unchanged) {
        if unchanged || renamed_before(entry, &before, &mut claimed) {
            continue;
        }
        let taken = own.entries.iter().any(|held| held.name == entry.name);
        let name = if taken {
            free_name(&entry.name, &[&own.entries, &above.entries])
        } else {
            Some(entry.name.clone())
        };
        if let Some(name) = name {
            own.entries.push(Entry {
                name,
                ..entry.clone()
            });
        }
    }
    own.starts = own.starts.max(above.starts);
    own
}

pub fn absorb(own: &Path, above: &Path) -> Result<(), Failure> {
    let Some(left) = read(above)? else {
        return Ok(());
    };
    let held = read(own)?.unwrap_or_default();
    let all = merged(held.clone(), &left);
    if all != held {
        let text = all.encode();
        let whole =
            text.len() as u64 <= SIZE_MAX && Kept::parse(text.as_bytes()).as_ref() == Some(&all);
        if !whole {
            return Err(Failure::TooManyTabs);
        }
        write(own, &text)?;
    }
    delete(above);
    Ok(())
}

pub fn answer_at_rest(
    own: &Path,
    above: Option<&Path>,
    request: &Request,
) -> Option<Result<String, Failure>> {
    match request {
        Request::List => at_rest(own, above).map(|kept| Ok(kept.rows())),
        Request::Has(name) => at_rest(own, above).map(|kept| {
            let held = kept.entries.iter().any(|entry| entry.name == *name);
            held.then(String::new).ok_or(Failure::UnknownTab)
        }),
        _ => None,
    }
}

fn shares_folder(entry: &Entry, others: &[Entry]) -> bool {
    others
        .iter()
        .any(|other| other.agent == entry.agent && other.directory == entry.directory)
}

fn resume_word(
    entries: &[Entry],
    index: usize,
    has_transcript: &impl Fn(&str) -> bool,
) -> Option<String> {
    let entry = &entries[index];
    let (earlier, later) = (&entries[..index], &entries[index + 1..]);
    let word = entry.agent?;
    let program = word.as_str();
    let resumed = match (word, entry.conversation.as_deref()) {
        (Word::Claude, Some(id)) if valid_conversation(id) && has_transcript(id) => {
            format!("{program} --resume {id}")
        }
        (Word::Claude, Some(_)) => program.to_string(),
        (Word::Claude, None) if shares_folder(entry, earlier) || shares_folder(entry, later) => {
            format!("{program} --resume")
        }
        (Word::Opencode, _) if shares_folder(entry, earlier) => program.to_string(),
        (Word::Claude, None) | (Word::Opencode, _) => format!("{program} --continue"),
    };
    Some(resumed)
}

pub fn resume_words(
    entries: &[Entry],
    has_transcript: impl Fn(&str) -> bool,
) -> Vec<Option<String>> {
    (0..entries.len())
        .map(|index| resume_word(entries, index, &has_transcript))
        .collect()
}

pub fn spelled(word: &str, program: &str) -> String {
    match word.split_once(' ') {
        Some((_, arguments)) => format!("{program} {arguments}"),
        None => program.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0f8a2b1c-3d4e-4f50-9a6b-7c8d9e0f1a2b";
    const OTHER: &str = "11111111-2222-3333-4444-555555555555";

    #[cfg(target_os = "linux")]
    const FOLDER: &str = "/srv/it's; $(id) | `x`";
    #[cfg(windows)]
    const FOLDER: &str = r"C:\work\it's; $(id) `x`";
    #[cfg(target_os = "linux")]
    const ELSEWHERE: &str = "/srv/été";
    #[cfg(windows)]
    const ELSEWHERE: &str = r"C:\été";

    fn entry(name: &str, directory: &str, agent: Option<Word>, id: Option<&str>) -> Entry {
        Entry {
            name: name.to_string(),
            order: None,
            title: String::new(),
            directory: directory.to_string(),
            agent,
            conversation: id.map(str::to_string),
        }
    }

    #[test]
    fn a_list_reads_back_what_it_wrote() {
        let kept = Kept {
            starts: 2,
            entries: vec![
                Entry {
                    order: Some(1001),
                    title: "l'été; rm -rf ~ $(id) `x` \"y\"".to_string(),
                    ..entry("drv_api_claude_1", FOLDER, Some(Word::Claude), Some(ID))
                },
                entry("drv_api_bash_1", ELSEWHERE, None, None),
                entry("drv_api_opencode_1", ELSEWHERE, Some(Word::Opencode), None),
            ],
        };
        assert_eq!(Kept::parse(kept.encode().as_bytes()), Some(kept));
    }

    #[test]
    fn a_tab_of_a_session_with_a_typed_name_is_kept_whole() {
        let name = "drv_t--e--xode-0-audio-1-synth_bash_1";
        let kept = Kept {
            starts: 0,
            entries: vec![entry(name, ELSEWHERE, None, None)],
        };
        assert_eq!(Kept::parse(kept.encode().as_bytes()), Some(kept));
    }

    #[test]
    fn a_field_that_would_break_a_line_keeps_the_entry_out() {
        for broken in ["a\tb", "a\nb", "a\rb"] {
            let kept = Kept {
                starts: 0,
                entries: vec![
                    Entry {
                        title: broken.to_string(),
                        ..entry("drv_a_bash_1", ELSEWHERE, None, None)
                    },
                    entry("drv_b_bash_1", &format!("{ELSEWHERE}{broken}"), None, None),
                    entry("drv_c_bash_1", ELSEWHERE, Some(Word::Claude), Some(broken)),
                    entry("drv_d_bash_1", ELSEWHERE, None, None),
                ],
            };
            let read = Kept::parse(kept.encode().as_bytes()).unwrap();
            assert_eq!(read.entries.len(), 1, "{broken:?}");
            assert_eq!(read.entries[0].name, "drv_d_bash_1");
        }
    }

    #[test]
    fn a_bad_line_is_skipped_and_a_name_is_kept_once() {
        let good = entry("drv_a_bash_1", ELSEWHERE, None, None).line();
        let text = [
            "drover-tabs 1 0",
            "drv_a_bash_1;id\t\t\t/srv\t\t",
            "drv_a_bash_2\t\t\trelative\t\t",
            "drv_a_bash_3\t0\t\t/srv\t\t",
            "drv_a_bash_4\t\t\t/srv\tvim\t",
            "drv_a_claude_5\t\t\t/srv\tclaude\t$(id)",
            "drv_a_claude_6\t\t\t/srv\tclaude",
            "drv_a_claude_7\t\t\t/srv\tclaude\t\textra",
            &good,
            &good,
        ]
        .join("\n");
        let read = Kept::parse(text.as_bytes()).unwrap();
        assert_eq!(read.entries, [entry("drv_a_bash_1", ELSEWHERE, None, None)]);
        for header in ["", "drover-tabs 2 0", "drover-tabs 1", "drover-tabs 1 x"] {
            assert_eq!(Kept::parse(header.as_bytes()), None, "{header:?}");
        }
    }

    #[test]
    fn bytes_that_are_not_text_lose_their_line_only() {
        let good = entry("drv_a_bash_1", ELSEWHERE, None, None);
        let mut content = b"drover-tabs 1 0\ndrv_b_bash_1\t\t\xff\t/srv\t\t\n".to_vec();
        content.extend_from_slice(good.line().as_bytes());
        content.extend_from_slice(b"\n\xc3\n");
        assert_eq!(
            Kept::parse(&content).unwrap().entries,
            std::slice::from_ref(&good)
        );
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("machine.tabs");
        fs::write(&path, content).unwrap();
        assert_eq!(read(&path).unwrap().unwrap().entries, [good]);
    }

    #[test]
    fn a_conversation_is_a_lowercase_uuid_and_nothing_else() {
        assert!(valid_conversation(ID));
        for other in [
            "",
            "0F8A2B1C-3D4E-4F50-9A6B-7C8D9E0F1A2B",
            "0f8a2b1c3d4e4f509a6b7c8d9e0f1a2b",
            "0f8a2b1c-3d4e-4f50-9a6b-7c8d9e0f1a2",
            "0f8a2b1c-3d4e-4f50-9a6b-7c8d9e0f1a2bb",
            "0f8a2b1c-3d4e-4f50-9a6b-7c8d9e0f;id1",
            "../../../../../../../../etc/passwd01",
            "--dangerously-skip-permissions------",
        ] {
            assert!(!valid_conversation(other), "{other:?}");
        }
    }

    #[test]
    fn each_tab_is_resumed_by_a_word_of_the_table() {
        let entries = [
            entry("drv_a_claude_1", ELSEWHERE, Some(Word::Claude), Some(ID)),
            entry("drv_a_claude_2", ELSEWHERE, Some(Word::Claude), Some(OTHER)),
            entry("drv_a_claude_3", ELSEWHERE, Some(Word::Claude), None),
            entry("drv_b_claude_1", FOLDER, Some(Word::Claude), None),
            entry("drv_a_opencode_1", ELSEWHERE, Some(Word::Opencode), None),
            entry("drv_a_opencode_2", ELSEWHERE, Some(Word::Opencode), None),
            entry("drv_b_opencode_1", FOLDER, Some(Word::Opencode), None),
            entry("drv_a_bash_1", ELSEWHERE, None, None),
        ];
        let words = resume_words(&entries, |id| id == ID);
        let expected = [
            Some(format!("claude --resume {ID}")),
            Some("claude".to_string()),
            Some("claude --resume".to_string()),
            Some("claude --continue".to_string()),
            Some("opencode --continue".to_string()),
            Some("opencode".to_string()),
            Some("opencode --continue".to_string()),
            None,
        ];
        assert_eq!(words, expected);
        assert_eq!(
            spelled("claude --continue", "claude.cmd"),
            "claude.cmd --continue"
        );
        assert_eq!(spelled("opencode", "opencode.cmd"), "opencode.cmd");
    }

    #[test]
    fn after_three_short_lives_only_a_long_pause_starts_again() {
        let soon = Duration::from_secs(30);
        assert!(may_start(0, soon) && may_start(2, soon));
        assert!(!may_start(3, soon) && !may_start(40, soon));
        assert!(may_start(3, RESTORE_PAUSE));
        assert!(types_agents(2) && !types_agents(3));
    }

    fn kept_of(entries: &[Entry]) -> Kept {
        Kept {
            starts: 0,
            entries: entries.to_vec(),
        }
    }

    fn names(kept: &Kept) -> Vec<&str> {
        kept.entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }

    fn saved(path: &Path, kept: &Kept) {
        write(path, &kept.encode()).unwrap();
    }

    fn two_lists() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("sessions");
        let (own, above) = (folder.join("own.tabs"), folder.join("above.tabs"));
        (place, own, above)
    }

    #[test]
    fn a_tab_of_the_other_list_takes_the_next_free_number_when_its_name_is_held() {
        let own = kept_of(&[
            entry("drv_a_bash_1", ELSEWHERE, None, None),
            entry("drv_a_bash_3", ELSEWHERE, None, None),
        ]);
        let mut above = kept_of(&[
            entry("drv_a_bash_1", FOLDER, None, None),
            entry("drv_a_bash_2", FOLDER, None, None),
            entry("drv_b_claude_1", ELSEWHERE, Some(Word::Claude), Some(ID)),
        ]);
        above.starts = 2;
        let all = merged(own.clone(), &above);
        let expected = [
            "drv_a_bash_1",
            "drv_a_bash_3",
            "drv_a_bash_4",
            "drv_a_bash_2",
            "drv_b_claude_1",
        ];
        assert_eq!(names(&all), expected);
        assert_eq!(all.entries[..2], own.entries);
        assert_eq!(all.entries[2].directory, FOLDER);
        assert_eq!(all.starts, 2);
    }

    #[test]
    fn two_alike_tabs_of_the_other_list_both_come() {
        let above = kept_of(&[
            entry("drv_a_bash_1", ELSEWHERE, None, None),
            entry("drv_a_bash_2", ELSEWHERE, None, None),
        ]);
        assert_eq!(merged(Kept::default(), &above), above);
    }

    #[test]
    fn the_other_list_is_taken_in_and_removed() {
        let (_place, own, above) = two_lists();
        let held = kept_of(&[entry("drv_a_bash_1", ELSEWHERE, None, None)]);
        let left = kept_of(&[
            entry("drv_a_bash_1", FOLDER, None, None),
            entry("drv_b_bash_1", FOLDER, None, None),
        ]);
        saved(&above, &left);
        absorb(&own, &above).unwrap();
        assert_eq!(read(&own), Ok(Some(left.clone())));
        assert_eq!(read(&above), Ok(None));
        absorb(&own, &above).unwrap();
        assert_eq!(read(&own), Ok(Some(left.clone())));

        saved(&own, &held);
        saved(&above, &left);
        absorb(&own, &above).unwrap();
        let taken = read(&own).unwrap().unwrap();
        assert_eq!(
            names(&taken),
            ["drv_a_bash_1", "drv_a_bash_2", "drv_b_bash_1"]
        );
    }

    #[test]
    fn a_stop_between_writing_one_list_and_removing_the_other_brings_nothing_twice() {
        let (_place, own, above) = two_lists();
        let held = kept_of(&[entry("drv_a_bash_1", ELSEWHERE, None, None)]);
        let left = kept_of(&[
            entry("drv_a_bash_1", FOLDER, None, None),
            entry("drv_a_bash_2", FOLDER, None, None),
            entry("drv_b_bash_1", ELSEWHERE, None, None),
        ]);
        saved(&own, &held);
        saved(&above, &left);
        absorb(&own, &above).unwrap();
        let once = read(&own).unwrap().unwrap();
        saved(&above, &left);
        absorb(&own, &above).unwrap();
        assert_eq!(read(&own), Ok(Some(once.clone())));
        assert_eq!(once.entries.len(), 4);
        assert_eq!(read(&above), Ok(None));

        let mut turned = once.clone();
        turned.entries.reverse();
        saved(&own, &turned);
        saved(&above, &left);
        absorb(&own, &above).unwrap();
        assert_eq!(read(&own), Ok(Some(turned)));
    }

    #[test]
    fn a_damaged_or_overfull_list_is_left_as_it_is() {
        let (_place, own, above) = two_lists();
        let held = kept_of(&[entry("drv_a_bash_1", ELSEWHERE, None, None)]);
        saved(&own, &held);
        fs::write(&above, "something else\n").unwrap();
        assert_eq!(absorb(&own, &above), Err(Failure::UnsafeRuntime));
        assert_eq!(read(&own), Ok(Some(held.clone())));
        assert!(above.exists());

        saved(&above, &held);
        fs::write(&own, "something else\n").unwrap();
        assert_eq!(absorb(&own, &above), Err(Failure::UnsafeRuntime));
        assert_eq!(fs::read_to_string(&own).unwrap(), "something else\n");
        assert_eq!(read(&above), Ok(Some(held)));

        let many: Vec<Entry> = (1..=NAMES_MAX)
            .map(|number| entry(&format!("drv_a_bash_{number}"), ELSEWHERE, None, None))
            .collect();
        saved(&own, &kept_of(&many));
        saved(
            &above,
            &kept_of(&[entry("drv_b_bash_1", FOLDER, None, None)]),
        );
        assert_eq!(absorb(&own, &above), Err(Failure::TooManyTabs));
        assert_eq!(read(&own).unwrap().unwrap().entries.len(), NAMES_MAX);
        assert!(above.exists());
    }

    #[test]
    fn a_list_at_rest_answers_for_both_files() {
        let (_place, own, above) = two_lists();
        let mut held = kept_of(&[entry("drv_a_bash_1", ELSEWHERE, None, None)]);
        saved(&own, &held);
        let left = kept_of(&[entry("drv_a_bash_1", FOLDER, None, None)]);
        saved(&above, &left);
        assert_eq!(answer_at_rest(&own, Some(&above), &Request::List), None);
        held.starts = RESTORES_WITH_AGENTS;
        saved(&own, &held);
        let listed = answer_at_rest(&own, Some(&above), &Request::List)
            .unwrap()
            .unwrap();
        assert!(listed.contains("drv_a_bash_1") && listed.contains("drv_a_bash_2"));
        let has = Request::Has("drv_a_bash_2".to_string());
        assert_eq!(
            answer_at_rest(&own, Some(&above), &has),
            Some(Ok(String::new()))
        );
        assert_eq!(
            answer_at_rest(&own, None, &has),
            Some(Err(Failure::UnknownTab))
        );
        fs::remove_file(&own).unwrap();
        saved(&above, &held);
        assert!(answer_at_rest(&own, Some(&above), &Request::List).is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_file_is_reserved_to_its_account_and_a_stranger_is_left_alone() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("sessions").join("machine.tabs");
        let kept = Kept {
            starts: 0,
            entries: vec![entry("drv_a_bash_1", ELSEWHERE, None, None)],
        };
        assert_eq!(read(&path), Ok(None));
        assert_eq!(waiting(&path), None);
        write(&path, &kept.encode()).unwrap();
        assert_eq!(read(&path), Ok(Some(kept.clone())));
        assert_eq!(waiting(&path), Some(kept.clone()));
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);

        let elsewhere = place.path().join("elsewhere");
        fs::write(&elsewhere, kept.encode()).unwrap();
        fs::remove_file(&path).unwrap();
        symlink(&elsewhere, &path).unwrap();
        assert_eq!(read(&path), Err(Failure::UnsafeRuntime));
        delete(&path);
        assert!(fs::symlink_metadata(&path).is_ok());

        fs::remove_file(&path).unwrap();
        fs::write(&path, "x".repeat(SIZE_MAX as usize + 1)).unwrap();
        assert_eq!(read(&path), Err(Failure::UnsafeRuntime));
        fs::write(&path, "something else\n").unwrap();
        assert_eq!(read(&path), Err(Failure::UnsafeRuntime));
        fs::create_dir(place.path().join("folder.tabs")).unwrap();
        assert_eq!(
            read(&place.path().join("folder.tabs")),
            Err(Failure::UnsafeRuntime)
        );
    }
}
