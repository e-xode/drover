pub const RECORDS_MAX: usize = 64;
pub const QUERY_REPLY: &[u8] = b"\x1b]7501;?\x1b\\";
pub const STATE_MARKER: &str = "//state";
pub const HOOK_ID: &str = "drover.hook";
const NUMBER: &[u8] = b"7501";
const QUERY: &[u8] = b"?";
const SEQUENCE_MAX: usize = 4096;
const FRAME: usize = 3;
const KEY_MAX: usize = 16;
const ID_MAX: usize = 128;
const SEGMENT_MAX: usize = 32;
const DEPTH_MAX: usize = 8;
const MESSAGE_MAX: usize = 2732;
const TITLE_MAX: usize = 256;
const APP_MAX: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

impl Kind {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "permission" => Some(Kind::Permission),
            "question" => Some(Kind::Question),
            "auth" => Some(Kind::Auth),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Kind::Permission => "permission",
            Kind::Question => "question",
            Kind::Auth => "auth",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    Idle,
    Working,
    Blocked(Option<Kind>),
    Done,
    Error,
    Clear,
}

impl Reported {
    pub fn told(state: &str, kind: &str) -> Option<Self> {
        match (state, kind) {
            ("working", "") => Some(Reported::Working),
            ("waiting", "") => Some(Reported::Blocked(None)),
            ("waiting", kind) => Kind::parse(kind).map(|kind| Reported::Blocked(Some(kind))),
            ("done", "") => Some(Reported::Done),
            ("failed", "") => Some(Reported::Error),
            ("clear", "") => Some(Reported::Clear),
            _ => None,
        }
    }

    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Reported::Idle => ("idle", ""),
            Reported::Working => ("working", ""),
            Reported::Blocked(kind) => ("waiting", kind.map_or("", Kind::as_str)),
            Reported::Done => ("done", ""),
            Reported::Error => ("failed", ""),
            Reported::Clear => ("clear", ""),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub id: String,
    pub state: Reported,
}

impl Report {
    pub fn from_a_hook(state: Reported) -> Self {
        Self {
            id: HOOK_ID.to_string(),
            state,
        }
    }

    pub fn clear_everything() -> Self {
        Self {
            id: String::new(),
            state: Reported::Clear,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Sequence {
    Query,
    Report(Report),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    pub reports: Vec<Report>,
    pub asked: bool,
}

impl News {
    pub fn is_empty(&self) -> bool {
        self.reports.is_empty() && !self.asked
    }

    pub fn note(&mut self, sequence: Sequence) {
        match sequence {
            Sequence::Query => self.asked = true,
            Sequence::Report(report) => self.reports.push(report),
        }
    }
}

fn in_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-')
}

fn in_value(byte: u8) -> bool {
    in_name(byte) || matches!(byte, b',' | b'/' | b'=')
}

fn valid_id(id: &str) -> bool {
    let segment = |part: &str| (1..=SEGMENT_MAX).contains(&part.len()) && part.bytes().all(in_name);
    id.is_empty()
        || (id.len() <= ID_MAX && id.split('/').count() <= DEPTH_MAX && id.split('/').all(segment))
}

fn reported(state: &str, kind: Option<&str>) -> Option<Reported> {
    match state {
        "idle" => Some(Reported::Idle),
        "working" => Some(Reported::Working),
        "blocked" => Some(Reported::Blocked(kind.and_then(Kind::parse))),
        "done" => Some(Reported::Done),
        "error" => Some(Reported::Error),
        "clear" => Some(Reported::Clear),
        _ => None,
    }
}

fn within_its_limit(key: &str, value: &str) -> bool {
    let limit = match key {
        "msg" => MESSAGE_MAX,
        "title" => TITLE_MAX,
        "app" => APP_MAX,
        _ => SEQUENCE_MAX,
    };
    value.len() <= limit
}

fn read_report(body: &str) -> Option<Report> {
    let (mut state, mut id, mut kind) = (None, "", None);
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if key.len() > KEY_MAX || !within_its_limit(key, value) {
            return None;
        }
        let well_formed = !key.is_empty()
            && key.bytes().all(|byte| byte.is_ascii_lowercase())
            && value.bytes().all(in_value);
        match key {
            _ if !well_formed => {}
            "state" => state = Some(value),
            "id" => id = value,
            "kind" => kind = Some(value),
            _ => {}
        }
    }
    let state = reported(state?, kind)?;
    valid_id(id).then(|| Report {
        id: id.to_string(),
        state,
    })
}

pub fn read(params: &[&[u8]]) -> Option<Sequence> {
    let [number, body] = params else {
        return None;
    };
    if *number != NUMBER || number.len() + body.len() + FRAME + 1 > SEQUENCE_MAX {
        return None;
    }
    if *body == QUERY {
        return Some(Sequence::Query);
    }
    read_report(std::str::from_utf8(body).ok()?).map(Sequence::Report)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kept {
    Working,
    Waiting(Option<Kind>),
    Failed,
    Done { assumed: bool },
}

impl Kept {
    fn after(reported: Reported, earlier: Option<Kept>) -> Option<Self> {
        match reported {
            Reported::Working => Some(Kept::Working),
            Reported::Blocked(kind) => Some(Kept::Waiting(kind)),
            Reported::Error => Some(Kept::Failed),
            Reported::Done => Some(Kept::Done { assumed: false }),
            Reported::Idle => earlier
                .filter(|state| {
                    matches!(
                        state,
                        Kept::Working | Kept::Waiting(_) | Kept::Done { assumed: true }
                    )
                })
                .map(|_| Kept::Done { assumed: true }),
            Reported::Clear => None,
        }
    }

    fn ends_with_its_program(self) -> bool {
        matches!(self, Kept::Working | Kept::Waiting(_))
    }

    fn rank(self) -> u8 {
        match self {
            Kept::Waiting(_) => 4,
            Kept::Working => 3,
            Kept::Failed => 2,
            Kept::Done { .. } => 1,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kept::Waiting(_) => "waiting",
            Kept::Working => "working",
            Kept::Failed => "failed",
            Kept::Done { .. } => "done",
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Kept::Waiting(Some(kind)) => kind.as_str(),
            _ => "",
        }
    }
}

struct Record {
    id: String,
    state: Kept,
    since: u64,
    front: Option<i32>,
}

fn beneath(id: &str, root: &str) -> bool {
    root.is_empty()
        || id
            .strip_prefix(root)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[derive(Default)]
pub struct Records {
    kept: Vec<Record>,
    telling: Option<i32>,
}

impl Records {
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    fn hears_the_program_itself(&mut self, report: &Report, front: Option<i32>) -> bool {
        let from_a_hook = report.id == HOOK_ID;
        let a_reset = report.id.is_empty() && report.state == Reported::Clear;
        let from_the_program = !from_a_hook && !a_reset;
        if from_the_program {
            self.telling = front;
            self.kept.retain(|record| record.id != HOOK_ID);
        }
        from_a_hook && front.is_some() && self.telling == front
    }

    pub fn apply(&mut self, report: Report, front: Option<i32>, at: u64) {
        if self.hears_the_program_itself(&report, front) {
            return;
        }
        if report.state == Reported::Clear {
            return self.kept.retain(|record| !beneath(&record.id, &report.id));
        }
        let place = self.kept.iter().position(|record| record.id == report.id);
        let earlier = place.map(|place| self.kept.remove(place));
        let Some(state) = Kept::after(report.state, earlier.as_ref().map(|record| record.state))
        else {
            return;
        };
        let since = earlier
            .filter(|record| record.state == state)
            .map_or(at, |record| record.since);
        self.kept.push(Record {
            id: report.id,
            state,
            since,
            front,
        });
        if self.kept.len() > RECORDS_MAX {
            self.kept.remove(0);
        }
    }

    fn shown(&self, front: Option<i32>) -> Option<&Record> {
        self.kept
            .iter()
            .filter(|record| record.front == front || !record.state.ends_with_its_program())
            .max_by_key(|record| (record.state.rank(), record.since))
    }

    pub fn done_since(&self, front: Option<i32>) -> Option<u64> {
        self.shown(front)
            .filter(|record| matches!(record.state, Kept::Done { .. }))
            .map(|record| record.since)
    }

    pub fn line(&mut self, name: &str, front: Option<i32>) -> String {
        self.kept
            .retain(|record| record.front == front || !record.state.ends_with_its_program());
        self.shown(front).map_or_else(String::new, |record| {
            format!(
                "{STATE_MARKER}|{name}|{}|{}|{}\n",
                record.state.word(),
                record.state.kind(),
                record.since
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGENT: Option<i32> = Some(700);
    const SHELL: Option<i32> = Some(600);

    #[test]
    fn a_hook_tells_one_of_five_words_and_a_known_kind() {
        let told = [
            ("working", "", Reported::Working),
            ("waiting", "", Reported::Blocked(None)),
            (
                "waiting",
                "permission",
                Reported::Blocked(Some(Kind::Permission)),
            ),
            (
                "waiting",
                "question",
                Reported::Blocked(Some(Kind::Question)),
            ),
            ("done", "", Reported::Done),
            ("failed", "", Reported::Error),
            ("clear", "", Reported::Clear),
        ];
        for (state, kind, expected) in told {
            assert_eq!(Reported::told(state, kind), Some(expected));
            assert_eq!(expected.words(), (state, kind));
        }
        for (state, kind) in [
            ("idle", ""),
            ("blocked", ""),
            ("error", ""),
            ("working", "permission"),
            ("waiting", "later"),
            ("done", "x"),
            ("", ""),
            ("working; id", ""),
            ("Working", ""),
        ] {
            assert_eq!(Reported::told(state, kind), None, "{state:?} {kind:?}");
        }
    }

    #[test]
    fn a_program_that_reports_by_itself_is_believed_over_its_hook() {
        let mut records = Records::default();
        records.apply(Report::from_a_hook(Reported::Working), AGENT, 1);
        told(&mut records, "state=done", 2);
        assert_eq!(
            records.line("drv_a_bash_1", AGENT),
            "//state|drv_a_bash_1|done||2\n"
        );
        records.apply(Report::from_a_hook(Reported::Working), AGENT, 3);
        records.apply(Report::from_a_hook(Reported::Error), AGENT, 4);
        assert_eq!(
            records.line("drv_a_bash_1", AGENT),
            "//state|drv_a_bash_1|done||2\n"
        );
        assert_eq!(records.len(), 1);
        records.apply(Report::from_a_hook(Reported::Working), SHELL, 5);
        assert_eq!(
            records.line("drv_a_bash_1", SHELL),
            "//state|drv_a_bash_1|working||5\n"
        );
    }

    #[test]
    fn a_reset_of_the_terminal_is_not_the_program_reporting_by_itself() {
        let mut records = Records::default();
        records.apply(Report::clear_everything(), AGENT, 1);
        records.apply(Report::from_a_hook(Reported::Working), AGENT, 2);
        assert_eq!(
            records.line("drv_a_bash_1", AGENT),
            "//state|drv_a_bash_1|working||2\n"
        );
        records.apply(Report::clear_everything(), AGENT, 3);
        assert!(records.is_empty());
        records.apply(Report::from_a_hook(Reported::Working), AGENT, 4);
        assert_eq!(records.len(), 1);
    }

    #[test]
    fn what_a_hook_tells_is_kept_like_a_report_and_ends_with_the_program() {
        let mut records = Records::default();
        records.apply(Report::from_a_hook(Reported::Working), AGENT, 5);
        assert_eq!(
            records.line("drv_a_bash_1", AGENT),
            "//state|drv_a_bash_1|working||5\n"
        );
        records.apply(
            Report::from_a_hook(Reported::Blocked(Some(Kind::Permission))),
            AGENT,
            6,
        );
        assert_eq!(
            records.line("drv_a_bash_1", AGENT),
            "//state|drv_a_bash_1|waiting|permission|6\n"
        );
        assert_eq!(records.len(), 1);
        assert_eq!(records.line("drv_a_bash_1", SHELL), "");
        records.apply(Report::from_a_hook(Reported::Done), AGENT, 7);
        assert_eq!(
            records.line("drv_a_bash_1", SHELL),
            "//state|drv_a_bash_1|done||7\n"
        );
        records.apply(Report::from_a_hook(Reported::Clear), AGENT, 8);
        assert!(records.is_empty());
    }

    fn report(body: &str) -> Option<Report> {
        match read(&[b"7501", body.as_bytes()]) {
            Some(Sequence::Report(report)) => Some(report),
            _ => None,
        }
    }

    fn told(records: &mut Records, body: &str, at: u64) {
        records.apply(report(body).unwrap(), AGENT, at);
    }

    #[test]
    fn a_report_carries_a_state_an_identifier_and_a_kind_and_nothing_else() {
        let blocked =
            report("state=blocked:kind=permission:id=turn/tool.1:msg=c2VjcmV0:app=claude");
        assert_eq!(
            blocked,
            Some(Report {
                id: "turn/tool.1".into(),
                state: Reported::Blocked(Some(Kind::Permission)),
            })
        );
        assert_eq!(
            report("state=blocked:kind=later").unwrap().state,
            Reported::Blocked(None)
        );
        assert_eq!(
            report("kind=auth:state=working").unwrap().state,
            Reported::Working
        );
        assert_eq!(
            report("state=idle:state=done:progress=40:Odd=1:bare:x=a b").unwrap(),
            Report {
                id: String::new(),
                state: Reported::Done,
            }
        );
        assert_eq!(read(&[b"7501", b"?"]), Some(Sequence::Query));
    }

    #[test]
    fn a_report_that_breaks_a_rule_of_the_specification_is_ignored_whole() {
        let long_message = format!("state=working:msg={}", "A".repeat(MESSAGE_MAX + 1));
        let long_title = format!("state=working:title={}", "A".repeat(TITLE_MAX + 1));
        let long_app = format!("state=working:app={}", "a".repeat(APP_MAX + 1));
        let long_key = format!("state=working:{}=1", "k".repeat(KEY_MAX + 1));
        let long_segment = format!("state=working:id={}", "s".repeat(SEGMENT_MAX + 1));
        let deep = format!("state=working:id={}", ["a"; DEPTH_MAX + 1].join("/"));
        let long_id = format!("state=working:id={}", ["abcdefghijklmnopqrst"; 7].join("/"));
        let oversized = format!("state=working:x={}", "A".repeat(SEQUENCE_MAX));
        for refused in [
            "",
            "state=",
            "state=running",
            "state=working:state=later",
            "STATE=working",
            "id=a",
            "state=working:id=a//b",
            "state=working:id=/a",
            "state=working:id=a/",
            &long_message,
            &long_title,
            &long_app,
            &long_key,
            &long_segment,
            &deep,
            &long_id,
            &oversized,
        ] {
            assert_eq!(report(refused), None, "{:.60}", refused);
        }
        assert!(report(&format!("state=working:msg={}", "A".repeat(MESSAGE_MAX))).is_some());
        assert!(report(&format!("state=working:id={}", ["a"; DEPTH_MAX].join("/"))).is_some());
        assert_eq!(read(&[b"7502", b"state=working"]), None);
        assert_eq!(read(&[b"7501", b"state=working", b"id=a"]), None);
        assert_eq!(read(&[b"7501"]), None);
        assert_eq!(read(&[b"7501", b"state=work\xffing"]), None);
        assert_eq!(read(&[b"7501", b"??"]), None);
    }

    #[test]
    fn the_tab_shows_waiting_before_working_before_failed_before_done() {
        let mut records = Records::default();
        assert_eq!(records.line("drv_a_claude_1", AGENT), "");
        told(&mut records, "state=done:id=a", 10);
        assert_eq!(
            records.line("drv_a_claude_1", AGENT),
            "//state|drv_a_claude_1|done||10\n"
        );
        told(&mut records, "state=error:id=b", 20);
        assert_eq!(
            records.line("drv_a_claude_1", AGENT),
            "//state|drv_a_claude_1|failed||20\n"
        );
        told(&mut records, "state=working", 30);
        told(&mut records, "state=working:id=c", 31);
        assert_eq!(
            records.line("drv_a_claude_1", AGENT),
            "//state|drv_a_claude_1|working||31\n"
        );
        told(&mut records, "state=blocked:kind=question:id=d", 40);
        told(&mut records, "state=done:id=e", 50);
        assert_eq!(
            records.line("drv_a_claude_1", AGENT),
            "//state|drv_a_claude_1|waiting|question|40\n"
        );
        told(&mut records, "state=blocked:id=d", 60);
        assert_eq!(
            records.line("drv_a_claude_1", AGENT),
            "//state|drv_a_claude_1|waiting||60\n"
        );
    }

    #[test]
    fn rest_after_work_is_shown_as_done_and_rest_after_done_as_rest() {
        let mut records = Records::default();
        told(&mut records, "state=idle", 1);
        assert!(records.is_empty());
        told(&mut records, "state=working", 2);
        told(&mut records, "state=idle", 3);
        assert_eq!(records.line("t", AGENT), "//state|t|done||3\n");
        told(&mut records, "state=idle", 4);
        assert_eq!(records.line("t", AGENT), "//state|t|done||3\n");
        told(&mut records, "state=blocked:kind=auth", 5);
        told(&mut records, "state=idle", 6);
        assert_eq!(records.line("t", AGENT), "//state|t|done||6\n");
        told(&mut records, "state=done", 7);
        assert_eq!(records.line("t", AGENT), "//state|t|done||7\n");
        told(&mut records, "state=idle", 8);
        assert_eq!(records.line("t", AGENT), "");
        told(&mut records, "state=error", 9);
        told(&mut records, "state=idle", 10);
        assert_eq!(records.line("t", AGENT), "");
    }

    #[test]
    fn the_stamp_changes_only_when_the_state_does() {
        let mut records = Records::default();
        told(&mut records, "state=working", 1);
        told(&mut records, "state=working:progress=50", 2);
        assert_eq!(records.line("t", AGENT), "//state|t|working||1\n");
        told(&mut records, "state=done", 3);
        told(&mut records, "state=done", 4);
        assert_eq!(records.line("t", AGENT), "//state|t|done||3\n");
        told(&mut records, "state=working", 5);
        told(&mut records, "state=done", 6);
        assert_eq!(records.line("t", AGENT), "//state|t|done||6\n");
        told(&mut records, "state=blocked:kind=permission", 7);
        told(&mut records, "state=blocked:kind=question", 8);
        assert_eq!(records.line("t", AGENT), "//state|t|waiting|question|8\n");
    }

    #[test]
    fn work_and_waiting_end_with_the_program_that_reported_them() {
        let mut records = Records::default();
        told(&mut records, "state=working", 1);
        told(&mut records, "state=blocked:id=tool", 2);
        told(&mut records, "state=done:id=earlier", 3);
        told(&mut records, "state=error:id=other", 4);
        assert_eq!(records.line("t", AGENT), "//state|t|waiting||2\n");
        assert_eq!(records.line("t", SHELL), "//state|t|failed||4\n");
        assert_eq!(records.len(), 2);
        assert_eq!(records.line("t", AGENT), "//state|t|failed||4\n");
        assert_eq!(records.line("t", None), "//state|t|failed||4\n");
    }

    #[test]
    fn clearing_removes_a_record_and_those_beneath_it() {
        let mut records = Records::default();
        for id in ["a", "a/b", "a/b/c", "ab", "b"] {
            told(&mut records, &format!("state=working:id={id}"), 1);
        }
        told(&mut records, "state=working", 1);
        told(&mut records, "state=clear:id=a/b", 2);
        assert_eq!(records.len(), 4);
        told(&mut records, "state=clear:id=a", 3);
        assert_eq!(records.len(), 3);
        told(&mut records, "state=clear:id=unknown", 4);
        assert_eq!(records.len(), 3);
        records.apply(Report::clear_everything(), AGENT, 5);
        assert!(records.is_empty());
    }

    #[test]
    fn the_least_recently_updated_record_leaves_when_the_tab_holds_too_many() {
        let mut records = Records::default();
        for number in 0..RECORDS_MAX {
            told(&mut records, &format!("state=done:id=r{number}"), 1);
        }
        told(&mut records, "state=error:id=r0", 2);
        told(&mut records, "state=done:id=extra", 3);
        assert_eq!(records.len(), RECORDS_MAX);
        assert_eq!(records.line("t", AGENT), "//state|t|failed||2\n");
        told(&mut records, "state=clear:id=r1", 4);
        assert_eq!(records.len(), RECORDS_MAX);
        told(&mut records, "state=clear:id=r2", 4);
        assert_eq!(records.len(), RECORDS_MAX - 1);
    }
}
