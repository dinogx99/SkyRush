//! The microphone: PCM16, 24 kHz, mono from the default input device (waveIn;
//! Windows converts from the device's own format). Open while the bar shows it
//! is, until the user closes it. Sentences are handed over in memory and never
//! written to disk; the rest is dropped as it comes.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveInAddBuffer,
    waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInUnprepareHeader,
};
use windows::Win32::Media::MMSYSERR_NOERROR;

use crate::overlay::ear::{self, Ear, Hearing};

const BUFFERS: usize = 8;

struct Device {
    handle: HWAVEIN,
    /// Boxed: Windows keeps pointers to the headers and their buffers.
    #[allow(clippy::vec_box)]
    buffers: Vec<Box<(WAVEHDR, [i16; ear::STEP])>>,
}

impl Device {
    fn open() -> Option<Device> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: ear::RATE,
            nAvgBytesPerSec: ear::RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle = HWAVEIN::default();
        // SAFETY: valid out handle and format. Every header and buffer stays
        // at its boxed address until Drop has reset and closed the device.
        unsafe {
            if waveInOpen(Some(&mut handle), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) != MMSYSERR_NOERROR {
                return None;
            }
            let mut d = Device {
                handle,
                buffers: Vec::new(),
            };
            for _ in 0..BUFFERS {
                let mut b = Box::new((WAVEHDR::default(), [0i16; ear::STEP]));
                b.0.lpData = windows::core::PSTR(b.1.as_mut_ptr() as *mut u8);
                b.0.dwBufferLength = (ear::STEP * 2) as u32;
                d.buffers.push(b);
                let h = &mut d.buffers.last_mut().unwrap().0 as *mut WAVEHDR;
                let size = size_of::<WAVEHDR>() as u32;
                if waveInPrepareHeader(handle, h, size) != MMSYSERR_NOERROR
                    || waveInAddBuffer(handle, h, size) != MMSYSERR_NOERROR
                {
                    return None;
                }
            }
            (waveInStart(handle) == MMSYSERR_NOERROR).then_some(d)
        }
    }

    /// The samples of buffer `i` once it is full, and hand it back to Windows.
    fn take(&mut self, i: usize) -> Option<Vec<i16>> {
        let b = &mut self.buffers[i];
        // SAFETY: Windows sets the flag when it is done with the buffer.
        // The header is a packed struct, so it is read whole.
        let header = unsafe { std::ptr::read_volatile(&b.0) };
        if header.dwFlags & WHDR_DONE == 0 {
            return None;
        }
        let n = (header.dwBytesRecorded as usize / 2).min(ear::STEP);
        let samples = b.1[..n].to_vec();
        b.0.dwFlags &= !WHDR_DONE;
        b.0.dwBytesRecorded = 0;
        // SAFETY: a prepared header of this device that Windows has returned.
        unsafe { waveInAddBuffer(self.handle, &mut b.0, size_of::<WAVEHDR>() as u32) };
        Some(samples)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: reset returns every buffer before they are freed.
        unsafe {
            waveInReset(self.handle);
            for b in &mut self.buffers {
                waveInUnprepareHeader(self.handle, &mut b.0, size_of::<WAVEHDR>() as u32);
            }
            waveInClose(self.handle);
        }
    }
}

fn bytes(pcm: &[i16]) -> Vec<u8> {
    pcm.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// What the microphone has to say, from the first word to the last.
pub enum Heard {
    /// The loudness now, 0 to 1.
    Level(f32),
    /// The user talks: a piece of it.
    Speech(Vec<u8>),
    /// The sentence is over.
    End,
    /// No device, no permission, or not one sound: told once each time.
    Unusable,
    /// It works again.
    Usable,
}

/// How often a piece of speech goes out, in steps (120 ms).
const PIECE: usize = 4;
/// How often the drawn level changes, in steps.
const LEVEL: u32 = 2;

/// Listen until `off` is set. A headset that is unplugged, muted or plugged
/// in again is followed: the microphone is opened again by itself.
pub fn listen(off: &Arc<AtomicBool>, mut tell: impl FnMut(Heard)) {
    let mut usable = true;
    let mut ear = Ear::default();
    while !off.load(Ordering::SeqCst) {
        if let Some(mut device) = Device::open() {
            hear(&mut |n| device.take(n % BUFFERS), off, &mut ear, &mut usable, &mut tell);
        }
        if off.load(Ordering::SeqCst) {
            return;
        }
        if std::mem::replace(&mut usable, false) {
            tell(Heard::Unusable);
        }
        std::thread::sleep(Duration::from_millis(1_200));
    }
}

/// `take(n)` gives step `n` once it is there. Until no more come or `off` is
/// set.
fn hear(
    take: &mut dyn FnMut(usize) -> Option<Vec<i16>>,
    off: &AtomicBool,
    ear: &mut Ear,
    usable: &mut bool,
    tell: &mut impl FnMut(Heard),
) {
    let (mut next, mut steps) = (0, 0u32);
    let mut last = Instant::now();
    let mut piece: Vec<i16> = Vec::new();
    while !off.load(Ordering::SeqCst) {
        let Some(samples) = take(next) else {
            if last.elapsed() > Duration::from_secs(3) {
                break; // the device stopped sending
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        last = Instant::now();
        next += 1;
        steps += 1;
        if steps % LEVEL == 0 {
            tell(Heard::Level(ear::level(ear::loudness(&samples))));
        }
        match ear.hear(&samples) {
            Hearing::Quiet => {}
            Hearing::Begins(before) => tell(Heard::Speech(bytes(&before))),
            Hearing::Talks => {
                piece.extend_from_slice(&samples);
                if piece.len() >= PIECE * ear::STEP {
                    tell(Heard::Speech(bytes(&std::mem::take(&mut piece))));
                }
            }
            Hearing::Ends => {
                piece.extend_from_slice(&samples);
                tell(Heard::Speech(bytes(&std::mem::take(&mut piece))));
                tell(Heard::End);
            }
        }
        if ear.dead() == *usable {
            *usable = !ear.dead();
            tell(if *usable { Heard::Usable } else { Heard::Unusable });
        }
    }
    if ear.speaking() {
        *ear = Ear::default();
        tell(Heard::End);
    }
}

/// Recordings instead of the microphone (`--wav`, for checking and timing the
/// whole path without a voice), one after another, as fast as they were
/// spoken: PCM16 mono, resampled to 24 kHz by the nearest sample.
pub fn replay(files: &[PathBuf], gap: f64, off: &Arc<AtomicBool>, mut tell: impl FnMut(Heard)) -> Result<(), String> {
    let mut pcm: Vec<i16> = Vec::new();
    // A quiet room: not one zero, which is a muted microphone.
    let quiet = |seconds: f64| (0..(seconds * ear::RATE as f64) as usize).map(|i| (i % 5) as i16 - 2);
    pcm.extend(quiet(1.0));
    for file in files {
        pcm.extend(samples(file)?);
        for _ in 0..gap.ceil() as usize {
            pcm.extend(quiet(1.0));
        }
    }
    let start = Instant::now();
    let mut take = |n: usize| {
        let due = Duration::from_millis(30 * (n as u64 + 1));
        (start.elapsed() >= due).then(|| pcm.chunks_exact(ear::STEP).nth(n).map(|s| s.to_vec()))?
    };
    hear(&mut take, off, &mut Ear::default(), &mut true, &mut tell);
    Ok(())
}

fn samples(path: &Path) -> Result<Vec<i16>, String> {
    let file = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let data = file.windows(4).position(|w| w == b"data").ok_or("not a WAV file")? + 8;
    let rate = file
        .get(24..28)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .filter(|r| *r > 0)
        .ok_or("not a WAV file")?;
    let pcm: Vec<i16> = file
        .get(data..)
        .unwrap_or_default()
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    Ok((0..pcm.len() as u64 * ear::RATE as u64 / rate as u64)
        .map(|i| pcm[(i * rate as u64 / ear::RATE as u64) as usize])
        .collect())
}
