use crate::microphone::{Block, Guard, Held};
use crate::output::{Kind, Output};
use crate::resample::Resampler;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceType, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use drover_core::CoreError;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};

type Line = Arc<Mutex<Option<Sender<Block>>>>;

fn unavailable(err: cpal::Error) -> CoreError {
    eprintln!("{err}");
    CoreError::MicrophoneUnavailable
}

fn record<T>(
    device: &cpal::Device,
    config: StreamConfig,
    line: Line,
) -> Result<cpal::Stream, CoreError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let mut resampler = Resampler::new(config.sample_rate);
    let channels = usize::from(config.channels.max(1));
    let heard = line.clone();
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data, _| {
                let mono: Vec<f32> = data
                    .chunks_exact(channels)
                    .map(|frame| {
                        let sum: f32 = frame.iter().map(|sample| sample.to_sample::<f32>()).sum();
                        sum / channels as f32
                    })
                    .collect();
                let block = resampler.push(&mono);
                let sender = heard.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(sender) = sender.as_ref().filter(|_| !block.is_empty()) {
                    let _ = sender.send(block);
                }
            },
            move |err| {
                let harmless = matches!(
                    err.kind(),
                    ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
                );
                if !harmless {
                    eprintln!("{err}");
                    line.lock().unwrap_or_else(PoisonError::into_inner).take();
                }
            },
            None,
        )
        .map_err(unavailable)
}

impl Held for cpal::Stream {}

pub(crate) fn open(blocks: Sender<Block>) -> Result<Guard, CoreError> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(CoreError::MicrophoneUnavailable)?;
    let supported = device.default_input_config().map_err(unavailable)?;
    let config = supported.config();
    let line: Line = Arc::new(Mutex::new(Some(blocks)));
    let stream = match supported.sample_format() {
        SampleFormat::F32 => record::<f32>(&device, config, line),
        SampleFormat::I16 => record::<i16>(&device, config, line),
        SampleFormat::I32 => record::<i32>(&device, config, line),
        SampleFormat::U16 => record::<u16>(&device, config, line),
        _ => Err(CoreError::MicrophoneUnavailable),
    }?;
    stream.play().map_err(unavailable)?;
    Ok(Box::new(stream))
}

struct Cancelled {
    _capture: drover_winsys::Capture,
    _silence: cpal::Stream,
}

impl Held for Cancelled {}

fn harmless(err: &cpal::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
    )
}

fn silent<T: SizedSample>(
    device: &cpal::Device,
    config: StreamConfig,
) -> Result<cpal::Stream, CoreError> {
    device
        .build_output_stream::<T, _, _>(
            config,
            |data, _| data.fill(<T as Sample>::EQUILIBRIUM),
            |err| {
                if !harmless(&err) {
                    eprintln!("{err}");
                }
            },
            None,
        )
        .map_err(unavailable)
}

fn play_silence() -> Result<cpal::Stream, CoreError> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or(CoreError::MicrophoneUnavailable)?;
    let supported = device.default_output_config().map_err(unavailable)?;
    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => silent::<f32>(&device, config),
        SampleFormat::I16 => silent::<i16>(&device, config),
        SampleFormat::I32 => silent::<i32>(&device, config),
        SampleFormat::U16 => silent::<u16>(&device, config),
        _ => Err(CoreError::MicrophoneUnavailable),
    }?;
    stream.play().map_err(unavailable)?;
    Ok(stream)
}

pub(crate) fn open_cancelled(blocks: Sender<Block>) -> Result<Guard, CoreError> {
    let silence = play_silence()?;
    let capture = drover_winsys::capture(move |block| {
        let _ = blocks.send(block.to_vec());
    })
    .map_err(|err| {
        eprintln!("{err}");
        CoreError::MicrophoneUnavailable
    })?;
    Ok(Box::new(Cancelled {
        _capture: capture,
        _silence: silence,
    }))
}

pub(crate) fn output() -> Output {
    let Some(device) = cpal::default_host().default_output_device() else {
        return Output::unknown();
    };
    match device.description() {
        Ok(description) => Output {
            kind: match description.device_type() {
                DeviceType::Headphones | DeviceType::Headset => Kind::Headset,
                _ => Kind::Speakers,
            },
            cancels: true,
            name: description.name().to_string(),
        },
        Err(err) => {
            eprintln!("{err}");
            Output::unknown()
        }
    }
}
