use crate::engine_cli::{self, Version, HISTORY_MAX};
use crate::error::CoreError;
use crate::hooks::HookChange;
use crate::names::{valid_title, validate_tmux_name};
use crate::reply::ReplyAction;
use crate::shared::{shareable_name, Due, Write, RANK_MAX};
use crate::tmux::{self, Listing};

pub const WORD: &str = "ask";
pub const DIRECTORY_MISSING: &str = "no_directory";
pub const UNKNOWN_TAB: &str = "unknown_tab";
pub const NOT_LOWERED: &str = "not_lowered";
const END: &str = "//end";
const ACCEPTED: &str = "ok";
const REFUSED: &str = "no ";
const SEPARATOR: &str = "\t";
const INPUT_FRAME: u8 = 0;
const RESIZE_FRAME: u8 = 1;
const FRAME_MAX: usize = u16::MAX as usize;
const COLS: (u32, u32) = (20, 500);
const ROWS: (u32, u32) = (5, 300);

pub type Reply = Result<String, String>;

fn line(fields: &[&str]) -> String {
    format!("{}\n", fields.join(SEPARATOR))
}

fn directory(value: Option<&str>) -> Result<&str, CoreError> {
    let directory = value.map(str::trim).unwrap_or_default();
    if directory.chars().any(char::is_control) {
        return Err(CoreError::InvalidInput("directory".to_string()));
    }
    Ok(directory)
}

fn bounded(value: u32, (least, most): (u32, u32)) -> u32 {
    value.clamp(least, most)
}

pub fn version() -> String {
    line(&["version"])
}

pub fn list() -> String {
    line(&["list"])
}

pub fn new_tab(
    tab: &str,
    place: Option<&str>,
    order: Option<u32>,
    cols: u32,
    rows: u32,
) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    let order = order.map(|position| position.to_string());
    Ok(line(&[
        "new",
        tab,
        directory(place)?,
        order.as_deref().unwrap_or_default(),
        &bounded(cols, COLS).to_string(),
        &bounded(rows, ROWS).to_string(),
    ]))
}

pub fn kill(tab: &str) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    Ok(line(&["kill", tab]))
}

pub fn title(tab: &str, text: &str) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    Ok(line(&["title", tab, &valid_title(text)?]))
}

pub fn order(position: u32, tabs: &[&str]) -> Result<String, CoreError> {
    let mut fields = vec!["order".to_string(), position.max(1).to_string()];
    for tab in tabs {
        validate_tmux_name(tab)?;
        fields.push(tab.to_string());
    }
    Ok(format!("{}\n", fields.join(SEPARATOR)))
}

pub fn rename(pairs: &[(String, String)]) -> Result<String, CoreError> {
    let mut fields = vec!["rename"];
    for (current, renamed) in pairs {
        validate_tmux_name(current)?;
        validate_tmux_name(renamed)?;
        fields.extend([current.as_str(), renamed.as_str()]);
    }
    Ok(line(&fields))
}

pub fn reply(tab: &str, action: ReplyAction) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    Ok(line(&["reply", tab, action.as_str()]))
}

fn keep<T: ToString>(
    part: &str,
    write: &Write<T>,
    accepted: impl Fn(&str) -> bool,
) -> Result<String, CoreError> {
    let value = write.value.to_string();
    if !accepted(&value) {
        return Err(CoreError::InvalidInput(part.to_string()));
    }
    let replaceable = write.replaceable();
    let mut fields = vec!["machine", part, &value];
    fields.extend(
        replaceable
            .iter()
            .map(String::as_str)
            .filter(|old| accepted(old)),
    );
    Ok(line(&fields))
}

fn accepted_rank(value: &str) -> bool {
    value
        .parse()
        .is_ok_and(|rank: u64| (1..=RANK_MAX).contains(&rank))
}

pub fn names(due: &Due) -> Result<Vec<String>, CoreError> {
    let name = due
        .name
        .as_ref()
        .map(|write| keep("name", write, shareable_name));
    let rank = due
        .rank
        .as_ref()
        .map(|write| keep("rank", write, accepted_rank));
    name.into_iter().chain(rank).collect()
}

pub fn older_than(version: &Reply, floor: Version) -> bool {
    version
        .as_ref()
        .ok()
        .and_then(|line| engine_cli::read_version(line.trim()).ok())
        .is_some_and(|installed| installed < floor)
}

pub fn hooks(change: HookChange) -> Vec<String> {
    let changing = change.map(|(action, agent)| line(&["hooks", action.as_str(), agent.as_str()]));
    let listing = line(&["hooks", "status", ""]);
    changing.into_iter().chain([listing]).collect()
}

pub fn attach_words(
    tab: &str,
    cols: u32,
    rows: u32,
    history: u32,
) -> Result<Vec<String>, CoreError> {
    validate_tmux_name(tab)?;
    let words = [
        "attach".to_string(),
        tab.to_string(),
        "--frames".to_string(),
        "--cols".to_string(),
        bounded(cols, COLS).to_string(),
        "--rows".to_string(),
        bounded(rows, ROWS).to_string(),
        "--history".to_string(),
        history.min(HISTORY_MAX).to_string(),
    ];
    Ok(words.to_vec())
}

fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    let length = payload.len().min(FRAME_MAX) as u16;
    let mut frame = Vec::with_capacity(payload.len() + 3);
    frame.push(kind);
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&payload[..usize::from(length)]);
    frame
}

pub fn input_frames(data: &[u8]) -> Vec<u8> {
    data.chunks(FRAME_MAX)
        .flat_map(|chunk| frame(INPUT_FRAME, chunk))
        .collect()
}

pub fn resize_frame(cols: u32, rows: u32) -> Vec<u8> {
    let cols = (bounded(cols, COLS) as u16).to_be_bytes();
    let rows = (bounded(rows, ROWS) as u16).to_be_bytes();
    frame(RESIZE_FRAME, &[cols[0], cols[1], rows[0], rows[1]])
}

pub fn is_end(line: &str) -> bool {
    line.trim_end_matches(['\r', '\n']) == END
}

fn opening(line: &str) -> Option<Reply> {
    if line == ACCEPTED {
        return Some(Ok(String::new()));
    }
    let code = line.strip_prefix(REFUSED)?;
    let plain = !code.is_empty() && code.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    plain.then(|| Err(code.to_string()))
}

pub fn replies(output: &str) -> Vec<Reply> {
    let mut read = Vec::new();
    let mut current: Option<Reply> = None;
    for line in output.lines().map(|line| line.trim_end_matches('\r')) {
        current = match current.take() {
            None => opening(line),
            Some(reply) if line == END => {
                read.push(reply);
                None
            }
            Some(Ok(mut body)) => {
                body.push_str(line);
                body.push('\n');
                Some(Ok(body))
            }
            refused => refused,
        };
    }
    read
}

pub fn not_lowered(reply: &Reply) -> bool {
    reply.as_ref().is_err_and(|code| code == NOT_LOWERED)
}

pub fn only_reads(requests: &[String]) -> bool {
    let reading: Vec<String> = [version(), list()].into_iter().chain(hooks(None)).collect();
    requests.iter().all(|request| reading.contains(request))
}

pub fn refusal(code: &str) -> CoreError {
    match code {
        NOT_LOWERED => CoreError::EngineNotLowered,
        "name_taken" => CoreError::SessionExists,
        "unsafe_runtime" => CoreError::EngineUnsafe,
        "unreachable" => CoreError::EngineUnreachable,
        "confined" => CoreError::EngineConfined,
        "list_not_saved" => CoreError::EngineListUnsaved,
        "invalid_name" => CoreError::InvalidName(String::new()),
        "invalid_input" => CoreError::InvalidInput("request".to_string()),
        other => CoreError::RemoteCommand(format!("the session engine answered {other}")),
    }
}

pub fn accepted(reply: Reply) -> Result<String, CoreError> {
    reply.map_err(|code| refusal(&code))
}

pub fn listing(version: Reply, rows: Reply, needed: Version) -> Result<Listing, CoreError> {
    let version = accepted(version)?;
    let installed = match engine_cli::read_version(version.trim()) {
        Ok(installed) => installed,
        Err(other) => return Ok(Listing::needing(other)),
    };
    let mut listing = tmux::parse_list(&accepted(rows)?)?;
    listing.outdated = installed < needed;
    listing.windows_build = engine_cli::read_build(version.trim());
    Ok(listing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{HookAction, HookAgent};

    #[test]
    fn a_hook_is_asked_for_by_two_words_of_closed_lists() {
        assert_eq!(hooks(None), ["hooks\tstatus\t\n"]);
        assert_eq!(
            hooks(Some((HookAction::Install, HookAgent::Copilot))),
            ["hooks\tinstall\tcopilot\n", "hooks\tstatus\t\n"]
        );
        assert_eq!(
            hooks(Some((HookAction::Remove, HookAgent::Grok)))[0],
            "hooks\tremove\tgrok\n"
        );
    }
    use crate::windows_cli;

    const SHELL_TEXT: [&str; 7] = [
        "main",
        "drv_a_bash_1;id",
        "drv_a_bash_1\tdrv_b_bash_1",
        "drv_$(id)_bash_1",
        "drv_a'b_bash_1",
        "drv_a_bash_1\nlist",
        "drv_a_bash_1\r",
    ];

    #[test]
    fn every_request_refuses_a_name_that_is_not_a_tab() {
        for name in SHELL_TEXT {
            assert!(new_tab(name, None, None, 80, 24).is_err(), "{name:?}");
            assert!(kill(name).is_err(), "{name:?}");
            assert!(reply(name, ReplyAction::Take).is_err(), "{name:?}");
            assert!(title(name, "a").is_err(), "{name:?}");
            assert!(order(1, &["drv_a_bash_1", name]).is_err(), "{name:?}");
            let pair = |current: &str, renamed: &str| vec![(current.into(), renamed.into())];
            assert!(rename(&pair(name, "drv_b_bash_1")).is_err(), "{name:?}");
            assert!(rename(&pair("drv_a_bash_1", name)).is_err(), "{name:?}");
            assert!(attach_words(name, 80, 24, 100).is_err(), "{name:?}");
        }
    }

    #[test]
    fn a_request_is_one_line_whatever_the_text_it_carries() {
        assert_eq!(
            new_tab(
                "drv_api_claude_2",
                Some(" /srv/it's; $(id) & `x` "),
                Some(3),
                9999,
                1
            )
            .unwrap(),
            "new\tdrv_api_claude_2\t/srv/it's; $(id) & `x`\t3\t500\t5\n"
        );
        assert_eq!(
            new_tab("drv_api_bash_1", None, None, 80, 24).unwrap(),
            "new\tdrv_api_bash_1\t\t\t80\t24\n"
        );
        assert_eq!(
            title("drv_api_bash_1", "  l'été; $(id) `x`  ").unwrap(),
            "title\tdrv_api_bash_1\tl'été; $(id) `x`\n"
        );
        assert_eq!(
            title("drv_api_bash_1", " ").unwrap(),
            "title\tdrv_api_bash_1\t\n"
        );
        assert_eq!(
            order(2, &["drv_api_bash_1", "drv_api_claude_2"]).unwrap(),
            "order\t2\tdrv_api_bash_1\tdrv_api_claude_2\n"
        );
        assert_eq!(
            rename(&[("drv_api_bash_1".into(), "drv_web_bash_1".into())]).unwrap(),
            "rename\tdrv_api_bash_1\tdrv_web_bash_1\n"
        );
        assert_eq!(kill("drv_api_bash_1").unwrap(), "kill\tdrv_api_bash_1\n");
        assert_eq!(
            reply("drv_api_claude_1", ReplyAction::Arm).unwrap(),
            "reply\tdrv_api_claude_1\tarm\n"
        );
        for text in ["a\tb", "a\nlist", "a\rb", "a|b", "a\u{1b}[31m"] {
            assert!(title("drv_api_bash_1", text).is_err(), "{text:?}");
        }
        for place in ["/srv/a\tb", "/srv/a\nstop", "/srv/a\rb", "C:\\a\u{0}b"] {
            let refused = new_tab("drv_api_bash_1", Some(place), None, 80, 24);
            assert!(refused.is_err(), "{place:?}");
        }
    }

    #[test]
    fn an_attachment_is_made_of_plain_words() {
        assert_eq!(
            attach_words("drv_api_bash_1", 1, 9999, 4_000_000_000).unwrap(),
            [
                "attach",
                "drv_api_bash_1",
                "--frames",
                "--cols",
                "20",
                "--rows",
                "300",
                "--history",
                "100000"
            ]
        );
    }

    #[test]
    fn typed_bytes_and_sizes_travel_in_frames() {
        assert_eq!(input_frames(b"ls\r"), [0, 0, 3, b'l', b's', b'\r']);
        assert!(input_frames(b"").is_empty());
        let long = vec![b'a'; FRAME_MAX + 2];
        let framed = input_frames(&long);
        assert_eq!(framed.len(), long.len() + 6);
        assert_eq!(framed[..3], [0, 0xff, 0xff]);
        assert_eq!(framed[FRAME_MAX + 3..FRAME_MAX + 6], [0, 0, 2]);
        assert_eq!(resize_frame(120, 40), [1, 0, 4, 0, 120, 0, 40]);
        assert_eq!(resize_frame(1, 9999), [1, 0, 4, 0, 20, 1, 44]);
    }

    #[test]
    fn replies_are_read_one_by_one_after_what_a_shell_prints_first() {
        let output = "Welcome\r\nok\r\ndrover-engine 0.9.0 contract 1 build 26100\r\n//end\r\nok\n//|drv_a_bash_1|0|5|1|||||C:\\work\n__drover_now|9\n//end\nno name_taken\n//end\nok\n//end\n";
        assert_eq!(
            replies(output),
            [
                Ok("drover-engine 0.9.0 contract 1 build 26100\n".to_string()),
                Ok("//|drv_a_bash_1|0|5|1|||||C:\\work\n__drover_now|9\n".to_string()),
                Err("name_taken".to_string()),
                Ok(String::new()),
            ]
        );
        assert!(replies("").is_empty());
        assert!(replies("'AppData' is not recognized\n").is_empty());
        assert!(replies("ok\nhalf a reply\n").is_empty());
        assert!(replies("no $(id)\n//end\n").is_empty());
        assert!(is_end("//end\r\n") && is_end("//end") && !is_end("//end|\n"));
    }

    #[test]
    fn an_engine_left_elevated_is_asked_again_for_what_only_reads() {
        assert_eq!(refusal("not_lowered").code(), "engine_not_lowered");
        assert!(only_reads(&[version(), list()]));
        assert!(only_reads(&hooks(None)));
        let pair = ("drv_a_bash_1".to_string(), "drv_b_bash_1".to_string());
        let changes = [
            kill("drv_a_bash_1").unwrap(),
            title("drv_a_bash_1", "Deploy").unwrap(),
            rename(&[pair]).unwrap(),
            order(1, &["drv_a_bash_1"]).unwrap(),
            new_tab("drv_a_bash_1", None, None, 80, 24).unwrap(),
            hooks(Some((HookAction::Install, HookAgent::Grok))).remove(0),
            reply("drv_a_claude_1", ReplyAction::Take).unwrap(),
        ];
        for change in changes {
            assert!(!only_reads(std::slice::from_ref(&change)), "{change:?}");
            assert!(!only_reads(&[version(), change, list()]));
        }
    }

    #[test]
    fn the_name_and_rank_are_asked_one_line_each_with_what_they_may_replace() {
        let due = Due {
            name: Some(Write {
                value: "It's $(id) & %PATH%".to_string(),
                over: Some("Old".to_string()),
                unanswered: vec!["a\tb".to_string(), "Sent".to_string()],
            }),
            rank: Some(Write {
                value: 9,
                over: Some(0),
                unanswered: vec![3],
            }),
        };
        assert_eq!(
            names(&due).unwrap(),
            [
                "machine\tname\tIt's $(id) & %PATH%\tOld\tSent\n",
                "machine\trank\t9\t3\n"
            ]
        );
        for value in ["", "a\nb", "a\tb", " a", "a\u{202e}b"] {
            let due = Due {
                name: Some(Write {
                    value: value.to_string(),
                    over: None,
                    unanswered: Vec::new(),
                }),
                rank: None,
            };
            assert!(names(&due).is_err(), "{value:?}");
        }
        for value in [0, u64::MAX] {
            let due = Due {
                name: None,
                rank: Some(Write {
                    value,
                    over: None,
                    unanswered: Vec::new(),
                }),
            };
            assert!(names(&due).is_err());
        }
        assert!(!only_reads(&names(&due).unwrap()));
    }

    #[test]
    fn a_listing_carries_the_name_and_rank_an_engine_says_before_its_tabs() {
        let held = "__drover_machine_account|DESK|C:\\x\n__drover_machine_name|Tower\n__drover_machine_rank|\n";
        let rows = format!("{held}//|drv_a_bash_1|0|5|1|||||C:\\work\n__drover_now|9\n");
        let listed = listing(
            Ok("drover-engine 0.34.0 contract 1 build 26100\n".to_string()),
            Ok(rows),
            windows_cli::NEEDED,
        )
        .unwrap();
        assert_eq!(listed.sessions.len(), 1);
        let heard = listed.held.unwrap();
        assert_eq!(
            (
                heard.account.as_str(),
                heard.name.as_str(),
                heard.rank.as_str()
            ),
            ("DESK|C:\\x", "Tower", "")
        );
        let version = |text: &str| Ok(format!("drover-engine {text} contract 1 build 26100\n"));
        assert!(older_than(&version("0.33.0"), windows_cli::SHARING));
        assert!(!older_than(&version("0.34.0"), windows_cli::SHARING));
        assert!(!older_than(&Err("io".to_string()), windows_cli::SHARING));
    }

    #[test]
    fn a_listing_carries_the_tabs_the_age_of_the_engine_and_the_system_build() {
        let rows =
            "//|drv_api_claude_1|1|95|10|||2|Deploy|/srv/api\n//state|drv_api_claude_1|waiting|permission|77\n__drover_now|100\n";
        let version = |text: &str| Ok(format!("{text}\n"));
        let listed = listing(
            version("drover-engine 0.29.0 contract 1"),
            Ok(rows.to_string()),
            engine_cli::NEEDED,
        )
        .unwrap();
        assert_eq!(listed.sessions[0].name, "api");
        assert!(listed.sessions[0].tabs[0].engine);
        assert!(listed.sessions[0].tabs[0].state.is_some());
        assert!(listed.engine.is_none() && !listed.outdated);
        assert_eq!(listed.windows_build, None);
        let windows = listing(
            version("drover-engine 0.29.0 contract 1 build 26100"),
            Ok(rows.to_string()),
            engine_cli::NEEDED,
        );
        assert_eq!(windows.unwrap().windows_build, Some(26100));
        let older = listing(
            version("drover-engine 0.8.0 contract 1"),
            Ok(rows.to_string()),
            engine_cli::NEEDED,
        );
        assert!(older.unwrap().outdated);
        let on_windows = |installed: &str| {
            listing(
                version(&format!("drover-engine {installed} contract 1 build 26100")),
                Ok(rows.to_string()),
                windows_cli::NEEDED,
            )
            .unwrap()
            .outdated
        };
        assert!(on_windows("0.10.4") && on_windows("0.26.0") && on_windows("0.28.9"));
        assert!(!on_windows("0.29.0") && !on_windows("0.30.0"));
        let over_ssh = listing(
            version("drover-engine 0.29.0 contract 1"),
            Ok(rows.to_string()),
            engine_cli::NEEDED,
        );
        assert!(!over_ssh.unwrap().outdated);
        let other = listing(
            version("drover-engine 0.9.0 contract 2"),
            Ok(rows.to_string()),
            engine_cli::NEEDED,
        )
        .unwrap();
        assert_eq!(other.engine.unwrap().code(), "engine_version");
        assert!(other.sessions.is_empty());
        let unsafe_folder = listing(
            version("drover-engine 0.9.0 contract 1"),
            Err("unsafe_runtime".to_string()),
            engine_cli::NEEDED,
        );
        assert_eq!(unsafe_folder.unwrap_err().code(), "engine_unsafe");
        assert_eq!(refusal("confined").code(), "engine_confined");
        assert_eq!(refusal("list_not_saved").code(), "engine_list_unsaved");
        assert_eq!(refusal("name_taken").code(), "session_exists");
        assert_eq!(refusal("anything").code(), "remote_command");
    }
}
