use crate::cancel::{self, Sound};
use crate::microphone::{samples, Block, Guard, Held};
use crate::output::{Kind, Output};
use crate::wav::SAMPLE_RATE;
use drover_core::CoreError;
use pulseaudio::protocol::port_info::PortType;
use pulseaudio::protocol::{
    ChannelMap, Prop, RecordStreamParams, SampleFormat, SampleSpec, SinkInfo,
};
use pulseaudio::{Client, RecordStream};
use std::ffi::CString;
use std::future::Future;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;

const APPLICATION: &std::ffi::CStr = c"Drover";
const PATIENCE: Duration = Duration::from_secs(5);
const BLOCK_BYTES: u32 = SAMPLE_RATE / 10 * 2;
const CANCELLED_BYTES: u32 = SAMPLE_RATE / 50 * 2;

struct Reference<Stream> {
    stream: Option<Stream>,
    sounds: Sender<Sound>,
}

impl<Stream> Reference<Stream> {
    fn close(&mut self) {
        if let Some(stream) = self.stream.take() {
            if self.sounds.send(Sound::ReadingOver).is_err() {
                eprintln!("the echo canceller is gone");
            }
            drop(stream);
        }
    }
}

struct Capture {
    socket: UnixStream,
    _microphone: RecordStream,
    played: Option<Reference<RecordStream>>,
    _client: Client,
}

impl Held for Capture {
    fn reading_over(&mut self) {
        if let Some(played) = self.played.as_mut() {
            played.close();
        }
    }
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

fn within_patience<T>(
    socket: &UnixStream,
    request: impl Future<Output = T>,
) -> Result<T, CoreError> {
    let (answered, waiting) = channel::<()>();
    let watched = socket.try_clone().map_err(unavailable)?;
    std::thread::spawn(move || {
        if waiting.recv_timeout(PATIENCE) == Err(RecvTimeoutError::Timeout) {
            hang_up(&watched);
        }
    });
    let reply = futures::executor::block_on(request);
    drop(answered);
    Ok(reply)
}

fn record(
    client: &Client,
    socket: &UnixStream,
    source: Option<CString>,
    fragment_size: u32,
    mut heard: impl FnMut(Block) + Send + 'static,
) -> Result<RecordStream, CoreError> {
    let mut params = RecordStreamParams {
        sample_spec: wanted(),
        channel_map: ChannelMap::mono(),
        ..Default::default()
    };
    params.flags.no_move = source.is_some();
    params.source_name = source;
    params.buffer_attr.fragment_size = fragment_size;
    params.flags.adjust_latency = true;
    let sink = move |bytes: &[u8]| heard(samples(bytes));
    let stream =
        within_patience(socket, client.create_record_stream(params, sink))?.map_err(unavailable)?;
    if *stream.sample_spec() != wanted() {
        return Err(CoreError::MicrophoneUnavailable);
    }
    Ok(stream)
}

fn sink_of(client: &Client, socket: &UnixStream) -> Result<SinkInfo, CoreError> {
    within_patience(socket, async {
        let server = client.server_info().await.map_err(unavailable)?;
        let name = server
            .default_sink_name
            .ok_or_else(|| unavailable("no default audio output"))?;
        client.sink_info_by_name(name).await.map_err(unavailable)
    })?
}

fn default_sink() -> Result<SinkInfo, CoreError> {
    let (client, socket) = connect()?;
    let sink = sink_of(&client, &socket);
    hang_up(&socket);
    sink
}

fn described(sink: &SinkInfo) -> Output {
    let port = sink.ports.get(sink.active_port).map(|port| port.port_type);
    let form = sink
        .props
        .get(Prop::DeviceFormFactor)
        .map(|value| value.strip_suffix(&[0]).unwrap_or(value));
    let worn = matches!(port, Some(PortType::Headphones | PortType::Headset))
        || matches!(form, Some(b"headphone" | b"headset"));
    Output {
        kind: if worn { Kind::Headset } else { Kind::Speakers },
        cancels: !worn && sink.monitor_source_name.is_some(),
        name: sink
            .description
            .as_ref()
            .unwrap_or(&sink.name)
            .to_string_lossy()
            .into_owned(),
    }
}

pub(crate) fn output() -> Output {
    default_sink().map_or_else(|_| Output::unknown(), |sink| described(&sink))
}

fn capture(client: Client, socket: UnixStream, blocks: Sender<Block>) -> Result<Guard, CoreError> {
    let microphone = record(&client, &socket, None, BLOCK_BYTES, move |block| {
        let _ = blocks.send(block);
    })
    .inspect_err(|_| hang_up(&socket))?;
    Ok(Box::new(Capture {
        socket,
        _microphone: microphone,
        played: None,
        _client: client,
    }))
}

fn cancelled_streams(
    client: &Client,
    socket: &UnixStream,
    blocks: Sender<Block>,
) -> Result<(RecordStream, Reference<RecordStream>), CoreError> {
    let monitor = sink_of(client, socket)?
        .monitor_source_name
        .ok_or_else(|| unavailable("the audio output cannot be listened to"))?;
    let sounds = cancel::start(blocks)?;
    let heard = sounds.clone();
    let microphone = record(client, socket, None, CANCELLED_BYTES, move |block| {
        let _ = heard.send(Sound::Microphone(block));
    })?;
    let played = sounds.clone();
    let stream = record(
        client,
        socket,
        Some(monitor),
        CANCELLED_BYTES,
        move |block| {
            let _ = played.send(Sound::Played(block));
        },
    )?;
    let reference = Reference {
        stream: Some(stream),
        sounds,
    };
    Ok((microphone, reference))
}

pub(crate) fn open(blocks: Sender<Block>) -> Result<Guard, CoreError> {
    let (client, socket) = connect()?;
    capture(client, socket, blocks)
}

pub(crate) fn open_cancelled(blocks: Sender<Block>) -> Result<Guard, CoreError> {
    let (client, socket) = connect()?;
    let (microphone, played) =
        cancelled_streams(&client, &socket, blocks).inspect_err(|_| hang_up(&socket))?;
    Ok(Box::new(Capture {
        socket,
        _microphone: microphone,
        played: Some(played),
        _client: client,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::Way;
    use pulseaudio::protocol::port_info::{PortAvailable, PortDirection, PortInfo};
    use pulseaudio::protocol::Props;
    use std::rc::Rc;

    fn sink(ports: &[PortType], active_port: usize, form: Option<&std::ffi::CStr>) -> SinkInfo {
        let mut props = Props::new();
        if let Some(form) = form {
            props.set(Prop::DeviceFormFactor, form);
        }
        SinkInfo {
            name: c"alsa_output.example".into(),
            description: Some(c"Example output".into()),
            props,
            ports: ports
                .iter()
                .map(|port_type| PortInfo {
                    name: c"port".into(),
                    port_type: *port_type,
                    description: None,
                    dir: PortDirection::Input,
                    priority: 0,
                    available: PortAvailable::Unknown,
                    availability_group: None,
                })
                .collect(),
            active_port,
            ..Default::default()
        }
    }

    #[test]
    fn a_wired_headset_is_told_by_its_active_port() {
        let jack = [PortType::Speaker, PortType::Headphones];
        assert_eq!(described(&sink(&jack, 1, None)).kind, Kind::Headset);
        assert_eq!(described(&sink(&jack, 0, None)).kind, Kind::Speakers);
    }

    #[test]
    fn a_usb_or_bluetooth_headset_is_told_by_its_port_or_its_shape() {
        let usb = sink(&[PortType::Analog], 0, Some(c"headset"));
        assert_eq!(described(&usb).kind, Kind::Headset);
        let bluetooth = sink(&[PortType::Headset], 0, None);
        assert_eq!(described(&bluetooth).kind, Kind::Headset);
        let older_server = sink(&[PortType::Unknown], 0, Some(c"headphone"));
        assert_eq!(described(&older_server).kind, Kind::Headset);
    }

    #[test]
    fn a_screen_a_bluetooth_speaker_and_a_sink_without_port_are_speakers() {
        let hdmi = sink(&[PortType::Hdmi], 0, None);
        let bluetooth = sink(&[PortType::Speaker], 0, Some(c"speaker"));
        let bare = sink(&[], 0, None);
        for speakers in [hdmi, bluetooth, bare] {
            assert_eq!(described(&speakers).kind, Kind::Speakers);
        }
    }

    #[test]
    fn speakers_with_a_monitor_are_cancelled_and_the_output_is_named() {
        let mut found = sink(&[PortType::Speaker], 0, None);
        assert_eq!(described(&found).name, "Example output");
        assert!(!described(&found).cancels);
        assert_eq!(described(&found).way(), None);
        found.monitor_source_name = Some(c"alsa_output.example.monitor".into());
        assert!(described(&found).cancels);
        assert_eq!(described(&found).way(), Some(Way::SPEAKERS));
        found.description = None;
        assert_eq!(described(&found).name, "alsa_output.example");
    }

    #[test]
    fn a_headset_needs_no_cancellation_even_with_a_monitor() {
        let mut worn = sink(&[PortType::Headset], 0, None);
        worn.monitor_source_name = Some(c"alsa_output.example.monitor".into());
        assert!(!described(&worn).cancels);
    }

    #[test]
    fn the_end_of_the_reading_closes_the_monitor_once_and_says_so() {
        let monitor = Rc::new(());
        let (sounds, told) = channel();
        let mut played = Reference {
            stream: Some(monitor.clone()),
            sounds,
        };
        played.close();
        played.close();
        assert_eq!(Rc::strong_count(&monitor), 1);
        assert!(matches!(told.try_recv(), Ok(Sound::ReadingOver)));
        assert!(told.try_recv().is_err());
    }
}
