use serde_json::Value;

struct Rules {
    keyword: &'static str,
    alike: &'static str,
    least_confidence: f64,
    steady_reads: u32,
}

const RULES: &[Rules] = &[
    Rules {
        keyword: "majordome",
        alike: "major majorité majeur maman maison dors adore d'abord jolie homme bonhomme",
        least_confidence: 0.8,
        steady_reads: 10,
    },
    Rules {
        keyword: "ok majordome",
        alike: "major majorité majeur maman maison dors adore d'abord jolie homme bonhomme",
        least_confidence: 0.5,
        steady_reads: 6,
    },
    Rules {
        keyword: "ok capitaine",
        alike: "capitale capital cap copine peine quinzaine habite occupe",
        least_confidence: 0.5,
        steady_reads: 6,
    },
];

const COMMON: &str = "le la les un une des de du je tu il elle on nous vous mais ma mon me et est à au en c'est ça qui que pas plus oui non merci bon alors donc très bien";

pub struct Judge {
    rules: &'static Rules,
    wanted: Vec<&'static str>,
    last: String,
    steady: u32,
}

impl Judge {
    pub fn new(keyword: &str) -> Option<Self> {
        let keyword = keyword.to_lowercase();
        let rules = RULES.iter().find(|rules| rules.keyword == keyword)?;
        Some(Self {
            rules,
            wanted: rules.keyword.split(' ').collect(),
            last: String::new(),
            steady: 0,
        })
    }

    pub fn grammar(&self) -> String {
        let decoys = COMMON.split(' ').chain(self.rules.alike.split(' '));
        let candidates = std::iter::once(self.rules.keyword)
            .chain(self.wanted.iter().copied())
            .chain(decoys)
            .chain(std::iter::once("[unk]"));
        let mut words: Vec<&str> = Vec::new();
        for word in candidates {
            if !words.contains(&word) {
                words.push(word);
            }
        }
        Value::from(words).to_string()
    }

    pub fn settled(&mut self, result: &str) -> bool {
        self.steady = 0;
        self.last.clear();
        let Ok(result) = serde_json::from_str::<Value>(result) else {
            return false;
        };
        let words: Vec<(&str, f64)> = result["result"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|word| {
                (
                    word["word"].as_str().unwrap_or_default(),
                    word["conf"].as_f64().unwrap_or(0.0),
                )
            })
            .collect();
        let Some(start) = self.start_of_keyword(words.len()) else {
            return false;
        };
        words[start..]
            .iter()
            .zip(&self.wanted)
            .all(|((word, confidence), wanted)| {
                word == wanted && *confidence >= self.rules.least_confidence
            })
    }

    pub fn so_far(&mut self, partial: &str) -> bool {
        let value = serde_json::from_str::<Value>(partial).unwrap_or_default();
        let text = value["partial"].as_str().unwrap_or_default();
        if text == self.last {
            self.steady = self.steady.saturating_add(1);
        } else {
            self.steady = 0;
            self.last = text.to_string();
        }
        if self.steady < self.rules.steady_reads {
            return false;
        }
        let words: Vec<&str> = text.split(' ').collect();
        self.start_of_keyword(words.len())
            .is_some_and(|start| words[start..] == self.wanted[..])
    }

    fn start_of_keyword(&self, heard: usize) -> Option<usize> {
        let alone = self.wanted.len() == 1;
        if alone && heard != 1 {
            return None;
        }
        heard.checked_sub(self.wanted.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KOTLIN: &str = include_str!("../../../src-tauri/android/KeywordJudge.kt");
    const PHRASES: [&str; 2] = ["ok majordome", "ok capitaine"];

    fn judge(keyword: &str) -> Judge {
        Judge::new(keyword).expect("a listed keyword")
    }

    fn result(words: &[(&str, f64)]) -> String {
        let listed: Vec<Value> = words
            .iter()
            .map(|(word, confidence)| {
                serde_json::json!({ "conf": confidence, "end": 1.0, "start": 0.5, "word": word })
            })
            .collect();
        let text: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
        serde_json::json!({ "result": listed, "text": text.join(" ") }).to_string()
    }

    fn heard(keyword: &str, confidence: f64) -> Vec<(&str, f64)> {
        keyword.split(' ').map(|word| (word, confidence)).collect()
    }

    fn partial(text: &str) -> String {
        serde_json::json!({ "partial": text }).to_string()
    }

    fn reads_until_heard(judge: &mut Judge, text: &str) -> Option<u32> {
        (1..=100).find(|_| judge.so_far(&partial(text)))
    }

    #[test]
    fn only_the_listed_keywords_are_accepted() {
        for rules in RULES {
            assert!(Judge::new(rules.keyword).is_some());
            assert!(Judge::new(&rules.keyword.to_uppercase()).is_some());
        }
        for keyword in ["", "ok", "capitaine", "ok google", "ok  majordome"] {
            assert!(Judge::new(keyword).is_none(), "{keyword}");
        }
    }

    #[test]
    fn a_phrase_counts_at_the_end_of_what_was_said() {
        for keyword in PHRASES {
            let mut alone = judge(keyword);
            assert!(alone.settled(&result(&heard(keyword, 0.5))), "{keyword}");
            let mut after = vec![("bien", 1.0)];
            after.extend(heard(keyword, 1.0));
            assert!(alone.settled(&result(&after)), "{keyword}");
            after.push(("merci", 1.0));
            assert!(!alone.settled(&result(&after)), "{keyword}");
        }
    }

    #[test]
    fn a_word_of_a_phrase_under_its_confidence_is_refused() {
        for keyword in PHRASES {
            let mut words = heard(keyword, 1.0);
            words[0].1 = 0.49;
            assert!(!judge(keyword).settled(&result(&words)), "{keyword}");
            assert!(
                !judge(keyword).settled(&result(&words[1..])),
                "half of {keyword}"
            );
        }
    }

    #[test]
    fn a_single_word_counts_only_alone() {
        let mut single = judge("majordome");
        assert!(single.settled(&result(&[("majordome", 0.8)])));
        assert!(!single.settled(&result(&[("majordome", 0.79)])));
        for sentence in [
            vec![("un", 1.0), ("majordome", 1.0)],
            vec![("majordome", 1.0), ("merci", 1.0)],
            vec![("[unk]", 1.0), ("majordome", 1.0)],
        ] {
            assert!(!single.settled(&result(&sentence)));
        }
        for text in ["un majordome", "majordome merci", "[unk] majordome"] {
            assert_eq!(reads_until_heard(&mut single, text), None, "{text}");
        }
        assert_eq!(reads_until_heard(&mut single, "majordome"), Some(11));
    }

    #[test]
    fn a_partial_counts_once_it_is_steady() {
        for keyword in PHRASES {
            assert_eq!(
                reads_until_heard(&mut judge(keyword), keyword),
                Some(7),
                "{keyword}"
            );
            let after = format!("bien {keyword}");
            assert_eq!(reads_until_heard(&mut judge(keyword), &after), Some(7));
            let before = format!("{keyword} merci");
            assert_eq!(reads_until_heard(&mut judge(keyword), &before), None);
        }
    }

    #[test]
    fn a_change_or_a_result_starts_the_count_again() {
        let mut steady = judge("ok majordome");
        let said = partial("ok majordome");
        for _ in 0..6 {
            assert!(!steady.so_far(&said));
        }
        assert!(!steady.so_far(&partial("ok maman")));
        for _ in 0..6 {
            assert!(!steady.so_far(&said));
        }
        assert!(!steady.settled(&result(&[])));
        for _ in 0..6 {
            assert!(!steady.so_far(&said));
        }
        assert!(steady.so_far(&said));
    }

    #[test]
    fn silence_and_unreadable_answers_are_not_the_keyword() {
        for rules in RULES {
            let mut one = judge(rules.keyword);
            assert!(!one.settled("{\"text\" : \"\"}"));
            assert!(!one.settled("not json"));
            assert_eq!(reads_until_heard(&mut one, ""), None);
            assert!(!one.so_far("not json"));
        }
    }

    #[test]
    fn the_grammar_holds_the_keyword_its_words_and_its_decoys_once() {
        for rules in RULES {
            let grammar = judge(rules.keyword).grammar();
            let words: Vec<String> = serde_json::from_str(&grammar).expect("a list of words");
            assert_eq!(words[0], rules.keyword);
            assert_eq!(words.last().map(String::as_str), Some("[unk]"));
            for word in rules.keyword.split(' ').chain(rules.alike.split(' ')) {
                assert!(words.iter().any(|listed| listed == word), "{word}");
            }
            for (index, word) in words.iter().enumerate() {
                assert!(!words[..index].contains(word), "{word} twice");
            }
        }
    }

    #[test]
    fn the_phone_judges_with_the_same_table() {
        for rules in RULES {
            let line = format!(
                "\"{}\" to Rules(\"{}\", {}, {})",
                rules.keyword, rules.alike, rules.least_confidence, rules.steady_reads
            );
            assert!(KOTLIN.contains(&line), "{line}");
        }
        assert_eq!(KOTLIN.matches("\" to Rules(").count(), RULES.len());
        assert!(KOTLIN.contains(&format!("\"{COMMON}\"")));
    }
}
