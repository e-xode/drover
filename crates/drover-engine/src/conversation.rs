use crate::failure::Failure;
use crate::protocol::{Request, REQUEST_MAX};
use std::io::{BufRead, Read, Write};

pub const END_MARKER: &str = "//end";
const VERSION_REQUEST: &str = "version\n";

fn answered(reply: Result<String, Failure>) -> String {
    match reply {
        Ok(body) => format!("ok\n{body}{END_MARKER}\n"),
        Err(failure) => format!("no {}\n{END_MARKER}\n", failure.code()),
    }
}

fn next_line(input: &mut impl BufRead) -> Option<Result<String, Failure>> {
    let mut line = String::new();
    match input.take(REQUEST_MAX).read_line(&mut line) {
        Ok(0) => return None,
        Ok(_) => {}
        Err(_) => return Some(Err(Failure::Protocol)),
    }
    if !line.ends_with('\n') {
        if line.len() as u64 >= REQUEST_MAX {
            return Some(Err(Failure::Protocol));
        }
        line.push('\n');
    }
    if line.ends_with("\r\n") {
        line.truncate(line.len() - 2);
        line.push('\n');
    }
    Some(Ok(line))
}

pub fn converse(
    mut input: impl BufRead,
    mut output: impl Write,
    ask: impl Fn(Request) -> Result<String, Failure>,
    version: &str,
) -> Result<(), Failure> {
    while let Some(line) = next_line(&mut input) {
        let unreadable = line.is_err();
        let mut listing = false;
        let reply = match line {
            Ok(line) if line == VERSION_REQUEST => Ok(version.to_string()),
            Ok(line) => match Request::parse(&line) {
                Ok(Request::Attach { .. }) => Err(Failure::Protocol),
                Ok(request) => {
                    listing = request == Request::List;
                    ask(request)
                }
                Err(failure) => Err(failure),
            },
            Err(failure) => Err(failure),
        };
        let left_elevated = listing && reply == Err(Failure::NotLowered);
        output.write_all(answered(reply).as_bytes())?;
        output.flush()?;
        if unreadable || left_elevated {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn each_request_is_answered_and_closed_by_a_marker() {
        assert_eq!(
            answered(Ok("//|drv_a_bash_1|0\n".into())),
            "ok\n//|drv_a_bash_1|0\n//end\n"
        );
        assert_eq!(answered(Ok(String::new())), "ok\n//end\n");
        assert_eq!(
            answered(Err(Failure::UnknownTab)),
            "no unknown_tab\n//end\n"
        );
    }

    #[test]
    fn a_listing_refused_for_want_of_a_lower_level_ends_the_conversation() {
        let mut said = Vec::new();
        converse(
            io::Cursor::new(&b"stop\nlist\nlist\n"[..]),
            &mut said,
            |_| Err(Failure::NotLowered),
            "",
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(said).unwrap(),
            "no not_lowered\n//end\nno not_lowered\n//end\n"
        );
    }

    #[test]
    fn a_line_is_bounded_and_ends_the_conversation_when_it_is_not() {
        let mut input = io::Cursor::new(b"list\r\nstop".to_vec());
        assert_eq!(next_line(&mut input), Some(Ok("list\n".to_string())));
        assert_eq!(next_line(&mut input), Some(Ok("stop\n".to_string())));
        assert_eq!(next_line(&mut input), None);
        let mut endless = io::Cursor::new(vec![b'a'; 2 * REQUEST_MAX as usize]);
        assert_eq!(next_line(&mut endless), Some(Err(Failure::Protocol)));
        let mut unreadable = io::Cursor::new(vec![0xff, b'\n']);
        assert_eq!(next_line(&mut unreadable), Some(Err(Failure::Protocol)));
    }
}
