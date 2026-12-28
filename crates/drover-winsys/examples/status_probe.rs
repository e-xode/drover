#[cfg(windows)]
mod probe {
    use std::env;
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read, Write};
    use std::mem::zeroed;
    use std::os::windows::io::AsRawHandle;
    use std::sync::mpsc::{channel, Receiver};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetConsoleScreenBufferInfo, SetConsoleMode, CONSOLE_SCREEN_BUFFER_INFO,
        ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
    };

    const QUERY: &[u8] = b"\x1b]7501;?\x1b\\";
    const OPENING: &[u8] = b"probe-started\r\n\x1b]7501;?\x1b\\\x1b[?2026$p\x1b[c";
    const WORKING: &[u8] = b"\x1b]7501;state=working:id=probe:msg=c2VjcmV0:app=probe\x07";
    const FORCED: &[u8] = b"\x1b]7501;state=working:id=forced\x07probe-forced\r\n";
    const BLOCKED: &[u8] =
        b"\x1b]7501;state=blocked:kind=permission:id=probe\x1b\\probe-blocked\r\n";
    const PAINTED: &[u8] = b"\x1b[?1049h\x1b[2J\x1b[5;3Hprobe-alt-screen";
    const LEFT: &[u8] = b"\x1b[?1049lprobe-bye\r\n";
    const READY: &[u8] = b"probe-ready\r\n";
    const ASKED: &[u8] = b"probe-asked\r\n";
    const LISTENING: Duration = Duration::from_millis(1500);
    const ATTRIBUTES: &[u8] = b"\x1b[?";
    const HANDSHAKE_MAX: Duration = Duration::from_secs(4);

    fn last() -> io::Error {
        io::Error::last_os_error()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn holds(all: &[u8], wanted: &[u8]) -> bool {
        all.windows(wanted.len()).any(|window| window == wanted)
    }

    fn attributes_seen(all: &[u8]) -> bool {
        (0..all.len()).any(|start| {
            all[start..].strip_prefix(ATTRIBUTES).is_some_and(|rest| {
                let ending = rest
                    .iter()
                    .find(|byte| !(byte.is_ascii_digit() || **byte == b';'));
                ending == Some(&b'c')
            })
        })
    }

    struct Terminal {
        input: File,
        output: File,
        usual: u32,
    }

    impl Terminal {
        fn open() -> io::Result<Self> {
            let input = OpenOptions::new().read(true).write(true).open("CONIN$")?;
            let output = OpenOptions::new().read(true).write(true).open("CONOUT$")?;
            let (mut usual, mut shown) = (0u32, 0u32);
            let prepared = unsafe {
                GetConsoleMode(input.as_raw_handle(), &mut usual) != 0
                    && SetConsoleMode(input.as_raw_handle(), ENABLE_VIRTUAL_TERMINAL_INPUT) != 0
                    && GetConsoleMode(output.as_raw_handle(), &mut shown) != 0
                    && SetConsoleMode(
                        output.as_raw_handle(),
                        shown | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                    ) != 0
            };
            if !prepared {
                return Err(last());
            }
            Ok(Self {
                input,
                output,
                usual,
            })
        }

        fn say(&self, bytes: &[u8]) -> io::Result<()> {
            (&self.output).write_all(bytes)
        }

        fn size(&self) -> io::Result<(i16, i16)> {
            let mut facts: CONSOLE_SCREEN_BUFFER_INFO = unsafe { zeroed() };
            let read =
                unsafe { GetConsoleScreenBufferInfo(self.output.as_raw_handle(), &mut facts) };
            if read == 0 {
                return Err(last());
            }
            let window = facts.srWindow;
            Ok((
                window.Right - window.Left + 1,
                window.Bottom - window.Top + 1,
            ))
        }

        fn leave(&self) {
            unsafe { SetConsoleMode(self.input.as_raw_handle(), self.usual) };
        }
    }

    fn listen(mut input: File) -> Receiver<Vec<u8>> {
        let (sender, received) = channel();
        thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            while let Ok(read) = input.read(&mut buffer) {
                if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
        received
    }

    fn handshake(typed: &Receiver<Vec<u8>>, notes: &mut File) -> io::Result<Vec<u8>> {
        let started = Instant::now();
        let mut all = Vec::new();
        while !(holds(&all, QUERY) && attributes_seen(&all)) {
            let Some(left) = HANDSHAKE_MAX.checked_sub(started.elapsed()) else {
                break;
            };
            let Ok(chunk) = typed.recv_timeout(left) else {
                break;
            };
            let at = started.elapsed().as_millis();
            writeln!(notes, "chunk {at} {}", hex(&chunk))?;
            all.extend(chunk);
        }
        writeln!(notes, "all {}", hex(&all))?;
        Ok(all)
    }

    fn asked_again(
        terminal: &Terminal,
        typed: &Receiver<Vec<u8>>,
        notes: &mut File,
        label: &str,
    ) -> io::Result<()> {
        terminal.say(QUERY)?;
        let started = Instant::now();
        let mut all = Vec::new();
        while let Some(left) = LISTENING.checked_sub(started.elapsed()) {
            match typed.recv_timeout(left) {
                Ok(chunk) => all.extend(chunk),
                Err(_) => break,
            }
        }
        writeln!(notes, "{label} {}", hex(&all))
    }

    fn obey(
        terminal: &Terminal,
        typed: &Receiver<Vec<u8>>,
        notes: &mut File,
        line: &[u8],
    ) -> io::Result<bool> {
        match line {
            b"ask" => {
                asked_again(terminal, typed, notes, "asked")?;
                terminal.say(ASKED)?;
            }
            b"force" => terminal.say(FORCED)?,
            b"block" => terminal.say(BLOCKED)?,
            b"paint" => terminal.say(PAINTED)?,
            b"size" => {
                let (cols, rows) = terminal.size()?;
                terminal.say(format!("probe-size-{cols}x{rows}\r\n").as_bytes())?;
            }
            b"quit" => {
                terminal.say(LEFT)?;
                return Ok(false);
            }
            other => writeln!(notes, "typed {}", hex(other))?,
        }
        Ok(true)
    }

    pub fn run() -> io::Result<()> {
        let result = env::args().nth(1).ok_or(io::ErrorKind::InvalidInput)?;
        let mut notes = OpenOptions::new().create(true).append(true).open(result)?;
        let terminal = Terminal::open()?;
        let typed = listen(terminal.input.try_clone()?);
        terminal.say(OPENING)?;
        let answers = handshake(&typed, &mut notes)?;
        asked_again(&terminal, &typed, &mut notes, "again")?;
        if holds(&answers, QUERY) {
            terminal.say(WORKING)?;
        }
        terminal.say(READY)?;
        let mut line = Vec::new();
        while let Ok(chunk) = typed.recv() {
            for byte in chunk {
                if byte != b'\r' {
                    line.push(byte);
                    continue;
                }
                if !obey(&terminal, &typed, &mut notes, &line)? {
                    terminal.leave();
                    return Ok(());
                }
                line.clear();
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    probe::run()
}

#[cfg(not(windows))]
fn main() {}
