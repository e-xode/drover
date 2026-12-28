pub enum Line {
    Verdict {
        id: String,
        pass: bool,
        text: String,
    },
    Note(String),
}

pub fn verdict(id: &str, pass: bool, text: String) -> Line {
    Line::Verdict {
        id: id.to_string(),
        pass,
        text,
    }
}

pub fn note(text: String) -> Line {
    Line::Note(text)
}

impl Line {
    pub fn encode(&self) -> String {
        match self {
            Line::Verdict { id, pass, text } => {
                format!(
                    "VERDICT|{id}|{}|{text}",
                    if *pass { "PASS" } else { "FAIL" }
                )
            }
            Line::Note(text) => format!("NOTE|{text}"),
        }
    }

    pub fn decode(line: &str) -> Option<Line> {
        let mut fields = line.trim().splitn(4, '|');
        match fields.next()? {
            "VERDICT" => {
                let id = fields.next()?.to_string();
                let pass = fields.next()? == "PASS";
                Some(Line::Verdict {
                    id,
                    pass,
                    text: fields.next()?.to_string(),
                })
            }
            "NOTE" => Some(Line::Note(fields.collect::<Vec<_>>().join("|"))),
            _ => None,
        }
    }
}

pub fn encode_all(lines: &[Line]) -> String {
    lines
        .iter()
        .map(Line::encode)
        .collect::<Vec<_>>()
        .join("\n")
}
