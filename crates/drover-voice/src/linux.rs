use crate::microphone::{samples, Block, Guard, Held};
use crate::output::{Kind, Output};
use crate::wav::SAMPLE_RATE;
use drover_core::CoreError;
use pulseaudio::protocol::port_info::PortType;
use pulseaudio::protocol::{
    ChannelMap, Prop, RecordStreamParams, SampleFormat, SampleSpec, SinkInfo,
};
use pulseaudio::{Client, RecordStream};
use std::future::Future;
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

impl Held for Capture {}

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
    within_patience(socket, client.create_record_stream(params, sink))?.map_err(unavailable)
}

fn default_sink() -> Result<SinkInfo, CoreError> {
    let (client, socket) = connect()?;
    let asked = within_patience(&socket, async {
        let server = client.server_info().await.map_err(unavailable)?;
        let name = server
            .default_sink_name
            .ok_or_else(|| unavailable("no default audio output"))?;
        client.sink_info_by_name(name).await.map_err(unavailable)
    });
    hang_up(&socket);
    asked?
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
        cancels: false,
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

#[cfg(test)]
mod tests {
    use super::*;
    use pulseaudio::protocol::port_info::{PortAvailable, PortDirection, PortInfo};
    use pulseaudio::protocol::Props;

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
    fn linux_cancels_no_echo_and_names_the_output() {
        let mut found = sink(&[PortType::Speaker], 0, None);
        assert_eq!(described(&found).name, "Example output");
        assert_eq!(described(&found).way(), None);
        found.description = None;
        assert_eq!(described(&found).name, "alsa_output.example");
        assert!(!described(&found).cancels);
    }
}
