use crate::ask;
use crate::engine_cli::{self, Version};
use crate::error::CoreError;
use crate::names::through_sh;
use crate::ssh::ExecOutput;

pub const SYSTEM: &str = "Windows x86_64";
pub const NEEDED: Version = (0, 29, 0);
pub const COMMAND_MAX: usize = 8000;
const PROBE_MARKER: &str = "__drover_system";
const HOME_SYSTEMS: [&str; 3] = ["MINGW", "MSYS", "CYGWIN"];
const FOLDER: [&str; 3] = ["AppData", "Local", "drover-engine-trial"];
const FILE: &str = "drover-engine.exe";
const POWERSHELL: &str =
    "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand";
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const UPLOAD_LINE: usize = 3000;
const DIGEST_LENGTH: usize = 64;
const PLACED_MARKER: &str = "__drover_engine_placed";
const FILE_NAME_MAX: usize = 64;
const NO_SCP: &str = "__drover_engine_refused|noscp";
const READ_LINES: &str = "try{$o=[IO.File]::Open($t,'CreateNew');try{while($null -ne ($l=[Console]::In.ReadLine())){if($l.Length -gt 0){$b=[Convert]::FromBase64String($l);$o.Write($b,0,$b.Length)}}}finally{$o.Close()}}catch{Refuse 'write'}";
const RUN_SCP: &str = "$s=Join-Path $env:SystemRoot 'System32\\OpenSSH\\scp.exe';if(-not(Test-Path -LiteralPath $s -PathType Leaf)){$s=(Get-Command scp.exe -CommandType Application -ErrorAction SilentlyContinue|Select-Object -First 1).Source};if(-not $s){Refuse 'noscp'};if(Test-Path -LiteralPath $t){Refuse 'write'};try{$i=New-Object Diagnostics.ProcessStartInfo;$i.FileName=$s;$i.Arguments='-t \"'+$t+'\"';$i.UseShellExecute=$false;$p=[Diagnostics.Process]::Start($i);$p.WaitForExit();if($p.ExitCode -ne 0){throw 'scp'}}catch{Refuse 'write'}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copy {
    Scp,
    Lines,
}

impl Copy {
    fn received(self) -> &'static str {
        match self {
            Copy::Scp => RUN_SCP,
            Copy::Lines => READ_LINES,
        }
    }

    pub fn sent(self, binary: &[u8]) -> Vec<u8> {
        match self {
            Copy::Scp => scp_record(binary),
            Copy::Lines => upload_lines(binary),
        }
    }
}

fn scp_record(binary: &[u8]) -> Vec<u8> {
    let mut record = format!("C0644 {} f\n", binary.len()).into_bytes();
    record.extend_from_slice(binary);
    record.push(0);
    record
}

pub fn lacks_scp(output: &ExecOutput) -> bool {
    output.stdout.lines().any(|line| line.trim() == NO_SCP)
}

pub fn without_scp_answers(output: ExecOutput) -> ExecOutput {
    ExecOutput {
        stdout: output.stdout.replace('\0', ""),
        ..output
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Backslash,
    Slash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remote {
    Sh,
    Windows(Shell),
}

pub fn probe_command() -> String {
    through_sh(&format!(r#"echo {PROBE_MARKER} "$(uname -s)""#))
}

pub fn read_probe(output: &ExecOutput) -> Remote {
    let system = output
        .stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix(PROBE_MARKER))
        .map(str::trim)
        .next_back();
    match system {
        Some(name) if HOME_SYSTEMS.iter().any(|home| name.starts_with(home)) => {
            Remote::Windows(Shell::Slash)
        }
        Some(name) if !name.is_empty() && output.status == Some(0) => Remote::Sh,
        _ => Remote::Windows(Shell::Backslash),
    }
}

fn program(shell: Shell) -> String {
    let separator = match shell {
        Shell::Backslash => "\\",
        Shell::Slash => "/",
    };
    format!("{}{separator}{FILE}", FOLDER.join(separator))
}

pub fn ask_command(shell: Shell) -> String {
    format!("{} {}", program(shell), ask::WORD)
}

pub fn attach_command(
    shell: Shell,
    tab: &str,
    cols: u32,
    rows: u32,
    history: u32,
) -> Result<String, CoreError> {
    let words = ask::attach_words(tab, cols, rows, history)?;
    Ok(format!("{} {}", program(shell), words.join(" ")))
}

fn base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let padded = [
            group[0],
            group.get(1).copied().unwrap_or(0),
            group.get(2).copied().unwrap_or(0),
        ];
        let sextets = [
            padded[0] >> 2,
            (padded[0] & 0x03) << 4 | padded[1] >> 4,
            (padded[1] & 0x0f) << 2 | padded[2] >> 6,
            padded[2] & 0x3f,
        ];
        for (index, sextet) in sextets.into_iter().enumerate() {
            if index <= group.len() {
                text.push(char::from(ALPHABET[usize::from(sextet)]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

pub fn upload_lines(binary: &[u8]) -> Vec<u8> {
    let mut lines = Vec::with_capacity(binary.len().div_ceil(3) * 4 + binary.len() / UPLOAD_LINE);
    for part in binary.chunks(UPLOAD_LINE) {
        lines.extend_from_slice(base64(part).as_bytes());
        lines.push(b'\n');
    }
    lines
}

fn valid_digest(sha256: &str) -> Result<&str, CoreError> {
    let hexadecimal = sha256
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if sha256.len() == DIGEST_LENGTH && hexadecimal {
        Ok(sha256)
    } else {
        Err(CoreError::InvalidInput("sha256".to_string()))
    }
}

fn says(file: &str, line: &str) -> String {
    format!("try{{$n=[string](& {file} version 2>$null)}}catch{{$n=''}};if(-not($n -eq '{line}' -or $n.StartsWith('{line} build '))){{")
}

pub fn install_script(
    sha256: &str,
    offered: &str,
    replaced: Option<Version>,
    copy: Copy,
) -> Result<String, CoreError> {
    let digest = valid_digest(sha256)?;
    let brought = engine_cli::version_line(engine_cli::offered_version(offered)?);
    let place = match replaced {
        Some(installed) => format!(
            "if(-not(Test-Path -LiteralPath $f -PathType Leaf)){{Refuse 'absent'}};{}Refuse 'changed'}};$a=\"$d\\.aside.$PID.exe\";try{{[IO.File]::Move($f,$a)}}catch{{Refuse 'place'}};try{{[IO.File]::Move($t,$f)}}catch{{[IO.File]::Move($a,$f);Refuse 'place'}};try{{[IO.File]::Delete($a)}}catch{{}}",
            says("$f", &engine_cli::version_line(installed))
        ),
        None => "if(Test-Path -LiteralPath $f){Refuse 'present'};try{[IO.File]::Move($t,$f)}catch{Refuse 'place'}".to_string(),
    };
    let steps = [
        "$ErrorActionPreference='Stop'".to_string(),
        "$d=Join-Path $env:LOCALAPPDATA 'drover-engine-trial'".to_string(),
        "$f=Join-Path $d 'drover-engine.exe'".to_string(),
        "$t=Join-Path $d \".incoming.$PID.exe\"".to_string(),
        "function Refuse($r){if(Test-Path -LiteralPath $t){Remove-Item -LiteralPath $t -Force};[Console]::Out.WriteLine('__drover_engine_refused|'+$r);exit 1}".to_string(),
        "try{[void][IO.Directory]::CreateDirectory($d)}catch{Refuse 'directory'}".to_string(),
        "Get-ChildItem -LiteralPath $d -Force -Filter '.aside.*' -ErrorAction SilentlyContinue|Remove-Item -Force -ErrorAction SilentlyContinue".to_string(),
        copy.received().to_string(),
        format!("if((Get-FileHash -LiteralPath $t -Algorithm SHA256).Hash.ToLower() -ne '{digest}'){{Refuse 'digest'}}"),
        format!("{}Refuse 'run'}}", says("$t", &brought)),
        "$v=$n".to_string(),
        place,
        "[Console]::Out.WriteLine('__drover_engine_installed|'+$v)".to_string(),
    ];
    Ok(steps.join(";"))
}

fn valid_file_name(name: &str) -> Result<&str, CoreError> {
    let plain = name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.');
    let named = !name.is_empty() && !name.starts_with('.') && name.len() <= FILE_NAME_MAX;
    if plain && named && name != FILE {
        Ok(name)
    } else {
        Err(CoreError::InvalidInput("file".to_string()))
    }
}

pub fn console_script(
    name: &str,
    sha256: &str,
    replacing: bool,
    copy: Copy,
) -> Result<String, CoreError> {
    let name = valid_file_name(name)?;
    let digest = valid_digest(sha256)?;
    let present = if replacing {
        format!("if(Same $f){{Remove-Item -LiteralPath $t -Force}}else{{$a=\"$d\\.aside.$PID.{name}\";try{{[IO.File]::Move($f,$a)}}catch{{Refuse 'place'}};try{{[IO.File]::Move($t,$f)}}catch{{[IO.File]::Move($a,$f);Refuse 'place'}};try{{[IO.File]::Delete($a)}}catch{{}}}}")
    } else {
        "Remove-Item -LiteralPath $t -Force".to_string()
    };
    let steps = [
        "$ErrorActionPreference='Stop'".to_string(),
        "$d=Join-Path $env:LOCALAPPDATA 'drover-engine-trial'".to_string(),
        format!("$f=Join-Path $d '{name}'"),
        format!("$t=Join-Path $d \".incoming.$PID.{name}\""),
        "function Refuse($r){if(Test-Path -LiteralPath $t){Remove-Item -LiteralPath $t -Force};[Console]::Out.WriteLine('__drover_engine_refused|'+$r);exit 1}".to_string(),
        format!("function Same($p){{try{{(Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower() -eq '{digest}'}}catch{{$false}}}}"),
        "try{[void][IO.Directory]::CreateDirectory($d)}catch{Refuse 'directory'}".to_string(),
        copy.received().to_string(),
        "if(-not(Same $t)){Refuse 'digest'}".to_string(),
        format!("if(Test-Path -LiteralPath $f){{{present}}}else{{try{{[IO.File]::Move($t,$f)}}catch{{Refuse 'place'}}}}"),
        format!("[Console]::Out.WriteLine('{PLACED_MARKER}|{name}')"),
    ];
    Ok(steps.join(";"))
}

pub fn read_placed(output: &ExecOutput, name: &str) -> Result<(), CoreError> {
    let confirmed = format!("{PLACED_MARKER}|{name}");
    let placed = output.stdout.lines().any(|line| line.trim() == confirmed);
    if output.status == Some(0) && placed {
        return Ok(());
    }
    let refused = output
        .stdout
        .lines()
        .find_map(|line| line.trim().strip_prefix("__drover_engine_refused|"));
    Err(engine_cli::install_failure(refused.unwrap_or_default()))
}

pub fn encoded(script: &str) -> Result<String, CoreError> {
    let units: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let command = format!("{POWERSHELL} {}", base64(&units));
    if command.len() > COMMAND_MAX {
        return Err(CoreError::InvalidInput("script".to_string()));
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn answer(status: Option<u32>, stdout: &str) -> ExecOutput {
        ExecOutput {
            status,
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn a_file_goes_through_the_scp_of_the_machine_and_by_lines_where_there_is_none() {
        let record = Copy::Scp.sent(b"abc");
        assert_eq!(record, b"C0644 3 f\nabc\0");
        assert_eq!(Copy::Lines.sent(b"foo"), b"Zm9v\n");
        for script in [
            install_script(DIGEST, "0.10.0", None, Copy::Scp).unwrap(),
            install_script(DIGEST, "0.10.0", Some((0, 9, 0)), Copy::Scp).unwrap(),
            console_script("conpty.dll", DIGEST, true, Copy::Scp).unwrap(),
        ] {
            let order = [
                "$s=Join-Path $env:SystemRoot 'System32\\OpenSSH\\scp.exe'",
                "if(-not(Test-Path -LiteralPath $s -PathType Leaf))",
                "Get-Command scp.exe -CommandType Application",
                "Refuse 'noscp'",
                "if(Test-Path -LiteralPath $t){Refuse 'write'}",
                "$i.Arguments='-t \"'+$t+'\"'",
                "$i.UseShellExecute=$false",
                "if($p.ExitCode -ne 0){throw 'scp'}",
                "Refuse 'digest'",
                "[IO.File]::Move($t,$f)",
            ];
            assert!(script.contains(DIGEST));
            let mut from = 0;
            for step in order {
                let found = script[from..].find(step);
                assert!(found.is_some(), "{step} is missing or out of order");
                from += found.unwrap_or_default();
            }
            assert!(!script.contains("ReadLine"));
            assert!(encoded(&script).is_ok());
        }
        let absent = answer(Some(1), "__drover_engine_refused|noscp\r\n");
        assert!(lacks_scp(&absent));
        assert!(!lacks_scp(&answer(
            Some(1),
            "__drover_engine_refused|write\n"
        )));
        let placed = without_scp_answers(answer(
            Some(0),
            "\0\0\0__drover_engine_placed|conpty.dll\r\n",
        ));
        assert!(read_placed(&placed, "conpty.dll").is_ok());
    }

    #[test]
    fn one_probe_tells_a_linux_shell_from_the_shells_of_windows() {
        assert_eq!(
            probe_command(),
            r#"/bin/sh -c 'echo __drover_system "$(uname -s)"'"#
        );
        let linux = answer(Some(0), "Welcome to WSL\n__drover_system Linux\n");
        assert_eq!(read_probe(&linux), Remote::Sh);
        for home in ["MINGW64_NT-10.0-20348", "MSYS_NT-10.0", "CYGWIN_NT-10.0"] {
            let seen = answer(Some(0), &format!("__drover_system {home}\r\n"));
            assert_eq!(read_probe(&seen), Remote::Windows(Shell::Slash), "{home}");
        }
        for silent in [
            answer(Some(1), "'/bin/sh' is not recognized\r\n"),
            answer(Some(1), ""),
            answer(None, ""),
            answer(Some(0), "__drover_system\n"),
            answer(Some(127), "__drover_system Linux\n"),
        ] {
            assert_eq!(read_probe(&silent), Remote::Windows(Shell::Backslash));
        }
    }

    #[test]
    fn the_command_is_constant_and_carries_plain_words_only() {
        assert_eq!(
            ask_command(Shell::Backslash),
            r"AppData\Local\drover-engine-trial\drover-engine.exe ask"
        );
        assert_eq!(
            ask_command(Shell::Slash),
            "AppData/Local/drover-engine-trial/drover-engine.exe ask"
        );
        assert_eq!(
            attach_command(Shell::Backslash, "drv_api_bash_1", 120, 40, 5000).unwrap(),
            r"AppData\Local\drover-engine-trial\drover-engine.exe attach drv_api_bash_1 --frames --cols 120 --rows 40 --history 5000"
        );
        for name in [
            "main",
            "drv_a_bash_1 & calc",
            "drv_a_bash_1;id",
            "drv_%OS%_bash_1",
            "drv_$(id)_bash_1",
            "drv_a_bash_1\r\ncalc",
            "drv_a_bash_1 --history 1",
        ] {
            assert!(
                attach_command(Shell::Backslash, name, 80, 24, 100).is_err(),
                "{name:?}"
            );
        }
    }

    #[test]
    fn bytes_become_text_lines_a_script_can_read() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
        let binary: Vec<u8> = (0..=255u8).cycle().take(2 * UPLOAD_LINE + 1).collect();
        let lines = upload_lines(&binary);
        let text = String::from_utf8(lines).unwrap();
        let read: Vec<&str> = text.lines().collect();
        assert_eq!(read.len(), 3);
        assert_eq!(read[0].len(), 4000);
        assert_eq!(read[2], "cA==");
        assert!(text.ends_with('\n'));
        assert!(text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=\n".contains(c)));
    }

    #[test]
    fn the_install_checks_the_file_before_it_places_it_and_never_over_another() {
        let script = install_script(DIGEST, "0.10.0", None, Copy::Lines).unwrap();
        let order = [
            "$ErrorActionPreference='Stop'",
            "$env:LOCALAPPDATA 'drover-engine-trial'",
            "[IO.File]::Open($t,'CreateNew')",
            "[Convert]::FromBase64String($l)",
            "Get-FileHash -LiteralPath $t -Algorithm SHA256",
            DIGEST,
            "Refuse 'digest'",
            "& $t version",
            "$n -eq 'drover-engine 0.10.0 contract 1'",
            "Refuse 'run'",
            "if(Test-Path -LiteralPath $f){Refuse 'present'}",
            "[IO.File]::Move($t,$f)",
            "__drover_engine_installed|",
        ];
        let mut from = 0;
        for step in order {
            let found = script[from..].find(step);
            assert!(found.is_some(), "{step} is missing or out of order");
            from += found.unwrap();
        }
        assert!(!script.contains(".aside.$PID"));
        assert!(!script.contains('\n'));
        assert!(!script.contains("AppData\\Local\\Drover"));
    }

    #[test]
    fn a_replacement_keeps_the_engine_that_runs_aside_and_puts_it_back_on_failure() {
        let script = install_script(DIGEST, "0.10.0", Some((0, 9, 0)), Copy::Lines).unwrap();
        let order = [
            "Get-FileHash",
            "& $t version",
            "Refuse 'run'",
            "Test-Path -LiteralPath $f -PathType Leaf",
            "Refuse 'absent'",
            "& $f version",
            "$n -eq 'drover-engine 0.9.0 contract 1'",
            "Refuse 'changed'",
            "[IO.File]::Move($f,$a)",
            "[IO.File]::Move($t,$f)",
            "[IO.File]::Move($a,$f);Refuse 'place'",
            "__drover_engine_installed|'+$v",
        ];
        let mut from = 0;
        for step in order {
            let found = script[from..].find(step);
            assert!(found.is_some(), "{step} is missing or out of order");
            from += found.unwrap();
        }
        assert!(!script.contains("Refuse 'present'"));
    }

    #[test]
    fn a_console_file_is_checked_before_it_is_placed_and_kept_where_one_is() {
        let script = console_script("conpty.dll", DIGEST, false, Copy::Lines).unwrap();
        let order = [
            "$ErrorActionPreference='Stop'",
            "$f=Join-Path $d 'conpty.dll'",
            "$t=Join-Path $d \".incoming.$PID.conpty.dll\"",
            "[IO.File]::Open($t,'CreateNew')",
            "if(-not(Same $t)){Refuse 'digest'}",
            "if(Test-Path -LiteralPath $f){Remove-Item -LiteralPath $t -Force}",
            "else{try{[IO.File]::Move($t,$f)}catch{Refuse 'place'}}",
            "__drover_engine_placed|conpty.dll",
        ];
        let mut from = 0;
        for step in order {
            let found = script[from..].find(step);
            assert!(found.is_some(), "{step} is missing or out of order");
            from += found.unwrap();
        }
        assert!(script.contains(DIGEST));
        assert!(!script.contains(".aside.") && !script.contains('\n'));
        let replacing = console_script("OpenConsole.exe", DIGEST, true, Copy::Lines).unwrap();
        let order = [
            "if(-not(Same $t)){Refuse 'digest'}",
            "if(Test-Path -LiteralPath $f){if(Same $f){Remove-Item -LiteralPath $t -Force}",
            "$a=\"$d\\.aside.$PID.OpenConsole.exe\"",
            "[IO.File]::Move($f,$a)",
            "[IO.File]::Move($t,$f)",
            "[IO.File]::Move($a,$f);Refuse 'place'",
            "__drover_engine_placed|OpenConsole.exe",
        ];
        let mut from = 0;
        for step in order {
            let found = replacing[from..].find(step);
            assert!(found.is_some(), "{step} is missing or out of order");
            from += found.unwrap();
        }
        for script in [&script, &replacing] {
            let command = encoded(script).unwrap();
            assert!(command.len() < COMMAND_MAX, "{}", command.len());
        }
    }

    #[test]
    fn only_a_plain_file_name_and_a_digest_reach_the_console_script() {
        for name in [
            "",
            ".hidden",
            "drover-engine.exe",
            "a b.dll",
            "..\\conpty.dll",
            "sub/conpty.dll",
            "conpty.dll'; calc; '",
            "$(calc).dll",
            "conpty.dll\r\ncalc",
            &"a".repeat(FILE_NAME_MAX + 1),
        ] {
            assert!(
                console_script(name, DIGEST, false, Copy::Lines).is_err(),
                "{name:?}"
            );
            assert!(
                console_script(name, DIGEST, true, Copy::Lines).is_err(),
                "{name:?}"
            );
        }
        let quoted = format!("{}'", &DIGEST[1..]);
        for digest in ["", "abc", &quoted, &DIGEST.to_uppercase()] {
            assert!(console_script("conpty.dll", digest, false, Copy::Lines).is_err());
        }
    }

    #[test]
    fn a_console_file_counts_only_when_the_machine_confirms_its_name() {
        let placed = answer(Some(0), "__drover_engine_placed|conpty.dll\r\n");
        assert!(read_placed(&placed, "conpty.dll").is_ok());
        assert!(read_placed(&placed, "OpenConsole.exe").is_err());
        for unconfirmed in [
            answer(Some(1), "__drover_engine_placed|conpty.dll\n"),
            answer(None, "__drover_engine_placed|conpty.dll\n"),
            answer(Some(0), ""),
            answer(Some(0), "__drover_engine_placed|conpty.dll and more\n"),
        ] {
            let refused = read_placed(&unconfirmed, "conpty.dll").unwrap_err();
            assert_eq!(refused.code(), "engine_install_failed");
        }
        let refused = answer(Some(1), "__drover_engine_refused|digest\r\n");
        let reason = read_placed(&refused, "conpty.dll").unwrap_err().to_string();
        assert!(reason.contains("differs"), "{reason}");
    }

    #[test]
    fn only_a_digest_and_a_version_reach_the_script_and_it_fits_one_command() {
        let long = format!("{DIGEST}0");
        let quoted = format!("{}'", &DIGEST[1..]);
        for refused in ["", "abc", &long, &quoted, &DIGEST.to_uppercase()] {
            assert!(install_script(refused, "0.10.0", None, Copy::Lines).is_err());
        }
        for offered in ["", "0.10", "0.10.0'; calc; '", "$(calc)", "0.10.0 "] {
            assert!(
                install_script(DIGEST, offered, None, Copy::Lines).is_err(),
                "{offered}"
            );
        }
        for replaced in [None, Some((0, 9, 0))] {
            let script = install_script(DIGEST, "0.10.0", replaced, Copy::Lines).unwrap();
            let command = encoded(&script).unwrap();
            assert!(command.len() < COMMAND_MAX, "{}", command.len());
            let words: Vec<&str> = command.split(' ').collect();
            assert_eq!(words.len(), 7);
            assert!(words[6]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)));
        }
        assert!(encoded(&"a".repeat(COMMAND_MAX)).is_err());
        assert_eq!(
            encoded("a").unwrap(),
            "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand YQA="
        );
    }
}
