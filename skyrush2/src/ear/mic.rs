//! The microphone Windows uses for speech, as 16 kHz pieces of 30 ms.

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ};
use windows::core::{GUID, HSTRING};

use super::Source;
use super::voice::{RATE, STEP};

struct Open {
    client: IAudioClient2,
    capture: IAudioCaptureClient,
    id: String,
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the client is live until here.
        let _ = unsafe { self.client.Stop() };
    }
}

/// Opened where it is read, and again when another one is plugged in.
#[derive(Default)]
pub struct Mic {
    open: Option<Open>,
    held: Vec<i16>,
    looked: Option<Instant>,
}

// SAFETY: made and used in the multithreaded apartment.
unsafe impl Send for Mic {}

fn standard() -> windows::core::Result<(IMMDevice, String)> {
    // SAFETY: the name of the device is copied before it is freed.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let d = all.GetDefaultAudioEndpoint(eCapture, eConsole)?;
        let p = d.GetId()?;
        let id = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast()));
        Ok((d, id))
    }
}

/// The one the owner chose, as long as it is plugged in; else the one
/// Windows uses.
fn wanted() -> windows::core::Result<(IMMDevice, String)> {
    let id = crate::settings::now().microphone.0;
    if id.is_empty() {
        return standard();
    }
    // SAFETY: plain questions about a device by its name.
    let there = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDevice(&HSTRING::from(id.as_str())).ok().filter(|d| d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE))
    };
    there.map_or_else(standard, |d| Ok((d, id)))
}

/// Id and name of every microphone that is plugged in.
pub fn all() -> Vec<(String, String)> {
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    // SAFETY: what Windows gives is copied before it is freed.
    let list = || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let all = all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut found = Vec::new();
        for i in 0..all.GetCount()? {
            let d = all.Item(i)?;
            let p = d.GetId()?;
            let id = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0.cast()));
            let name = d.OpenPropertyStore(STGM_READ)?.GetValue(&NAME)?.to_string();
            found.push((id, name));
        }
        windows::core::Result::Ok(found)
    };
    list().unwrap_or_default()
}

fn open() -> windows::core::Result<Open> {
    let (d, id) = wanted()?;
    let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    let speech = AudioClientProperties { cbSize: size_of::<AudioClientProperties>() as u32, bIsOffload: false.into(), eCategory: AudioCategory_Speech, Options: AUDCLNT_STREAMOPTIONS_NONE };
    // SAFETY: whole structures of the size that is told.
    unsafe {
        let client: IAudioClient2 = d.Activate(CLSCTX_ALL, None)?;
        // Windows then takes the sound of the loudspeakers out of it.
        let _ = client.SetClientProperties(&speech);
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 5_000_000, 0, &format, None)?;
        let capture = client.GetService()?;
        client.Start()?;
        Ok(Open { client, capture, id })
    }
}

impl Mic {
    fn fill(&mut self) -> windows::core::Result<()> {
        let Some(o) = &self.open else { return Ok(()) };
        // SAFETY: what GetBuffer gives is read before it is given back.
        unsafe {
            while o.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                o.capture.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    self.held.resize(self.held.len() + n as usize, 0);
                } else {
                    self.held.extend_from_slice(std::slice::from_raw_parts(data.cast::<i16>(), n as usize));
                }
                o.capture.ReleaseBuffer(n)?;
            }
        }
        Ok(())
    }
}

impl Source for Mic {
    fn next(&mut self) -> Result<Option<Vec<i16>>, String> {
        let began = Instant::now();
        loop {
            if self.held.len() >= STEP {
                return Ok(Some(self.held.drain(..STEP).collect()));
            }
            if self.open.is_none() {
                match open() {
                    Ok(o) => self.open = Some(o),
                    // It may be plugged in later; the caller goes on asking.
                    Err(e) if began.elapsed() > Duration::from_secs(6) => return Err(format!("no microphone: {}", e.message())),
                    Err(_) => std::thread::sleep(Duration::from_millis(500)),
                }
                continue;
            }
            if self.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
                self.looked = Some(Instant::now());
                if wanted().map(|d| d.1).ok() != self.open.as_ref().map(|o| o.id.clone()) {
                    self.open = None;
                    continue;
                }
            }
            if self.fill().is_err() {
                self.open = None;
                continue;
            }
            if self.held.len() < STEP {
                std::thread::sleep(Duration::from_millis(8));
                if began.elapsed() > Duration::from_secs(3) {
                    self.open = None; // a device that gives nothing at all
                    if began.elapsed() > Duration::from_secs(9) {
                        return Err("the microphone gives no sound".into());
                    }
                }
            }
        }
    }
}
