use crate::microphone::{samples, Block, Guard};
use crate::wav::SAMPLE_RATE;
use drover_core::CoreError;
use pulseaudio::protocol::{ChannelMap, RecordStreamParams, SampleFormat, SampleSpec};
use pulseaudio::{Client, RecordStream};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;

const APPLICATION: &std::ffi::CStr = c"Drover";
const PATIENCE: Duration = Duration::from_secs(5);
const BLOCK_BYTES: u32 = SAMPLE_RATE / 10 * 2;

struct Capture {
    socket: UnixStream,
    _stream: RecordStream,
    _client: Client,
}

impl Drop for Capture {
    fn drop(&mut self) {
        hang_up(&self.socket);
    }
}

fn hang_up(socket: &UnixStream) {
    if let Err(err) = socket.shutdown(Shutdown::Both) {
        eprintln!("{err}");
    }
}

fn unavailable(err: impl std::fmt::Display) -> CoreError {
    eprintln!("{err}");
    CoreError::MicrophoneUnavailable
}

fn connect() -> Result<(Client, UnixStream), CoreError> {
    let path = pulseaudio::socket_path_from_env().ok_or(CoreError::MicrophoneUnavailable)?;
    let socket = UnixStream::connect(path).map_err(unavailable)?;
    socket
        .set_read_timeout(Some(PATIENCE))
        .and_then(|()| socket.set_write_timeout(Some(PATIENCE)))
        .map_err(unavailable)?;
    let kept = socket.try_clone().map_err(unavailable)?;
    let cookie = pulseaudio::cookie_path_from_env().and_then(|path| std::fs::read(path).ok());
    let client = Client::new_unix(APPLICATION, socket, cookie).map_err(unavailable)?;
    Ok((client, kept))
}

fn wanted() -> SampleSpec {
    SampleSpec {
        format: SampleFormat::S16Le,
        channels: 1,
        sample_rate: SAMPLE_RATE,
    }
}

fn record(
    client: &Client,
    socket: &UnixStream,
    blocks: Sender<Block>,
) -> Result<RecordStream, CoreError> {
    let mut params = RecordStreamParams {
        sample_spec: wanted(),
        channel_map: ChannelMap::mono(),
        ..Default::default()
    };
    params.buffer_attr.fragment_size = BLOCK_BYTES;
    params.flags.adjust_latency = true;
    let sink = move |heard: &[u8]| {
        let _ = blocks.send(samples(heard));
    };
    let (answered, waiting) = channel::<()>();
    let watched = socket.try_clone().map_err(unavailable)?;
    std::thread::spawn(move || {
        if waiting.recv_timeout(PATIENCE) == Err(RecvTimeoutError::Timeout) {
            hang_up(&watched);
        }
    });
    let stream =
        futures::executor::block_on(client.create_record_stream(params, sink)).map_err(unavailable);
    drop(answered);
    stream
}

pub(crate) fn open(blocks: Sender<Block>) -> Result<Guard, CoreError> {
    let (client, socket) = connect()?;
    let stream = record(&client, &socket, blocks).inspect_err(|_| hang_up(&socket))?;
    let given = *stream.sample_spec();
    let capture = Capture {
        socket,
        _stream: stream,
        _client: client,
    };
    if given != wanted() {
        return Err(CoreError::MicrophoneUnavailable);
    }
    Ok(Box::new(capture))
}
