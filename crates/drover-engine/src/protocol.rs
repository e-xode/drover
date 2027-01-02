use crate::failure::Failure;
use crate::hooks::{Action, Agent};
use crate::machine::Keep;
use crate::names::{tab_kind, valid_title, valid_token};
use crate::reply::{self, Text};
use crate::status::Reported;
use std::io::{self, BufRead, Read, Write};

pub const REQUEST_MAX: u64 = 64 * 1024;
pub const NAMES_MAX: usize = 200;
pub const HISTORY_MAX: u32 = 100_000;
pub const INPUT_FRAME: u8 = 0;
pub const RESIZE_FRAME: u8 = 1;
#[cfg(not(windows))]
const DIRECTORY_MAX: usize = 4096;
const SEPARATOR: char = '\t';
const ACCEPTED: &str = "ok";
const REFUSED: &str = "no";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Size {
    pub fn bounded(cols: u32, rows: u32) -> Self {
        Self {
            cols: cols.clamp(20, 500) as u16,
            rows: rows.clamp(5, 300) as u16,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List,
    Has(String),
    New {
        name: String,
        directory: Option<String>,
        order: Option<u32>,
        size: Size,
    },
    Kill(String),
    Title {
        name: String,
        title: String,
    },
    Order {
        position: u32,
        names: Vec<String>,
    },
    Rename(Vec<(String, String)>),
    Attach {
        name: String,
        size: Size,
        history: u32,
    },
    Stop,
    Report {
        tab: String,
        state: Reported,
    },
    Hooks {
        action: Action,
        agent: Option<Agent>,
    },
    Said {
        tab: String,
        text: Text,
    },
    Reply {
        name: String,
        action: reply::Action,
    },
    Machine(Keep),
}

pub fn token(value: &str) -> Result<String, Failure> {
    valid_token(value)
        .then(|| value.to_string())
        .ok_or(Failure::InvalidInput)
}

pub fn told(state: &str, kind: &str) -> Result<Reported, Failure> {
    Reported::told(state, kind).ok_or(Failure::InvalidInput)
}

pub fn hooks(action: &str, agent: &str) -> Result<Request, Failure> {
    let action = Action::parse(action).ok_or(Failure::InvalidInput)?;
    let agent = optional(agent, |word| {
        Agent::parse(word).ok_or(Failure::InvalidInput)
    })?;
    if agent.is_none() && action != Action::Status {
        return Err(Failure::InvalidInput);
    }
    Ok(Request::Hooks { action, agent })
}

pub fn reply(name: &str, action: &str) -> Result<Request, Failure> {
    Ok(Request::Reply {
        name: tab_name(name)?,
        action: reply::Action::parse(action).ok_or(Failure::InvalidInput)?,
    })
}

pub fn tab_name(value: &str) -> Result<String, Failure> {
    tab_kind(value)
        .map(|_| value.to_string())
        .ok_or(Failure::InvalidName)
}

fn tab_names(values: &[&str]) -> Result<Vec<String>, Failure> {
    if values.is_empty() || values.len() > NAMES_MAX {
        return Err(Failure::InvalidInput);
    }
    values.iter().map(|value| tab_name(value)).collect()
}

pub fn number(value: &str) -> Result<u32, Failure> {
    let digits = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
    digits
        .then(|| value.parse().ok())
        .flatten()
        .ok_or(Failure::InvalidInput)
}

pub fn position(value: &str) -> Result<u32, Failure> {
    number(value).and_then(|position| {
        if position > 0 {
            Ok(position)
        } else {
            Err(Failure::InvalidInput)
        }
    })
}

pub fn history(value: &str) -> Result<u32, Failure> {
    number(value).map(|lines| lines.min(HISTORY_MAX))
}

#[cfg(not(windows))]
fn absolute(value: &str) -> bool {
    value.starts_with('/') && value.len() <= DIRECTORY_MAX && !value.chars().any(char::is_control)
}

#[cfg(windows)]
fn absolute(value: &str) -> bool {
    crate::windows_text::absolute_directory(value)
}

pub fn directory(value: &str) -> Result<String, Failure> {
    absolute(value)
        .then(|| value.to_string())
        .ok_or(Failure::InvalidInput)
}

pub fn title(value: &str) -> Result<String, Failure> {
    valid_title(value).ok_or(Failure::InvalidInput)
}

fn optional<T>(value: &str, parse: fn(&str) -> Result<T, Failure>) -> Result<Option<T>, Failure> {
    if value.is_empty() {
        Ok(None)
    } else {
        parse(value).map(Some)
    }
}

fn size(cols: &str, rows: &str) -> Result<Size, Failure> {
    Ok(Size::bounded(number(cols)?, number(rows)?))
}

fn pairs(values: &[&str]) -> Result<Vec<(String, String)>, Failure> {
    if values.is_empty() || !values.len().is_multiple_of(2) || values.len() > 2 * NAMES_MAX {
        return Err(Failure::InvalidInput);
    }
    values
        .chunks(2)
        .map(|pair| Ok((tab_name(pair[0])?, tab_name(pair[1])?)))
        .collect()
}

impl Request {
    pub fn encode(&self) -> String {
        let fields: Vec<String> = match self {
            Request::List => vec!["list".into()],
            Request::Has(name) => vec!["has".into(), name.clone()],
            Request::New {
                name,
                directory,
                order,
                size,
            } => vec![
                "new".into(),
                name.clone(),
                directory.clone().unwrap_or_default(),
                order
                    .map(|position| position.to_string())
                    .unwrap_or_default(),
                size.cols.to_string(),
                size.rows.to_string(),
            ],
            Request::Kill(name) => vec!["kill".into(), name.clone()],
            Request::Title { name, title } => vec!["title".into(), name.clone(), title.clone()],
            Request::Order { position, names } => {
                let mut fields = vec!["order".to_string(), position.to_string()];
                fields.extend(names.iter().cloned());
                fields
            }
            Request::Rename(pairs) => {
                let mut fields = vec!["rename".to_string()];
                fields.extend(
                    pairs
                        .iter()
                        .flat_map(|(old, new)| [old.clone(), new.clone()]),
                );
                fields
            }
            Request::Attach {
                name,
                size,
                history,
            } => vec![
                "attach".into(),
                name.clone(),
                size.cols.to_string(),
                size.rows.to_string(),
                history.to_string(),
            ],
            Request::Stop => vec!["stop".into()],
            Request::Report { tab, state } => {
                let (word, kind) = state.words();
                vec!["report".into(), tab.clone(), word.into(), kind.into()]
            }
            Request::Hooks { action, agent } => vec![
                "hooks".into(),
                action.as_str().into(),
                agent.map_or("", Agent::as_str).into(),
            ],
            Request::Said { tab, text } => vec!["said".into(), tab.clone(), text.escaped()],
            Request::Reply { name, action } => {
                vec!["reply".into(), name.clone(), action.as_str().into()]
            }
            Request::Machine(keep) => {
                let mut fields = vec!["machine".to_string()];
                fields.extend(keep.fields());
                fields
            }
        };
        format!("{}\n", fields.join(&SEPARATOR.to_string()))
    }

    pub fn parse(line: &str) -> Result<Self, Failure> {
        let line = line.strip_suffix('\n').ok_or(Failure::Protocol)?;
        let fields: Vec<&str> = line.split(SEPARATOR).collect();
        match fields[..] {
            ["list"] => Ok(Request::List),
            ["has", name] => Ok(Request::Has(tab_name(name)?)),
            ["new", name, place, order, cols, rows] => Ok(Request::New {
                name: tab_name(name)?,
                directory: optional(place, directory)?,
                order: optional(order, position)?,
                size: size(cols, rows)?,
            }),
            ["kill", name] => Ok(Request::Kill(tab_name(name)?)),
            ["title", name, text] => Ok(Request::Title {
                name: tab_name(name)?,
                title: title(text)?,
            }),
            ["order", place, ref names @ ..] => Ok(Request::Order {
                position: position(place)?,
                names: tab_names(names)?,
            }),
            ["rename", ref names @ ..] => Ok(Request::Rename(pairs(names)?)),
            ["attach", name, cols, rows, lines] => Ok(Request::Attach {
                name: tab_name(name)?,
                size: size(cols, rows)?,
                history: history(lines)?,
            }),
            ["stop"] => Ok(Request::Stop),
            ["report", tab, state, kind] => Ok(Request::Report {
                tab: token(tab)?,
                state: told(state, kind)?,
            }),
            ["hooks", action, agent] => hooks(action, agent),
            ["said", tab, text] => Ok(Request::Said {
                tab: token(tab)?,
                text: Text::read(text).ok_or(Failure::InvalidInput)?,
            }),
            ["reply", name, action] => reply(name, action),
            ["machine", part, ref values @ ..] => Keep::read(part, values)
                .map(Request::Machine)
                .ok_or(Failure::InvalidInput),
            _ => Err(Failure::Protocol),
        }
    }
}

fn received_line(reader: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    reader.take(REQUEST_MAX).read_line(&mut line)?;
    Ok(line)
}

pub fn read_line(reader: &mut impl BufRead) -> Result<String, Failure> {
    let line = received_line(reader)?;
    if line.ends_with('\n') {
        Ok(line)
    } else {
        Err(Failure::Protocol)
    }
}

pub fn write_reply(writer: &mut impl Write, reply: &Result<String, Failure>) -> io::Result<()> {
    match reply {
        Ok(body) => write!(writer, "{ACCEPTED}\n{body}"),
        Err(failure) => writeln!(writer, "{REFUSED}{SEPARATOR}{}", failure.code()),
    }
}

pub fn read_reply(reader: &mut impl BufRead) -> Result<(), Failure> {
    let line = received_line(reader)?;
    if line.is_empty() {
        return Err(Failure::Io(io::ErrorKind::UnexpectedEof));
    }
    match line.trim_end_matches('\n').split_once(SEPARATOR) {
        _ if !line.ends_with('\n') => Err(Failure::Protocol),
        None if line == format!("{ACCEPTED}\n") => Ok(()),
        Some((REFUSED, code)) => Err(Failure::from_code(code)),
        _ => Err(Failure::Protocol),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    Input(Vec<u8>),
    Resize(Size),
}

pub fn write_frame(writer: &mut impl Write, kind: u8, payload: &[u8]) -> io::Result<()> {
    let length = u16::try_from(payload.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut frame = Vec::with_capacity(payload.len() + 3);
    frame.push(kind);
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(payload);
    writer.write_all(&frame)
}

pub fn resize_payload(size: Size) -> [u8; 4] {
    let [c0, c1] = size.cols.to_be_bytes();
    let [r0, r1] = size.rows.to_be_bytes();
    [c0, c1, r0, r1]
}

pub fn read_frame(reader: &mut impl Read) -> Result<Option<Frame>, Failure> {
    let mut header = [0u8; 3];
    match reader.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let mut payload = vec![0u8; usize::from(u16::from_be_bytes([header[1], header[2]]))];
    reader.read_exact(&mut payload)?;
    match (header[0], &payload[..]) {
        (INPUT_FRAME, _) => Ok(Some(Frame::Input(payload))),
        (RESIZE_FRAME, &[c0, c1, r0, r1]) => Ok(Some(Frame::Resize(Size::bounded(
            u32::from(u16::from_be_bytes([c0, c1])),
            u32::from(u16::from_be_bytes([r0, r1])),
        )))),
        _ => Err(Failure::Protocol),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    fn sample() -> Vec<Request> {
        vec![
            Request::List,
            Request::Has("drv_api_bash_1".into()),
            Request::New {
                name: "drv_api_claude_2".into(),
                directory: Some("/srv/it's here; $(id)".into()),
                order: Some(3),
                size: Size {
                    cols: 120,
                    rows: 40,
                },
            },
            Request::New {
                name: "drv_api_bash_3".into(),
                directory: None,
                order: None,
                size: Size { cols: 80, rows: 24 },
            },
            Request::Kill("drv_api_bash_1".into()),
            Request::Title {
                name: "drv_api_bash_1".into(),
                title: "l'été #{x}; rm ~".into(),
            },
            Request::Title {
                name: "drv_api_bash_1".into(),
                title: String::new(),
            },
            Request::Order {
                position: 2,
                names: vec!["drv_api_bash_1".into(), "drv_api_claude_2".into()],
            },
            Request::Rename(vec![("drv_api_bash_1".into(), "drv_web_bash_1".into())]),
            Request::Attach {
                name: "drv_api_bash_1".into(),
                size: Size {
                    cols: 200,
                    rows: 50,
                },
                history: 5000,
            },
            Request::Stop,
            Request::Report {
                tab: "18a5-3f-0".into(),
                state: Reported::Blocked(Some(crate::status::Kind::Permission)),
            },
            Request::Report {
                tab: "18a5-3f-1".into(),
                state: Reported::Clear,
            },
            Request::Hooks {
                action: Action::Status,
                agent: None,
            },
            Request::Hooks {
                action: Action::Install,
                agent: Some(Agent::Copilot),
            },
            Request::Hooks {
                action: Action::Remove,
                agent: Some(Agent::Grok),
            },
            Request::Hooks {
                action: Action::Install,
                agent: Some(Agent::Claude),
            },
            Request::Said {
                tab: "18a5-3f-0".into(),
                text: Text::new("it's //end\n$(id)\t|\\").unwrap(),
            },
            Request::Reply {
                name: "drv_api_claude_2".into(),
                action: reply::Action::Take,
            },
        ]
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn every_request_survives_the_wire() {
        for request in sample() {
            assert_eq!(Request::parse(&request.encode()), Ok(request));
        }
    }

    #[test]
    fn requests_with_shell_text_or_unknown_words_are_refused() {
        let refused = [
            "run\tsh -c id\n",
            "new\tdrv_a_bash_1\t\t\t80\t24\t/bin/sh\n",
            "new\tmain; rm -rf ~\t\t\t80\t24\n",
            "new\tdrv_a_bash_1\trelative/dir\t\t80\t24\n",
            "new\tdrv_a_bash_1\t/srv/a\u{1b}[31m\t\t80\t24\n",
            "new\tdrv_a_bash_1\t\t0\t80\t24\n",
            "new\tdrv_a_bash_1\t\t\t80x\t24\n",
            "new\tdrv_a_bash_1\t\t\t+80\t24\n",
            "has\tdrv_a_bash_1;id\n",
            "kill\t$(id)\n",
            "title\tdrv_a_bash_1\ta|b\n",
            "title\tdrv_a_bash_1\ta\u{7}b\n",
            "order\t1\n",
            "order\t-1\tdrv_a_bash_1\n",
            "rename\tdrv_a_bash_1\n",
            "rename\tdrv_a_bash_1\tdrv_B_bash_1\n",
            "attach\tdrv_a_bash_1\t80\t24\tmany\n",
            "list\textra\n",
            "report\tdrv_a_bash_1\tworking\t\n",
            "report\t18a5-3f-0\tidle\t\n",
            "report\t18a5-3f-0\tworking\tpermission\n",
            "report\t18a5-3f-0\twaiting\t$(id)\n",
            "report\t18a5-3f-0\tworking\n",
            "report\t18a5;id\tworking\t\n",
            "hooks\tinstall\t\n",
            "hooks\tremove\t\n",
            "hooks\tinstall\tcodex\n",
            "said\t18a5;id\ttext\n",
            "said\t18a5-3f-0\t\n",
            "said\t18a5-3f-0\ta\tb\n",
            "said\t18a5-3f-0\ta\\x\n",
            "reply\tdrv_a_bash_1\tsay\n",
            "reply\tdrv_a_bash_1;id\ttake\n",
            "reply\tdrv_a_bash_1\n",
            "hooks\tinstall\t/etc/passwd\n",
            "hooks\trun\tcopilot\n",
            "hooks\tinstall\tcopilot\t/tmp/x\n",
            "machine\n",
            "machine\tname\n",
            "machine\tname\t\n",
            "machine\tfile\tDesk\n",
            "machine\trank\t$(id)\n",
            "machine\tname\tDesk\ta\u{1b}b\n",
            "list",
            "\n",
        ];
        for line in refused {
            assert!(Request::parse(line).is_err(), "{line:?}");
        }
    }

    #[test]
    fn sizes_and_history_are_bounded() {
        let request = Request::parse("attach\tdrv_a_bash_1\t9999\t1\t4000000000\n").unwrap();
        let expected = Request::Attach {
            name: "drv_a_bash_1".into(),
            size: Size { cols: 500, rows: 5 },
            history: HISTORY_MAX,
        };
        assert_eq!(request, expected);
    }

    #[test]
    fn a_request_longer_than_the_limit_is_refused() {
        let long = format!("has\t{}\n", "a".repeat(REQUEST_MAX as usize));
        assert_eq!(read_line(&mut long.as_bytes()), Err(Failure::Protocol));
        assert_eq!(read_line(&mut &b"list"[..]), Err(Failure::Protocol));
    }

    #[test]
    fn replies_carry_a_body_or_a_code() {
        let mut wire = Vec::new();
        write_reply(&mut wire, &Ok("body\n".into())).unwrap();
        let mut reader = &wire[..];
        assert_eq!(read_reply(&mut reader), Ok(()));
        assert_eq!(reader, b"body\n");
        let mut wire = Vec::new();
        write_reply(&mut wire, &Err(Failure::NameTaken)).unwrap();
        assert_eq!(read_reply(&mut &wire[..]), Err(Failure::NameTaken));
        assert_eq!(read_reply(&mut &b"maybe\n"[..]), Err(Failure::Protocol));
        assert_eq!(
            read_reply(&mut &b""[..]),
            Err(Failure::Io(io::ErrorKind::UnexpectedEof))
        );
    }

    #[test]
    fn frames_carry_input_and_bounded_sizes() {
        let mut wire = Vec::new();
        write_frame(&mut wire, INPUT_FRAME, b"ls\r").unwrap();
        write_frame(
            &mut wire,
            RESIZE_FRAME,
            &resize_payload(Size { cols: 1, rows: 900 }),
        )
        .unwrap();
        let mut reader = &wire[..];
        assert_eq!(
            read_frame(&mut reader),
            Ok(Some(Frame::Input(b"ls\r".to_vec())))
        );
        assert_eq!(
            read_frame(&mut reader),
            Ok(Some(Frame::Resize(Size {
                cols: 20,
                rows: 300
            })))
        );
        assert_eq!(read_frame(&mut reader), Ok(None));
        assert_eq!(
            read_frame(&mut &[RESIZE_FRAME, 0, 1, 7][..]),
            Err(Failure::Protocol)
        );
        assert_eq!(read_frame(&mut &[9, 0, 0][..]), Err(Failure::Protocol));
        assert!(write_frame(&mut Vec::new(), INPUT_FRAME, &vec![0; 70_000]).is_err());
    }
}
