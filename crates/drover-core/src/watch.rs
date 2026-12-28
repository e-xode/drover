use crate::names::TabKind;
use crate::tmux::{Glance, Listing, Seen, StateName, Tab, TabState};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_secs(15);
const INTERVAL_WITHOUT_ANSWERS: Duration = Duration::from_secs(600);
const MISSES_BEFORE_WAITING: u32 = 3;
const MILLISECONDS: u64 = 1000;

#[derive(Default)]
pub struct Watch {
    asked: Option<Instant>,
    watched: HashSet<u32>,
    misses: u32,
    kept: HashMap<u32, TabState>,
}

fn watched(tab: &Tab) -> Option<u32> {
    tab.pid
        .filter(|_| !tab.engine && tab.kind == TabKind::Claude)
}

fn after(seen: Option<Seen>, earlier: Option<TabState>, at: u64) -> Option<TabState> {
    let (name, kind) = match seen? {
        Seen::Busy => (StateName::Working, None),
        Seen::Waiting(kind) => (StateName::Waiting, kind),
        Seen::Idle => {
            earlier?;
            (StateName::Done, None)
        }
    };
    let since = earlier
        .filter(|state| state.name == name && state.kind == kind)
        .map_or(at, |state| state.since);
    Some(TabState { name, kind, since })
}

impl Watch {
    pub fn asks(&mut self, now: Instant) -> bool {
        let interval = if self.misses < MISSES_BEFORE_WAITING {
            INTERVAL
        } else {
            INTERVAL_WITHOUT_ANSWERS
        };
        let recently = self
            .asked
            .is_some_and(|at| now.saturating_duration_since(at) < interval);
        if self.watched.is_empty() || recently {
            return false;
        }
        self.asked = Some(now);
        true
    }

    pub fn follow(&mut self, listing: &mut Listing, asked: bool, glance: &Glance) {
        let answered = asked && glance.answered;
        let mut kept = HashMap::new();
        let mut known = false;
        for tab in listing.sessions.iter_mut().flat_map(|s| &mut s.tabs) {
            let Some(pid) = watched(tab) else {
                continue;
            };
            let earlier = self.kept.get(&pid).copied();
            let seen = glance.seen.get(&pid).copied().filter(|_| answered);
            known |= seen.is_some();
            let state = if answered {
                after(seen, earlier, glance.now.saturating_mul(MILLISECONDS))
            } else {
                earlier
            };
            kept.extend(state.map(|state| (pid, state)));
            tab.state = tab.state.or(state);
        }
        let tabs = listing.sessions.iter().flat_map(|session| &session.tabs);
        let now_watched: HashSet<u32> = tabs.filter_map(watched).collect();
        if known || !now_watched.is_subset(&self.watched) {
            self.misses = 0;
        }
        if asked && !known && !now_watched.is_empty() {
            self.misses = self.misses.saturating_add(1);
        }
        self.watched = now_watched;
        self.kept = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tmux::{read_list, StateKind};

    const CLAUDE: u32 = 4242;

    fn tmux_tab(name: &str, pid: u32) -> String {
        format!(
            "__drover_tmux\n//|{name}|0|1|1|/dev/pts/{pid}|claude|||/srv\n__drover_foreground|pts/{pid}|claude|{pid}\n"
        )
    }

    fn followed(watch: &mut Watch, output: &str, asked: bool) -> Option<TabState> {
        let (mut listing, glance) = read_list(output).unwrap();
        watch.follow(&mut listing, asked, &glance);
        let tab = listing.sessions.first()?.tabs.first()?;
        tab.state
    }

    fn shown(watch: &mut Watch, rows: &str, answer: Option<&str>, now: u64) -> Option<TabState> {
        let agents = answer.map_or_else(String::new, |lines| format!("{lines}__drover_agents\n"));
        let output = format!("{rows}{agents}__drover_now|{now}\n");
        followed(watch, &output, answer.is_some())
    }

    fn unanswered(watch: &mut Watch, rows: &str, now: u64) -> Option<TabState> {
        followed(watch, &format!("{rows}__drover_now|{now}\n"), true)
    }

    fn told(watch: &mut Watch, status: &str, now: u64) -> Option<(StateName, u64)> {
        let answer = format!("__drover_agent|{CLAUDE}|{status}\n");
        shown(
            watch,
            &tmux_tab("drv_api_claude_1", CLAUDE),
            Some(&answer),
            now,
        )
        .map(|state| (state.name, state.since))
    }

    #[test]
    fn rest_is_shown_as_done_only_after_work_or_a_wait_was_seen() {
        let mut watch = Watch::default();
        assert_eq!(told(&mut watch, "idle|", 1), None);
        assert_eq!(
            told(&mut watch, "busy|", 2),
            Some((StateName::Working, 2000))
        );
        assert_eq!(
            told(&mut watch, "busy|", 3),
            Some((StateName::Working, 2000))
        );
        assert_eq!(told(&mut watch, "idle|", 4), Some((StateName::Done, 4000)));
        assert_eq!(told(&mut watch, "idle|", 5), Some((StateName::Done, 4000)));
        assert_eq!(
            told(&mut watch, "waiting|question", 6),
            Some((StateName::Waiting, 6000))
        );
        assert_eq!(
            told(&mut watch, "waiting|permission", 7),
            Some((StateName::Waiting, 7000))
        );
        assert_eq!(told(&mut watch, "idle|", 8), Some((StateName::Done, 8000)));
    }

    #[test]
    fn a_wait_carries_its_kind_and_an_unknown_answer_shows_nothing() {
        let mut watch = Watch::default();
        let rows = tmux_tab("drv_api_claude_1", CLAUDE);
        let waiting = |kind| {
            Some(TabState {
                name: StateName::Waiting,
                kind,
                since: 9000,
            })
        };
        let cases = [
            ("waiting|permission", waiting(Some(StateKind::Permission))),
            ("waiting|question", waiting(Some(StateKind::Question))),
            ("waiting|", waiting(None)),
        ];
        for (status, expected) in cases {
            let answer = format!("__drover_agent|{CLAUDE}|{status}\n");
            let state = shown(&mut Watch::default(), &rows, Some(&answer), 9);
            assert_eq!(state, expected, "{status}");
        }
        assert!(told(&mut watch, "busy|", 1).is_some());
        for unknown in ["error|", "unknown|", "busy", "busy||more", "|"] {
            assert_eq!(told(&mut watch, unknown, 2), None, "{unknown}");
            assert_eq!(told(&mut watch, "idle|", 3), None, "{unknown}");
            assert!(told(&mut watch, "busy|", 4).is_some());
        }
        assert_eq!(shown(&mut watch, &rows, Some(""), 5), None);
        let other = "__drover_agent|7|busy|\n__drover_agent|x|busy|\n";
        assert_eq!(shown(&mut watch, &rows, Some(other), 6), None);
    }

    #[test]
    fn the_last_state_is_kept_between_two_questions() {
        let mut watch = Watch::default();
        let rows = tmux_tab("drv_api_claude_1", CLAUDE);
        assert!(told(&mut watch, "busy|", 1).is_some());
        for now in 2..5 {
            let state = shown(&mut watch, &rows, None, now).unwrap();
            assert_eq!((state.name, state.since), (StateName::Working, 1000));
        }
        assert_eq!(told(&mut watch, "idle|", 5), Some((StateName::Done, 5000)));
    }

    #[test]
    fn a_question_left_without_an_answer_forgets_nothing_and_an_answer_without_the_pid_does() {
        let mut watch = Watch::default();
        let rows = tmux_tab("drv_api_claude_1", CLAUDE);
        assert!(told(&mut watch, "busy|", 1).is_some());
        for now in 2..6 {
            let state = unanswered(&mut watch, &rows, now).unwrap();
            assert_eq!((state.name, state.since), (StateName::Working, 1000));
        }
        let cut = format!("{rows}__drover_agent|{CLAUDE}|idle|\n__drover_now|6\n");
        let state = followed(&mut watch, &cut, true).unwrap();
        assert_eq!(state.name, StateName::Working);
        let unasked =
            format!("{rows}__drover_agent|{CLAUDE}|idle|\n__drover_agents\n__drover_now|7\n");
        assert_eq!(followed(&mut watch, &unasked, false), Some(state));
        assert_eq!(told(&mut watch, "idle|", 8), Some((StateName::Done, 8000)));
        assert!(unanswered(&mut watch, &rows, 9).is_some());
        assert_eq!(shown(&mut watch, &rows, Some(""), 10), None);
    }

    #[test]
    fn after_three_questions_that_brought_nothing_claude_is_asked_much_later() {
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let rows = tmux_tab("drv_api_claude_1", CLAUDE);
        let other = "__drover_agent|7|busy|\n";
        let mut watch = Watch::default();
        shown(&mut watch, &rows, None, 1);
        assert!(watch.asks(later(0)));
        unanswered(&mut watch, &rows, 1);
        assert!(watch.asks(later(15)));
        shown(&mut watch, &rows, Some(other), 2);
        shown(&mut watch, &rows, None, 2);
        assert!(watch.asks(later(30)));
        shown(&mut watch, &rows, Some(""), 3);
        assert!(!watch.asks(later(45)));
        assert!(!watch.asks(later(629)));
        assert!(watch.asks(later(630)));
        unanswered(&mut watch, &rows, 4);
        assert!(!watch.asks(later(1229)));
        assert!(watch.asks(later(1230)));
        assert!(told(&mut watch, "idle|", 5).is_none());
        assert!(watch.asks(later(1245)));
        unanswered(&mut watch, &rows, 6);
        unanswered(&mut watch, &rows, 7);
        assert!(watch.asks(later(1260)));
        shown(&mut watch, "", Some(""), 8);
        shown(&mut watch, &rows, None, 9);
        assert!(watch.asks(later(1275)));
    }

    #[test]
    fn a_claude_that_just_appeared_is_asked_at_the_usual_pace_again() {
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let rows = tmux_tab("drv_api_claude_1", CLAUDE);
        let mut watch = Watch::default();
        shown(&mut watch, &rows, None, 1);
        for asked in 0..3 {
            assert!(watch.asks(later(asked * 15)));
            unanswered(&mut watch, &rows, 2);
        }
        assert!(!watch.asks(later(45)));
        shown(&mut watch, &tmux_tab("drv_web_claude_1", CLAUDE), None, 3);
        assert!(!watch.asks(later(45)));
        shown(
            &mut watch,
            &tmux_tab("drv_api_claude_1", CLAUDE + 1),
            None,
            4,
        );
        assert!(watch.asks(later(45)));
        unanswered(&mut watch, &tmux_tab("drv_api_claude_1", CLAUDE + 1), 5);
        assert!(watch.asks(later(60)));
    }

    #[test]
    fn a_state_follows_a_renamed_tab_and_ends_with_its_program() {
        let mut watch = Watch::default();
        assert!(told(&mut watch, "busy|", 1).is_some());
        let renamed = tmux_tab("drv_web_claude_1", CLAUDE);
        let state = shown(&mut watch, &renamed, None, 2).unwrap();
        assert_eq!((state.name, state.since), (StateName::Working, 1000));
        let restarted = tmux_tab("drv_web_claude_1", CLAUDE + 1);
        assert_eq!(shown(&mut watch, &restarted, None, 3), None);
        let idle = format!("__drover_agent|{}|idle|\n", CLAUDE + 1);
        assert_eq!(shown(&mut watch, &restarted, Some(&idle), 4), None);
        assert_eq!(shown(&mut watch, &renamed, None, 5), None);
        let shell = "__drover_tmux\n//|drv_web_claude_1|0|1|1|/dev/pts/1|bash|||/srv\n";
        assert!(told(&mut watch, "busy|", 6).is_some());
        assert_eq!(shown(&mut watch, shell, None, 7), None);
        assert_eq!(told(&mut watch, "idle|", 8), None);
    }

    #[test]
    fn a_record_of_the_engine_wins_and_a_tab_of_the_engine_is_never_watched() {
        let answer = format!("__drover_agent|{CLAUDE}|busy|\n");
        let engine_tab = format!(
            "//|drv_api_claude_1|0|1|1|/dev/pts/{CLAUDE}|claude|||/srv\n{}__drover_tmux\n__drover_foreground|pts/{CLAUDE}|claude|{CLAUDE}\n",
            "//state|drv_api_claude_1|waiting|auth|42\n"
        );
        let mut watch = Watch::default();
        let state = shown(&mut watch, &engine_tab, Some(&answer), 1).unwrap();
        assert_eq!(
            (state.name, state.kind, state.since),
            (StateName::Waiting, Some(StateKind::Auth), 42)
        );
        assert!(!watch.asks(Instant::now()));
        let silent = engine_tab.replace("//state|", "//ignored|");
        assert_eq!(shown(&mut watch, &silent, Some(&answer), 2), None);
        assert!(!watch.asks(Instant::now()));

        let output = format!(
            "{}{answer}__drover_now|3\n",
            tmux_tab("drv_api_claude_1", CLAUDE)
        );
        let output = output.replace("__drover_now", "__drover_agents\n__drover_now");
        let (mut listing, glance) = read_list(&output).unwrap();
        let reported = TabState {
            name: StateName::Failed,
            kind: None,
            since: 7,
        };
        listing.sessions[0].tabs[0].state = Some(reported);
        watch.follow(&mut listing, true, &glance);
        assert_eq!(listing.sessions[0].tabs[0].state, Some(reported));
    }

    #[test]
    fn claude_is_asked_only_for_a_tmux_tab_it_runs_in_and_every_fifteen_seconds_at_most() {
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let mut watch = Watch::default();
        assert!(!watch.asks(start));
        let others = [
            "__drover_tmux\n//|drv_api_bash_1|0|1|1|/dev/pts/1|bash|||/srv\n".to_string(),
            "__drover_tmux\n//|drv_api_opencode_1|0|1|1|/dev/pts/1|opencode|||/srv\n__drover_foreground|pts/1|opencode|9\n".to_string(),
            "__drover_tmux\n//|drv_api_claude_1|0|1|1|/dev/pts/1|claude|||/srv\n".to_string(),
            "__drover_tmux\n//|drv_api_claude_1|0|1|1|/dev/pts/1|claude|||/srv\n__drover_foreground|pts/1|claude|soon\n".to_string(),
            String::new(),
        ];
        for rows in others {
            assert_eq!(shown(&mut watch, &rows, None, 1), None);
            assert!(!watch.asks(later(100)), "{rows}");
        }
        let rows = tmux_tab("drv_api_claude_1", CLAUDE);
        shown(&mut watch, &rows, None, 1);
        assert!(watch.asks(later(100)));
        assert!(!watch.asks(later(100)));
        assert!(!watch.asks(later(114)));
        assert!(watch.asks(later(115)));
        assert!(!watch.asks(later(101)));
        shown(&mut watch, "", None, 2);
        assert!(!watch.asks(later(200)));
    }
}
