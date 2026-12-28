//! Listens to what the PC is playing, for the equalizer. This is the sound on
//! its way to the speakers, never the microphone, and nothing is kept.
//!
//! An open recording can keep a PC from going to sleep, so there is one only while
//! something can be heard and the widget can be seen.

use super::{Courier, Update};
use nthing::spectrum::{Analyzer, Encoding, FLAT, mix};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::core::Result;

/// Time between two pictures: about 30 per second.
const FRAME: Duration = Duration::from_millis(33);
/// How often to check for sound while resting.
const REST: Duration = Duration::from_millis(400);
/// The same where the only way to check is to listen for a moment.
const LONG_REST: Duration = Duration::from_secs(6);
/// Rest after this much silence.
const SILENCE: Duration = Duration::from_secs(3);
/// How often to check whether the user switched to other speakers.
const CHECK_SPEAKERS: Duration = Duration::from_secs(1);
/// Below this, as a share of full volume, it counts as silence.
const AUDIBLE: f32 = 0.0005;

/// Send `true` while the equalizer can be seen, otherwise `false`.
pub fn start(courier: Courier) -> Sender<bool> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        if let Ok(devices) = devices {
            Listener { devices, courier, inbox: receiver, wanted: false, rest: REST }.run();
        }
    });
    sender
}

struct Listener {
    devices: IMMDeviceEnumerator,
    courier: Courier,
    inbox: Receiver<bool>,
    wanted: bool,
    rest: Duration,
}

impl Listener {
    fn run(mut self) {
        loop {
            // Not needed: sleep until told otherwise.
            let message = if self.wanted {
                self.inbox.recv_timeout(self.rest)
            } else {
                self.inbox.recv().map_err(RecvTimeoutError::from)
            };
            match message {
                Ok(wanted) => self.wanted = wanted,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.wanted && self.is_playing() {
                // An error means the speakers were unplugged or are busy; try again later.
                let _ = self.listen();
                self.courier.send(Update::Bars(None));
            }
        }
    }

    fn speakers(&self) -> Result<IMMDevice> {
        unsafe { self.devices.GetDefaultAudioEndpoint(eRender, eConsole) }
    }

    /// Asks for the current volume level, without recording anything.
    fn is_playing(&mut self) -> bool {
        let Ok(speakers) = self.speakers() else { return false };
        let level = unsafe {
            speakers.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).and_then(|meter| meter.GetPeakValue())
        };
        self.rest = if level.is_ok() { REST } else { LONG_REST };
        level.map_or(true, |level| level > AUDIBLE)
    }

    /// Sends bars until there is silence, or nobody is looking.
    fn listen(&mut self) -> Result<()> {
        let speakers = self.speakers()?;
        let recording = Recording::start(&speakers)?;
        let mut analyzer = Analyzer::new(recording.rate);
        let mut shown = FLAT;
        let mut last_frame = Instant::now();
        let mut last_sound = Instant::now();
        let mut last_check = Instant::now();
        while last_sound.elapsed() < SILENCE {
            std::thread::sleep(FRAME);
            if let Some(wanted) = self.inbox.try_iter().last() {
                self.wanted = wanted;
            }
            if !self.wanted {
                break;
            }
            let passed = last_frame.elapsed().as_secs_f32();
            last_frame = Instant::now();

            let mut received = false;
            let mut loudest = 0f32;
            recording.read(|sample| {
                received = true;
                loudest = loudest.max(sample.abs());
                analyzer.push(sample);
            })?;
            if !received {
                // When nothing plays, Windows sends nothing rather than silence.
                (0..(passed.min(1.0) * recording.rate as f32) as usize).for_each(|_| analyzer.push(0.0));
            }
            if loudest > AUDIBLE {
                last_sound = Instant::now();
            }
            let bars = analyzer.frame(passed);
            if bars != shown {
                shown = bars;
                self.courier.send(Update::Bars(Some(bars)));
            }
            if last_check.elapsed() > CHECK_SPEAKERS {
                last_check = Instant::now();
                if id(&self.speakers()?)? != id(&speakers)? {
                    break; // headphones, for example: start again with those
                }
            }
        }
        Ok(())
    }
}

fn id(device: &IMMDevice) -> Result<String> {
    unsafe {
        let id = device.GetId()?;
        let text = id.to_hstring().to_string_lossy();
        CoTaskMemFree(Some(id.as_ptr().cast()));
        Ok(text)
    }
}

/// A recording of the sound sent to a pair of speakers.
struct Recording {
    client: IAudioClient,
    packets: IAudioCaptureClient,
    rate: u32,
    channels: usize,
    encoding: Encoding,
    /// Bytes for one sample of every channel.
    frame_size: usize,
}

impl Recording {
    fn start(speakers: &IMMDevice) -> Result<Recording> {
        unsafe {
            let client: IAudioClient = speakers.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let details = read_format(format);
            // Room for 200 ms, in steps of 100 ns: plenty for a late frame.
            let opened =
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None);
            CoTaskMemFree(Some(format.cast_const().cast()));
            opened?;
            let (rate, channels, frame_size, encoding) =
                details.ok_or(windows::core::Error::from(AUDCLNT_E_UNSUPPORTED_FORMAT))?;
            let packets = client.GetService()?;
            client.Start()?;
            Ok(Recording { client, packets, rate, channels, encoding, frame_size })
        }
    }

    /// Passes on everything heard since the last call, mixed to one channel.
    fn read(&self, mut each: impl FnMut(f32)) -> Result<()> {
        unsafe {
            while self.packets.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.packets.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    (0..frames).for_each(|_| each(0.0));
                } else {
                    // SAFETY: Windows guarantees this many frames until `ReleaseBuffer`.
                    let bytes = std::slice::from_raw_parts(data, frames as usize * self.frame_size);
                    mix(bytes, self.encoding, self.channels).for_each(&mut each);
                }
                self.packets.ReleaseBuffer(frames)?;
            }
            Ok(())
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

/// Sample rate, channels, frame size and encoding. `None` for unknown encodings.
///
/// # Safety
/// `format` must come from `GetMixFormat`, so it is complete.
unsafe fn read_format(format: *const WAVEFORMATEX) -> Option<(u32, usize, usize, Encoding)> {
    const PCM: u32 = 1;
    const FLOAT: u32 = 3;
    const EXTENSIBLE: u32 = 0xFFFE;
    let f = unsafe { format.read_unaligned() };
    let mut kind = f.wFormatTag as u32;
    if kind == EXTENSIBLE {
        // The real encoding is the first number of a longer id.
        kind = unsafe { format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned() }.SubFormat.data1;
    }
    let encoding = match (kind, f.wBitsPerSample) {
        (FLOAT, 32) => Encoding::Float32,
        (PCM, 16) => Encoding::Int16,
        (PCM, 32) => Encoding::Int32,
        _ => return None,
    };
    Some((f.nSamplesPerSec, f.nChannels as usize, f.nBlockAlign as usize, encoding))
}
