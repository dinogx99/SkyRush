//! What is heard: the sound of the whole computer, the sound of one program,
//! and what plays in it. Two different things: who asks for a quieter video
//! does not want a quieter computer. Every number is read again after it was
//! set.

use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{Interface, PWSTR};

/// How loud something is to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    To(u8),
    Up,
    Down,
    Mute,
    Unmute,
}

impl Level {
    pub fn read(s: &str) -> Option<Level> {
        Some(match s.trim().trim_end_matches('%') {
            "up" => Level::Up,
            "down" => Level::Down,
            "mute" => Level::Mute,
            "unmute" => Level::Unmute,
            n => Level::To(n.parse::<u32>().ok()?.min(100) as u8),
        })
    }
    pub fn word(self) -> String {
        match self {
            Level::To(n) => n.to_string(),
            Level::Up => "up".into(),
            Level::Down => "down".into(),
            Level::Mute => "mute".into(),
            Level::Unmute => "unmute".into(),
        }
    }
    /// What it comes to from here: the number, and whether it is mute.
    pub fn from(self, now: u8, mute: bool) -> (u8, bool) {
        match self {
            Level::To(n) => (n, false),
            Level::Up => ((now + 10).min(100), false),
            Level::Down => (now.saturating_sub(10), mute),
            Level::Mute => (now, true),
            Level::Unmute => (now, false),
        }
    }
}

/// What a film or a song is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Play {
    Pause,
    Go,
    Next,
    Previous,
}

impl Play {
    pub const ALL: [(Play, &'static str); 4] = [(Play::Pause, "pause"), (Play::Go, "play"), (Play::Next, "play next"), (Play::Previous, "play previous")];
    pub fn word(self) -> &'static str {
        Play::ALL.iter().find(|p| p.0 == self).unwrap().1
    }
}

/// `of` is the path of a program; none: the whole computer.
pub trait Player: Send {
    /// 0 to 100, and whether it is mute. None: it makes no sound.
    fn level(&self, of: Option<&str>) -> Option<(u8, bool)>;
    fn set(&self, of: Option<&str>, to: u8, mute: bool) -> bool;
    /// The programs that are heard now.
    fn heard(&self) -> Vec<String>;
    /// Does something play in this program? None: Windows knows of nothing.
    fn plays(&self, of: &str) -> Option<bool>;
    /// True when it did what it was told.
    fn play(&self, of: &str, what: Play) -> bool;
}

/// Where nothing is heard: for trials.
pub struct Silence;
impl Player for Silence {
    fn level(&self, _: Option<&str>) -> Option<(u8, bool)> {
        None
    }
    fn set(&self, _: Option<&str>, _: u8, _: bool) -> bool {
        false
    }
    fn heard(&self) -> Vec<String> {
        Vec::new()
    }
    fn plays(&self, _: &str) -> Option<bool> {
        None
    }
    fn play(&self, _: &str, _: Play) -> bool {
        false
    }
}

/// The real one.
pub struct Speakers;

/// The name of a program without its folder and ending.
pub fn stem(exe: &str) -> String {
    let n = exe.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    n.strip_suffix(".exe").map(String::from).unwrap_or(n)
}

fn device() -> windows::core::Result<IMMDevice> {
    // SAFETY: plain calls of Windows' own sound service.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eMultimedia)
    }
}

fn path(pid: u32) -> Option<String> {
    // SAFETY: the buffer is as long as is told, the handle is given back.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 600], 600u32);
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok().map(|_| String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// Every program with a sound of its own: its path, whether it is heard now,
/// and its knob.
fn knobs() -> Vec<(String, bool, ISimpleAudioVolume)> {
    let all = || -> windows::core::Result<Vec<_>> {
        let mut out = Vec::new();
        // SAFETY: as above.
        unsafe {
            let m: IAudioSessionManager2 = device()?.Activate(CLSCTX_ALL, None)?;
            let list = m.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let Ok(one) = list.GetSession(i) else { continue };
                let Some(exe) = one.cast::<IAudioSessionControl2>().ok().and_then(|c| c.GetProcessId().ok()).filter(|p| *p != 0).and_then(path) else { continue };
                let now = one.GetState().is_ok_and(|s| s == AudioSessionStateActive);
                if let Ok(k) = one.cast::<ISimpleAudioVolume>() {
                    out.push((exe, now, k));
                }
            }
        }
        Ok(out)
    };
    all().unwrap_or_default()
}

fn computer() -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: as above.
    unsafe { device()?.Activate(CLSCTX_ALL, None) }
}

fn percent(v: f32) -> u8 {
    (v * 100.0).round().clamp(0.0, 100.0) as u8
}

/// The players that Windows knows, those of this program first.
fn players(of: &str) -> Vec<(bool, Session)> {
    let all = || -> windows::core::Result<Vec<Session>> { Ok(Manager::RequestAsync()?.join()?.GetSessions()?.into_iter().collect()) };
    let of = stem(of);
    let mut l: Vec<(bool, Session)> = all().unwrap_or_default().into_iter().map(|s| (!of.is_empty() && s.SourceAppUserModelId().is_ok_and(|n| n.to_string_lossy().to_lowercase().contains(&of)), s)).collect();
    l.sort_by_key(|s| !s.0);
    l
}

fn is(s: &Session, what: Status) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|n| n == what)
}

impl Player for Speakers {
    fn level(&self, of: Option<&str>) -> Option<(u8, bool)> {
        // SAFETY: as above.
        unsafe {
            match of {
                None => {
                    let c = computer().ok()?;
                    Some((percent(c.GetMasterVolumeLevelScalar().ok()?), c.GetMute().ok()?.as_bool()))
                }
                Some(exe) => {
                    let mut mine: Vec<_> = knobs().into_iter().filter(|k| k.0.eq_ignore_ascii_case(exe)).collect();
                    mine.sort_by_key(|k| !k.1);
                    let k = &mine.first()?.2;
                    Some((percent(k.GetMasterVolume().ok()?), k.GetMute().ok()?.as_bool()))
                }
            }
        }
    }

    fn set(&self, of: Option<&str>, to: u8, mute: bool) -> bool {
        let to_f = to as f32 / 100.0;
        // SAFETY: as above.
        let sent = unsafe {
            match of {
                None => computer().is_ok_and(|c| c.SetMasterVolumeLevelScalar(to_f, std::ptr::null()).is_ok() && c.SetMute(mute, std::ptr::null()).is_ok()),
                Some(exe) => {
                    let mine: Vec<_> = knobs().into_iter().filter(|k| k.0.eq_ignore_ascii_case(exe)).collect();
                    !mine.is_empty() && mine.iter().all(|k| k.2.SetMasterVolume(to_f, std::ptr::null()).is_ok() && k.2.SetMute(mute, std::ptr::null()).is_ok())
                }
            }
        };
        sent && self.level(of).is_some_and(|(n, m)| n.abs_diff(to) <= 1 && m == mute)
    }

    fn heard(&self) -> Vec<String> {
        let mut l: Vec<String> = knobs().into_iter().filter(|k| k.1).map(|k| k.0).collect();
        l.dedup();
        l
    }

    fn plays(&self, of: &str) -> Option<bool> {
        let all = players(of);
        let own = all.iter().any(|p| p.0);
        let mut l = all.iter().filter(|p| p.0 || !own).map(|p| is(&p.1, Status::Playing)).peekable();
        l.peek()?;
        Some(l.any(|p| p))
    }

    fn play(&self, of: &str, what: Play) -> bool {
        let all = players(of);
        let (from, to) = match what {
            Play::Go => (Status::Paused, Status::Playing),
            _ => (Status::Playing, Status::Paused),
        };
        // The one it can be said to; the next song also of one that rests.
        let Some((_, s)) = all.iter().find(|p| is(&p.1, from)).or_else(|| if matches!(what, Play::Next | Play::Previous) { all.first() } else { None }) else { return false };
        let asked = match what {
            Play::Pause => s.TryPauseAsync(),
            Play::Go => s.TryPlayAsync(),
            Play::Next => s.TrySkipNextAsync(),
            Play::Previous => s.TrySkipPreviousAsync(),
        };
        if !asked.and_then(|a| a.join()).unwrap_or(false) {
            return false;
        }
        let began = Instant::now();
        while matches!(what, Play::Pause | Play::Go) && !is(s, to) {
            if began.elapsed() > Duration::from_millis(1200) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_exact_and_a_word_is_a_step() {
        assert_eq!(Level::read("5%"), Some(Level::To(5)));
        assert_eq!(Level::read("250"), Some(Level::To(100)));
        assert_eq!(Level::read("loud"), None);
        assert_eq!((Level::Up.from(95, true), Level::Down.from(4, false), Level::Mute.from(30, false), Level::To(5).from(80, true)), ((100, false), (0, false), (30, true), (5, false)));
        assert!(["up", "down", "mute", "unmute", "40"].iter().all(|w| Level::read(w).unwrap().word() == *w));
        assert_eq!(stem(r"C:\a\Chrome.exe"), "chrome");
    }

    /// Nothing is changed: every knob is set to where it stands.
    #[test]
    fn the_real_sound_is_read_and_stays_as_it_is() {
        let s = Speakers;
        if let Some((n, m)) = s.level(None) {
            assert!(n <= 100 && s.level(None) == Some((n, m)));
        }
        for exe in s.heard() {
            assert!(s.level(Some(&exe)).is_some(), "{exe}");
        }
        assert_eq!(s.level(Some(r"C:\no\such.exe")), None);
        assert!(!s.set(Some(r"C:\no\such.exe"), 5, false));
    }
}
