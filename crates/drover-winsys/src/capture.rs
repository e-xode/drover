use std::cell::UnsafeCell;
use std::io;
use std::mem::{size_of, ManuallyDrop};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{sync_channel, SendError, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::{Interface, GUID};
use windows::Win32::Foundation::{E_INVALIDARG, PROPERTYKEY};
use windows::Win32::Media::Audio::{WAVEFORMATEX, WAVE_FORMAT_PCM};
use windows::Win32::Media::DxMediaObjects::{
    IMediaBuffer, IMediaBuffer_Impl, IMediaObject, DMO_MEDIA_TYPE, DMO_OUTPUT_DATA_BUFFER,
    DMO_OUTPUT_DATA_BUFFERF_INCOMPLETE,
};
use windows::Win32::Media::MediaFoundation::{
    CWMAudioAEC, FORMAT_WaveFormatEx, MEDIATYPE_Audio, MEDIASUBTYPE_PCM,
};
use windows::Win32::System::Com::StructuredStorage::{PID_FIRST_USABLE, PROPVARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows_core::{implement, ComObject};

const ECHO_PROPERTIES: GUID = GUID::from_u128(0x6f52c567_0360_4bd2_9617_ccbf1421c939);
const SYSTEM_MODE: PROPERTYKEY = PROPERTYKEY {
    fmtid: ECHO_PROPERTIES,
    pid: PID_FIRST_USABLE,
};
const SINGLE_CHANNEL_AEC: i32 = 0;
const RATE: u32 = 16_000;
const SAMPLE_BYTES: u16 = 2;
const BUFFER_SAMPLES: usize = RATE as usize;
const BUFFER_BYTES: usize = BUFFER_SAMPLES * SAMPLE_BYTES as usize;
const PERIOD: Duration = Duration::from_millis(10);
const PATIENCE: Duration = Duration::from_secs(5);

#[implement(IMediaBuffer)]
struct Buffer {
    data: UnsafeCell<[i16; BUFFER_SAMPLES]>,
    length: AtomicU32,
}

impl Buffer {
    fn empty() -> Self {
        Self {
            data: UnsafeCell::new([0; BUFFER_SAMPLES]),
            length: AtomicU32::new(0),
        }
    }

    fn samples(&self) -> Vec<i16> {
        let length = self.length.load(Ordering::SeqCst) as usize;
        let data = unsafe { &*self.data.get() };
        data[..length / usize::from(SAMPLE_BYTES)].to_vec()
    }
}

impl IMediaBuffer_Impl for Buffer_Impl {
    fn SetLength(&self, length: u32) -> windows::core::Result<()> {
        if length as usize > BUFFER_BYTES {
            return Err(E_INVALIDARG.into());
        }
        self.length.store(length, Ordering::SeqCst);
        Ok(())
    }

    fn GetMaxLength(&self) -> windows::core::Result<u32> {
        Ok(BUFFER_BYTES as u32)
    }

    fn GetBufferAndLength(
        &self,
        buffer: *mut *mut u8,
        length: *mut u32,
    ) -> windows::core::Result<()> {
        if !buffer.is_null() {
            unsafe { buffer.write(self.data.get().cast()) };
        }
        if !length.is_null() {
            unsafe { length.write(self.length.load(Ordering::SeqCst)) };
        }
        Ok(())
    }
}

struct Apartment;

impl Apartment {
    fn enter() -> io::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn speech_format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * u32::from(SAMPLE_BYTES),
        nBlockAlign: SAMPLE_BYTES,
        wBitsPerSample: SAMPLE_BYTES * 8,
        cbSize: 0,
    }
}

fn configured() -> io::Result<IMediaObject> {
    let canceller: IMediaObject =
        unsafe { CoCreateInstance(&CWMAudioAEC, None, CLSCTX_INPROC_SERVER) }?;
    let properties: IPropertyStore = canceller.cast()?;
    unsafe { properties.SetValue(&SYSTEM_MODE, &PROPVARIANT::from(SINGLE_CHANNEL_AEC)) }?;
    let mut format = speech_format();
    let wanted = DMO_MEDIA_TYPE {
        majortype: MEDIATYPE_Audio,
        subtype: MEDIASUBTYPE_PCM,
        bFixedSizeSamples: true.into(),
        bTemporalCompression: false.into(),
        lSampleSize: 0,
        formattype: FORMAT_WaveFormatEx,
        pUnk: ManuallyDrop::new(None),
        cbFormat: size_of::<WAVEFORMATEX>() as u32,
        pbFormat: (&raw mut format).cast(),
    };
    unsafe { canceller.SetOutputType(0, Some(&wanted), 0) }?;
    Ok(canceller)
}

struct Canceller {
    object: IMediaObject,
    held: ComObject<Buffer>,
    buffer: IMediaBuffer,
}

impl Canceller {
    fn start() -> io::Result<Self> {
        let object = configured()?;
        unsafe { object.AllocateStreamingResources() }?;
        let held = ComObject::new(Buffer::empty());
        let buffer = held.to_interface();
        Ok(Self {
            object,
            held,
            buffer,
        })
    }

    fn drain(&self, over: &AtomicBool, sink: &mut impl FnMut(&[i16])) -> io::Result<()> {
        while !over.load(Ordering::SeqCst) {
            self.held.length.store(0, Ordering::SeqCst);
            let mut output = [DMO_OUTPUT_DATA_BUFFER {
                pBuffer: ManuallyDrop::new(Some(self.buffer.clone())),
                ..Default::default()
            }];
            let mut status = 0;
            let processed = unsafe { self.object.ProcessOutput(0, &mut output, &mut status) };
            unsafe { ManuallyDrop::drop(&mut output[0].pBuffer) };
            processed?;
            let samples = self.held.samples();
            if !samples.is_empty() {
                sink(&samples);
            }
            if output[0].dwStatus & DMO_OUTPUT_DATA_BUFFERF_INCOMPLETE.0 as u32 == 0 {
                break;
            }
        }
        Ok(())
    }
}

impl Drop for Canceller {
    fn drop(&mut self) {
        if let Err(err) = unsafe { self.object.FreeStreamingResources() } {
            eprintln!("{err}");
        }
    }
}

fn run(mut sink: impl FnMut(&[i16]), over: &AtomicBool, ready: SyncSender<io::Result<()>>) {
    let started = Apartment::enter()
        .and_then(|apartment| Canceller::start().map(|canceller| (apartment, canceller)));
    let (_apartment, canceller) = match started {
        Ok(started) => started,
        Err(err) => {
            if let Err(SendError(Err(err))) = ready.send(Err(err)) {
                eprintln!("{err}");
            }
            return;
        }
    };
    if let Err(err) = ready.send(Ok(())) {
        eprintln!("{err}");
        return;
    }
    drop(ready);
    while !over.load(Ordering::SeqCst) {
        if let Err(err) = canceller.drain(over, &mut sink) {
            eprintln!("{err}");
            return;
        }
        std::thread::sleep(PERIOD);
    }
}

pub struct Capture {
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        if self
            .thread
            .take()
            .is_some_and(|thread| thread.join().is_err())
        {
            eprintln!("the echo cancelled capture stopped on a panic");
        }
    }
}

pub fn capture(sink: impl FnMut(&[i16]) + Send + 'static) -> io::Result<Capture> {
    let over = Arc::new(AtomicBool::new(false));
    let (ready, started) = sync_channel(1);
    let asked = over.clone();
    let thread = std::thread::Builder::new()
        .name("echo-cancelled-capture".to_string())
        .spawn(move || run(sink, &asked, ready))?;
    match started.recv_timeout(PATIENCE) {
        Ok(Ok(())) => Ok(Capture {
            over,
            thread: Some(thread),
        }),
        Ok(Err(err)) => Err(err),
        Err(err) => {
            over.store(true, Ordering::SeqCst);
            Err(io::Error::other(err))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_echo_canceller_of_the_system_takes_the_settings() -> io::Result<()> {
        let _apartment = Apartment::enter()?;
        configured().map(drop)
    }
}
