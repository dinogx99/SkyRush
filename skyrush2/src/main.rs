#![windows_subsystem = "windows"]
//! SkyRush 2 with the real screen, programs and microphone.

use skyrush2::app::{Parts, run};
use skyrush2::ear::mic::Mic;
use skyrush2::face::window;
use skyrush2::hand::{open::Shell, own::Own, sound::Speakers};
use skyrush2::mind::engine::home;

use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

/// The first SkyRush hears its name too, and needs the same graphics card.
fn first_runs() -> bool {
    // SAFETY: a list of the programs that run; the structure tells its size.
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(all, &mut p).is_ok();
        while more && !found {
            let end = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            found = String::from_utf16_lossy(&p.szExeFile[..end]).eq_ignore_ascii_case("SkyRush.exe");
            more = Process32NextW(all, &mut p).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(all);
        found
    }
}

fn tell(text: &str) {
    // SAFETY: strings that end.
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("SkyRush 2"), MB_OK | MB_ICONINFORMATION) };
}

fn main() {
    // SAFETY: before any window is made.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if window::call() {
        return;
    }
    if first_runs() {
        return tell("The first SkyRush is still running. Close it (icon beside the clock), then start SkyRush 2.\n\nسكاي راش الأول ما زال يعمل. أغلقه من الأيقونة بجانب الساعة ثم شغّل SkyRush 2.");
    }
    let parts = Parts { body: Box::<Own>::default(), sound: Box::new(Speakers), opener: Box::<Shell>::default(), source: Box::new(|| Box::<Mic>::default()), home: home(), data: home().join(".skyrush2"), esc: true, seen: None, told: None };
    if let Err(e) = run(parts) {
        tell(&e);
    }
}
