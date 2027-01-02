use crate::failure::Failure;
use crate::kept;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

pub const HELD_MAX: u64 = 512;
pub const REPLACEABLE_MAX: usize = 9;
const NAME_MAX: usize = 64;
const RANK_MAX: u64 = 1 << 50;
const FILE_STEM: &str = "machine";
const ACCOUNT_MARKER: &str = "__drover_machine_account";
const NAME_MARKER: &str = "__drover_machine_name";
const RANK_MARKER: &str = "__drover_machine_rank";

fn unseen_character(character: char) -> bool {
    character.is_control()
        || (character.is_whitespace() && character != ' ')
        || matches!(
            character,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{17b4}'
                | '\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0e}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffd}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Name,
    Rank,
}

impl Part {
    pub fn as_str(self) -> &'static str {
        match self {
            Part::Name => "name",
            Part::Rank => "rank",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        [Part::Name, Part::Rank]
            .into_iter()
            .find(|part| part.as_str() == word)
    }

    fn accepts(self, value: &str) -> bool {
        match self {
            Part::Name => {
                !value.is_empty()
                    && value.chars().count() <= NAME_MAX
                    && value.trim() == value
                    && !value.chars().any(unseen_character)
            }
            Part::Rank => {
                value.bytes().all(|byte| byte.is_ascii_digit())
                    && value
                        .parse()
                        .is_ok_and(|rank: u64| (1..=RANK_MAX).contains(&rank))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keep {
    part: Part,
    value: String,
    replaceable: Vec<String>,
}

impl Keep {
    pub fn read(part: &str, values: &[&str]) -> Option<Self> {
        let part = Part::parse(part)?;
        let (value, replaceable) = values.split_first()?;
        let accepted =
            replaceable.len() <= REPLACEABLE_MAX && values.iter().all(|value| part.accepts(value));
        accepted.then(|| Self {
            part,
            value: value.to_string(),
            replaceable: replaceable.iter().map(ToString::to_string).collect(),
        })
    }

    pub fn fields(&self) -> impl Iterator<Item = String> + '_ {
        [self.part.as_str().to_string(), self.value.clone()]
            .into_iter()
            .chain(self.replaceable.iter().cloned())
    }
}

fn first_line(path: &Path) -> Result<String, Failure> {
    match fs::metadata(path) {
        Ok(found) if found.is_file() => {}
        Ok(_) => return Ok(String::new()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(error.into()),
    }
    let mut content = Vec::new();
    File::open(path)?.take(HELD_MAX).read_to_end(&mut content)?;
    let text = String::from_utf8_lossy(&content);
    let line = text.split('\n').next().unwrap_or_default();
    Ok(line.strip_suffix('\r').unwrap_or(line).to_string())
}

pub struct Files {
    name: PathBuf,
    rank: PathBuf,
    account: String,
}

impl Files {
    pub fn in_folder(folder: &Path, namespace: Option<&str>, computer: Option<&str>) -> Self {
        let suffix = namespace.map_or_else(String::new, |namespace| format!("-{namespace}"));
        let file = |part: Part| folder.join(format!("{FILE_STEM}{suffix}.{}", part.as_str()));
        let computer =
            computer.filter(|name| !name.is_empty() && !name.chars().any(char::is_control));
        Self {
            name: file(Part::Name),
            rank: file(Part::Rank),
            account: computer.map_or_else(String::new, |computer| {
                format!("{computer}|{}", folder.display())
            }),
        }
    }

    fn of(&self, part: Part) -> &Path {
        match part {
            Part::Name => &self.name,
            Part::Rank => &self.rank,
        }
    }

    pub fn report(&self) -> Result<String, Failure> {
        let (name, rank) = (first_line(&self.name)?, first_line(&self.rank)?);
        Ok(format!(
            "{ACCOUNT_MARKER}|{}\n{NAME_MARKER}|{name}\n{RANK_MARKER}|{rank}\n",
            self.account
        ))
    }

    pub fn keep(&self, keep: &Keep) -> Result<String, Failure> {
        let path = self.of(keep.part);
        let current = first_line(path)?;
        if current.is_empty() || current == keep.value || keep.replaceable.contains(&current) {
            kept::write(path, &format!("{}\n", keep.value))?;
        }
        self.report()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Request;
    use drover_core::shared::{shareable_name, Due, Held, Write, RANK_MAX as CORE_RANK_MAX};

    fn keep(part: &str, values: &[&str]) -> Keep {
        Keep::read(part, values).unwrap()
    }

    fn held(said: &str) -> Held {
        drover_core::tmux::read_share(said).unwrap()
    }

    fn files(folder: &Path) -> Files {
        Files::in_folder(folder, None, Some("DESK"))
    }

    fn values(said: &str) -> (String, String) {
        let held = held(said);
        (held.name, held.rank)
    }

    fn pair(name: &str, rank: &str) -> (String, String) {
        (name.to_string(), rank.to_string())
    }

    #[test]
    fn a_name_is_accepted_exactly_when_the_core_would_share_it() {
        let characters = (0..=0x10_ffff).filter_map(char::from_u32);
        for character in characters {
            let name = format!("a{character}b");
            assert_eq!(Part::Name.accepts(&name), shareable_name(&name), "{name:?}");
            let alone = character.to_string();
            assert_eq!(
                Part::Name.accepts(&alone),
                shareable_name(&alone),
                "{alone:?}"
            );
        }
        for name in ["", " a", "a ", "a b", &"é".repeat(64), &"é".repeat(65)] {
            assert_eq!(Part::Name.accepts(name), shareable_name(name), "{name:?}");
        }
        assert_eq!(RANK_MAX, CORE_RANK_MAX);
        assert_eq!(HELD_MAX, drover_core::shared::HELD_MAX);
    }

    #[test]
    fn a_word_takes_a_part_of_the_list_and_bounded_values_of_its_kind() {
        let most = ["1"; REPLACEABLE_MAX + 1];
        assert!(Keep::read("rank", &most).is_some());
        assert!(Keep::read("rank", &["1"; REPLACEABLE_MAX + 2]).is_none());
        let refused: [(&str, &[&str]); 12] = [
            ("name", &[]),
            ("name", &[""]),
            ("name", &["a\nb"]),
            ("name", &["a\u{202e}b"]),
            ("name", &["Desk", "a\u{1b}"]),
            ("rank", &["0"]),
            ("rank", &["-1"]),
            ("rank", &["+1"]),
            ("rank", &["1125899906842625"]),
            ("rank", &["1", "x"]),
            ("place", &["1"]),
            ("../name", &["Desk"]),
        ];
        for (part, values) in refused {
            assert!(Keep::read(part, values).is_none(), "{part} {values:?}");
        }
    }

    #[test]
    fn what_the_core_asks_is_read_back_by_the_engine_and_answered_to_it() {
        let folder = tempfile::tempdir().unwrap();
        let files = files(folder.path());
        let due = Due {
            name: Some(Write {
                value: "Tour d'été; $(id) & %PATH%".to_string(),
                over: Some("Old".to_string()),
                unanswered: vec!["Second".to_string()],
            }),
            rank: Some(Write {
                value: CORE_RANK_MAX,
                over: None,
                unanswered: vec![3],
            }),
        };
        let mut said = String::new();
        for line in drover_core::ask::names(&due).unwrap() {
            let Ok(Request::Machine(asked)) = Request::parse(&line) else {
                panic!("not read: {line:?}");
            };
            assert_eq!(Request::Machine(asked.clone()).encode(), line);
            said = files.keep(&asked).unwrap();
        }
        let held = held(&said);
        assert_eq!(held.name, "Tour d'été; $(id) & %PATH%");
        assert_eq!(held.rank, CORE_RANK_MAX.to_string());
        assert_eq!(held.account, format!("DESK|{}", folder.path().display()));
    }

    #[test]
    fn the_two_files_are_the_only_ones_written() {
        let folder = tempfile::tempdir().unwrap();
        let files = files(&folder.path().join("drover-engine"));
        assert_eq!(values(&files.report().unwrap()), pair("", ""));
        assert!(!folder.path().join("drover-engine").exists());
        files.keep(&keep("name", &["Desk"])).unwrap();
        files.keep(&keep("rank", &["7"])).unwrap();
        files.keep(&keep("name", &["Tower", "Desk"])).unwrap();
        let mut written: Vec<String> = fs::read_dir(folder.path().join("drover-engine"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        written.sort();
        assert_eq!(written, ["machine.name", "machine.rank"]);
        let name = folder.path().join("drover-engine").join("machine.name");
        assert_eq!(fs::read_to_string(name).unwrap(), "Tower\n");
        let test = Files::in_folder(folder.path(), Some("t1"), None);
        test.keep(&keep("name", &["Test"])).unwrap();
        assert!(folder.path().join("machine-t1.name").exists());
        assert_eq!(held(&test.report().unwrap()).account, "");
    }

    #[test]
    fn a_write_replaces_only_a_value_the_device_has_seen_or_sent() {
        let folder = tempfile::tempdir().unwrap();
        let files = files(folder.path());
        files.keep(&keep("name", &["Theirs"])).unwrap();
        files.keep(&keep("rank", &["9"])).unwrap();
        for refused in [
            keep("name", &["Ours"]),
            keep("name", &["Ours", "Old", "Older"]),
        ] {
            assert_eq!(values(&files.keep(&refused).unwrap()), pair("Theirs", "9"));
        }
        assert_eq!(
            values(&files.keep(&keep("rank", &["3", "5"])).unwrap()),
            pair("Theirs", "9")
        );
        assert_eq!(
            values(&files.keep(&keep("rank", &["3", "5", "9"])).unwrap()),
            pair("Theirs", "3")
        );
        assert_eq!(
            values(&files.keep(&keep("name", &["Ours", "Theirs"])).unwrap()),
            pair("Ours", "3")
        );
        fs::remove_file(folder.path().join("machine.name")).unwrap();
        assert_eq!(
            values(&files.keep(&keep("name", &["Again", "Ours"])).unwrap()),
            pair("Again", "3")
        );
    }

    #[test]
    fn a_file_edited_by_hand_is_read_in_part_and_as_one_line() {
        let folder = tempfile::tempdir().unwrap();
        let files = files(folder.path());
        let name = folder.path().join("machine.name");
        fs::write(&name, "Mine\r\n__drover_machine_rank|999\n//end\n").unwrap();
        let said = files.report().unwrap();
        assert_eq!(values(&said), pair("Mine", ""));
        assert!(!said.lines().any(|line| line == "//end"));
        fs::write(&name, "x".repeat(8 << 20)).unwrap();
        let said = files.keep(&keep("name", &["Desk", "Mine"])).unwrap();
        assert_eq!(held(&said).name, "x".repeat(HELD_MAX as usize));
        assert_eq!(fs::metadata(&name).unwrap().len(), 8 << 20);
        fs::remove_file(&name).unwrap();
        fs::create_dir(&name).unwrap();
        assert_eq!(values(&files.report().unwrap()), pair("", ""));
        assert!(files.keep(&keep("name", &["Desk"])).is_err());
    }
}
