use drover_core::CoreError;
use ureq::http::Uri;

pub const MAX_ADDRESS: usize = 500;
const HTTPS_PORT: u16 = 443;

pub struct Address(String);

impl Address {
    pub fn parse(text: &str) -> Result<Self, CoreError> {
        let text = text.trim();
        let refused =
            |c: char| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '\\');
        if text.chars().count() > MAX_ADDRESS || text.contains(refused) {
            return Err(CoreError::VoiceAddress);
        }
        origin(text).ok_or(CoreError::VoiceAddress)?;
        Ok(Self(text.trim_end_matches('/').to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn origin(text: &str) -> Option<(String, u16)> {
    let uri: Uri = text.parse().ok()?;
    if uri.scheme_str() != Some("https") {
        return None;
    }
    let authority = uri.authority()?.as_str();
    if authority.contains('@') {
        return None;
    }
    let host = uri.host().filter(|host| !host.is_empty())?;
    let port = match authority.strip_prefix(host)? {
        "" => HTTPS_PORT,
        _ => uri.port_u16().filter(|port| *port > 0)?,
    };
    Some((host.to_ascii_lowercase(), port))
}

pub fn same_origin(first: &Address, second: &Address) -> bool {
    origin(first.as_str()) == origin(second.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Option<String> {
        Address::parse(text)
            .ok()
            .map(|address| address.as_str().to_string())
    }

    fn same(first: &str, second: &str) -> bool {
        match (Address::parse(first), Address::parse(second)) {
            (Ok(first), Ok(second)) => same_origin(&first, &second),
            _ => panic!("both addresses are valid"),
        }
    }

    #[test]
    fn keeps_the_path_and_drops_the_last_slashes() {
        assert_eq!(
            parsed("  https://voice.example.test/api/v1//  ").as_deref(),
            Some("https://voice.example.test/api/v1")
        );
        assert_eq!(
            parsed("https://voice.example.test:8443/").as_deref(),
            Some("https://voice.example.test:8443")
        );
        assert!(parsed("https://[::1]:8443/v1").is_some());
    }

    #[test]
    fn takes_nothing_but_a_plain_https_address() {
        let long = format!("https://voice.example.test/{}", "a".repeat(MAX_ADDRESS));
        for text in [
            "",
            "https://",
            "http://voice.example.test",
            "voice.example.test",
            "ftp://voice.example.test",
            "https://user@voice.example.test",
            "https://user:secret@voice.example.test",
            "https://voice.example.test@voice.example.test:443",
            "https://voice.example.test/v1?key=1",
            "https://voice.example.test/v1#part",
            "https://voice.example.test/a b",
            "https://voice.example.test:",
            "https://voice.example.test:0",
            "https://voice.example.test:99999",
            "https://voice.example.test\\@other.example.test",
            long.as_str(),
        ] {
            assert!(parsed(text).is_none(), "{text}");
        }
    }

    #[test]
    fn compares_scheme_host_and_port() {
        assert!(same(
            "https://voice.example.test/v1",
            "https://VOICE.example.test:443/v2"
        ));
        assert!(!same(
            "https://voice.example.test",
            "https://voice.example.test:8443"
        ));
        assert!(!same(
            "https://voice.example.test",
            "https://other.example.test"
        ));
    }
}
