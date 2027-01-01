use crate::speech::Way;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Headset,
    Speakers,
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Output {
    pub kind: Kind,
    pub cancels: bool,
    pub name: String,
}

impl Output {
    pub fn unknown() -> Self {
        Self {
            kind: Kind::Unknown,
            cancels: false,
            name: String::new(),
        }
    }

    pub fn way(&self) -> Option<Way> {
        match self.kind {
            Kind::Headset => Some(Way::HEADSET),
            Kind::Speakers if self.cancels => Some(Way::SPEAKERS),
            _ => None,
        }
    }

    pub fn same_as(&self, other: &Self) -> bool {
        self.kind == other.kind && self.name == other.name
    }
}

#[cfg(target_os = "windows")]
pub fn system() -> Output {
    crate::windows::output()
}

#[cfg(not(target_os = "windows"))]
pub fn system() -> Output {
    Output::unknown()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(kind: Kind, cancels: bool, name: &str) -> Output {
        Output {
            kind,
            cancels,
            name: name.to_string(),
        }
    }

    #[test]
    fn a_headset_needs_no_cancellation_and_speakers_need_it() {
        assert_eq!(output(Kind::Headset, false, "a").way(), Some(Way::HEADSET));
        assert_eq!(output(Kind::Speakers, true, "a").way(), Some(Way::SPEAKERS));
        assert_eq!(output(Kind::Speakers, false, "a").way(), None);
        assert_eq!(output(Kind::Unknown, true, "a").way(), None);
        assert!(!Way::HEADSET.cancels_echo());
        assert!(Way::SPEAKERS.cancels_echo());
    }

    #[test]
    fn another_kind_or_name_is_another_output() {
        let first = output(Kind::Speakers, true, "a");
        assert!(first.same_as(&output(Kind::Speakers, false, "a")));
        assert!(!first.same_as(&output(Kind::Headset, true, "a")));
        assert!(!first.same_as(&output(Kind::Speakers, true, "b")));
    }

    #[test]
    fn the_interface_and_the_phone_read_the_same_words() {
        let told = r#"{"kind":"headset","cancels":true,"name":"a"}"#;
        let read: Output = serde_json::from_str(told).expect("an output");
        assert_eq!(read, output(Kind::Headset, true, "a"));
        assert_eq!(serde_json::to_string(&read).expect("its words"), told);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_does_not_know_its_output() {
        assert_eq!(system().way(), None);
    }
}
