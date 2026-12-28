use crate::error::CoreError;
use rand::RngExt;

pub const IMAGE_MAX_BYTES: usize = 10 * 1024 * 1024;

fn extension(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else if data.get(..4) == Some(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}

pub fn file_name(data: &[u8]) -> Result<String, CoreError> {
    if data.len() > IMAGE_MAX_BYTES {
        return Err(CoreError::ImageTooLarge);
    }
    let extension = extension(data).ok_or(CoreError::ImageUnsupported)?;
    let id: u64 = rand::rng().random();
    Ok(format!("paste-{id:016x}.{extension}"))
}

pub fn uploaded_path(output: &str, file_name: &str) -> Result<String, CoreError> {
    output
        .lines()
        .last()
        .filter(|line| line.starts_with('/') && line.ends_with(file_name))
        .map(typed)
        .ok_or_else(|| {
            CoreError::RemoteCommand("the machine did not return the image path".to_string())
        })
}

pub fn typed_in_powershell(path: &str) -> String {
    format!("'{}'", path.replace('\'', "''"))
}

pub fn typed(path: &str) -> String {
    if path
        .chars()
        .all(|c| c.is_alphanumeric() || "/._-".contains(c))
    {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

pub fn upload_command(file_name: &str) -> String {
    format!(
        "umask 077; d=\"$HOME/.cache/drover/images\"; mkdir -p \"$d\" && find \"$d\" -type f -name 'paste-*' -mtime +0 -exec rm -f {{}} + && cat > \"$d/{file_name}\" && printf '%s\\n' \"$d/{file_name}\""
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_shell_prints_at_start_is_not_part_of_the_path() {
        let output = "Welcome\n/home/dev/.cache/drover/images/paste-1.png\n";
        assert_eq!(
            uploaded_path(output, "paste-1.png").unwrap(),
            "/home/dev/.cache/drover/images/paste-1.png"
        );
        assert!(uploaded_path("Welcome\n", "paste-1.png").is_err());
        assert_eq!(
            uploaded_path("/home/de v's/paste-1.png", "paste-1.png").unwrap(),
            "'/home/de v'\\''s/paste-1.png'"
        );
        assert_eq!(
            typed_in_powershell(r"C:\Users\de v's\paste-1.png"),
            r"'C:\Users\de v''s\paste-1.png'"
        );
    }

    #[test]
    fn only_images_get_a_name_and_the_name_is_ours() {
        let name = file_name(b"\x89PNG\r\n\x1a\nrest").unwrap();
        assert!(name.starts_with("paste-") && name.ends_with(".png"));
        assert!(name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')));
        assert!(file_name(b"RIFF0000WEBPrest").unwrap().ends_with(".webp"));
        assert!(matches!(
            file_name(b"#!/bin/sh\n"),
            Err(CoreError::ImageUnsupported)
        ));
        assert!(matches!(
            file_name(&vec![0; IMAGE_MAX_BYTES + 1]),
            Err(CoreError::ImageTooLarge)
        ));
    }
}
