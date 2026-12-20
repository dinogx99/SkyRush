//! `open "Name"`: an app from Windows' own list of installed apps
//! (shell:AppsFolder, what the Start menu shows), one of the user's folders,
//! or a web page; `open "close window Name"` and the like act on an open
//! window. Which one is meant is decided in `overlay::names`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use skyrush_client_core::backend::{Opened, WINDOW};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible, PostMessageW, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOWNORMAL, ShowWindowAsync, WM_CLOSE,
};
use windows::core::{BOOL, HSTRING, w};

use crate::overlay::names::{self, Arrange};
use crate::win::{hands, probe};
use crate::winlist;

/// How long a new window may take to come to the front.
const SHOW_WAIT: Duration = Duration::from_millis(6_000);

struct App {
    name: String,
    /// The application id Windows starts it by.
    id: String,
}

fn text(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the string is allocated by the shell, copied, then freed once.
    unsafe {
        let p = item.GetDisplayName(kind).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn installed() -> Result<Vec<App>, String> {
    let fail = |e: windows::core::Error| format!("bad_command: cannot read the list of apps: {e}");
    // SAFETY: plain COM calls on this apartment; out pointers are valid.
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None).map_err(fail)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems).map_err(fail)?;
        let mut apps = Vec::new();
        loop {
            let mut next = [None];
            let mut got = 0;
            if items.Next(&mut next, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(item) = &next[0] else { break };
            if let (Some(name), Some(id)) = (text(item, SIGDN_NORMALDISPLAY), text(item, SIGDN_PARENTRELATIVEPARSING)) {
                apps.push(App { name, id });
            }
        }
        Ok(apps)
    }
}

fn launch(target: &str) -> Result<(), String> {
    launch_with(target, "")
}

/// `argument`: only ever a web address checked by `names::link`, which holds
/// no space and no quote and starts with http.
fn launch_with(target: &str, argument: &str) -> Result<(), String> {
    // SAFETY: the strings live for the call.
    let code = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            &HSTRING::from(argument),
            None,
            SW_SHOWNORMAL,
        )
    };
    if code.0 as usize > 32 {
        Ok(())
    } else {
        Err(format!(
            "open_failed: Windows could not open it (code {})",
            code.0 as usize
        ))
    }
}

/// Visible windows with a title.
fn windows_now() -> Vec<isize> {
    unsafe extern "system" fn add(h: HWND, out: LPARAM) -> BOOL {
        // SAFETY: lparam is the Vec passed below; plain queries on h.
        unsafe {
            let mut title = [0u16; 4];
            if IsWindowVisible(h).as_bool() && GetWindowTextW(h, &mut title) > 0 {
                (*(out.0 as *mut Vec<isize>)).push(h.0 as isize);
            }
        }
        BOOL(1)
    }
    let mut out: Vec<isize> = Vec::new();
    // SAFETY: the callback only pushes into `out`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// What the app list was, and when it was read: reading it takes a third of
/// a second, so it is ready before the first request.
static APPS: Mutex<Option<(Instant, Arc<Vec<App>>)>> = Mutex::new(None);
/// After this the list is read again in the background.
const FRESH: Duration = Duration::from_secs(120);

fn read_apps() -> Result<Arc<Vec<App>>, String> {
    let apps = Arc::new(installed()?);
    if let Ok(mut kept) = APPS.lock() {
        *kept = Some((Instant::now(), apps.clone()));
    }
    Ok(apps)
}

/// Read the list of apps now, on a thread of its own.
pub fn prepare() {
    std::thread::spawn(|| with_shell(|| drop(read_apps())));
}

/// The installed app `name` means: from the kept list, or from a new one when
/// it is not there (the app may have been installed a moment ago).
fn find_app(name: &str) -> Result<(String, String), String> {
    let pick = |apps: &[App]| {
        let names: Vec<String> = apps.iter().map(|a| a.name.clone()).collect();
        names::best(name, &names).map(|i| (apps[i].name.clone(), apps[i].id.clone()))
    };
    let kept = APPS.lock().ok().and_then(|k| k.clone());
    if let Some((at, apps)) = kept
        && let Some(found) = pick(&apps)
    {
        if at.elapsed() > FRESH {
            prepare();
        }
        return Ok(found);
    }
    pick(&read_apps()?).ok_or_else(|| NOT_FOUND.to_string())
}

const NOT_FOUND: &str = "open_not_found: no installed app has that name";

/// The user's windows, topmost first, with what they are called by.
fn open_windows() -> Vec<(HWND, names::Open)> {
    let own = std::process::id();
    (probe::raw_windows().into_iter())
        .filter(|w| w.visible && !w.cloaked && !w.tool && w.pid != own && !winlist::is_shell_window(&w.class))
        .filter_map(|w| {
            let title = probe::title(w.hwnd);
            let image = probe::image_path(w.pid).unwrap_or_default();
            let exe = image.rsplit('\\').next().unwrap_or_default().to_string();
            (!title.is_empty()).then(|| (probe::hwnd(w.hwnd), names::Open { exe, title }))
        })
        .collect()
}

/// The windows the user has open, topmost first, as the brain is told.
pub fn open_list() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, w) in open_windows() {
        let name = names::shown(&w);
        if !out.contains(&name) && out.len() < 12 {
            out.push(name);
        }
    }
    out
}

/// The sound's level, 0 to 100; it is heard again if it was muted.
fn set_volume(percent: u32) -> Result<(), String> {
    let fail = |e: windows::core::Error| format!("open_failed: the sound did not change: {e}");
    // SAFETY: plain COM calls on this thread's apartment.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(fail)?;
        let speakers = all.GetDefaultAudioEndpoint(eRender, eMultimedia).map_err(fail)?;
        let level: IAudioEndpointVolume = speakers.Activate(CLSCTX_ALL, None).map_err(fail)?;
        level
            .SetMasterVolumeLevelScalar(percent as f32 / 100.0, std::ptr::null())
            .map_err(fail)?;
        level.SetMute(percent == 0, std::ptr::null()).map_err(fail)
    }
}

/// Close, minimize, maximize or restore a window, as its own title bar
/// buttons do: an app with unsaved work still asks.
fn arrange(what: Arrange, name: Option<&str>) -> Result<(), String> {
    let windows = open_windows();
    let h = match name {
        Some(name) => {
            let list: Vec<names::Open> = windows.iter().map(|(_, o)| o.clone()).collect();
            names::best_window(name, &list).map(|i| windows[i].0)
        }
        None => {
            let open = |h: &HWND| windows.iter().any(|(w, _)| w == h);
            hands::work().filter(open).or(windows.first().map(|(w, _)| *w))
        }
    }
    .ok_or("open_not_found: no open window has that name")?;
    // SAFETY: plain requests to a window; a stale handle fails harmlessly.
    unsafe {
        match what {
            Arrange::Close => PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))
                .map_err(|e| format!("open_failed: the window did not take it: {e}"))?,
            Arrange::Minimize => drop(ShowWindowAsync(h, SW_MINIMIZE)),
            Arrange::Maximize => drop(ShowWindowAsync(h, SW_MAXIMIZE)),
            Arrange::Restore => drop(ShowWindowAsync(h, SW_RESTORE)),
        }
        if matches!(what, Arrange::Maximize | Arrange::Restore) {
            hands::bring_front(h);
            return Ok(());
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(500) && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() {
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    Ok(())
}

/// Wait until the opened window is in front: what the agent types next must
/// land there. Windows may leave a new window behind the one in use; then it
/// is brought forward. `seen`: the app had a window already, so that nothing
/// new may come.
fn wait_in_front(before: &[isize], front: isize, seen: bool) {
    let start = Instant::now();
    let nothing_new = Duration::from_millis(if seen { 700 } else { 4_000 });
    while start.elapsed() < SHOW_WAIT {
        std::thread::sleep(Duration::from_millis(15));
        let now = hands::front();
        if !now.is_invalid() && now.0 as isize != front {
            std::thread::sleep(Duration::from_millis(120)); // its first drawing
            return;
        }
        let new = windows_now().into_iter().find(|h| !before.contains(h));
        match new {
            Some(new) if start.elapsed() > Duration::from_millis(250) => {
                hands::bring_front(probe::hwnd(new));
            }
            None if start.elapsed() > nothing_new => return,
            _ => {}
        }
    }
}

fn open_here(name: &str) -> Result<Opened, String> {
    if let Some((what, of)) = names::arrange(name) {
        arrange(what, of.as_deref())?;
        return Ok(Opened {
            kind: WINDOW,
            name: name.trim().to_string(),
        });
    }
    if let Some(percent) = names::volume(name) {
        set_volume(percent)?;
        return Ok(Opened {
            kind: WINDOW,
            name: name.trim().to_string(),
        });
    }
    let (name, again) = names::another(name).map_or((name, false), |n| (n, true));
    let before = windows_now();
    let front = hands::front().0 as isize;
    let (handles, list): (Vec<HWND>, Vec<names::Open>) = open_windows().into_iter().unzip();
    // An app that is open is gone to, not started a second time.
    if !again && names::link(name).is_none() && names::folder(name).is_none() {
        let found = names::window_of(name, &list).map(|i| (i, name.trim().to_string()));
        if let Some((i, name)) = found {
            hands::bring_front(handles[i]);
            return Ok(Opened { kind: "app", name });
        }
    }
    let has_window = |name: &str| names::window_of(name, &list).is_some();
    let (opened, seen) = if let Some(kind) = names::link(name) {
        // A page opens in the browser the user has open, not in another one.
        let used = names::browser(&list).filter(|_| kind == "url");
        let program = used.and_then(|i| probe::image_path(probe::pid_of(handles[i])));
        match program {
            Some(program) => launch_with(&program, name.trim())?,
            None => launch(name.trim())?,
        }
        let name = name.trim().to_string();
        (Opened { kind, name }, used.is_some())
    } else if let Some(folder) = names::folder(name) {
        launch(folder)?;
        let name = name.trim().to_string();
        (Opened { kind: "folder", name }, false)
    } else {
        let (name, id) = find_app(name)?;
        let seen = has_window(&name);
        launch(&format!("shell:AppsFolder\\{id}"))?;
        (Opened { kind: "app", name }, seen)
    };
    wait_in_front(&before, front, seen);
    Ok(opened)
}

/// Run `f` on this thread with the single-threaded apartment the shell wants.
fn with_shell<T>(f: impl FnOnce() -> T) -> T {
    // SAFETY: COM is initialized and uninitialized on this thread.
    let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let result = f();
    if ready {
        // SAFETY: as above.
        unsafe { CoUninitialize() };
    }
    result
}

/// Open `name` on a thread of its own: the session's thread is not the
/// shell's kind.
pub fn open(name: &str) -> Result<Opened, String> {
    let name = name.to_string();
    let result = std::thread::spawn(move || with_shell(|| open_here(&name)))
        .join()
        .unwrap_or_else(|_| Err("open_failed: the shell call failed".into()));
    hands::acted();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lists_its_own_apps_and_names_find_them() {
        // Only reads the list; nothing is started.
        let apps = std::thread::spawn(|| {
            // SAFETY: COM on this thread, as in `open`.
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let apps = installed().unwrap();
            apps.into_iter().map(|a| (a.name, a.id)).collect::<Vec<_>>()
        })
        .join()
        .unwrap();
        assert!(!apps.is_empty() && apps.iter().all(|(n, id)| !n.is_empty() && !id.is_empty()));
        let names: Vec<String> = apps.iter().map(|(n, _)| n.clone()).collect();
        // Any listed app is found by its own name.
        let first = names.iter().find(|n| names::best(n, &names).is_some()).unwrap();
        let i = names::best(first, &names).unwrap();
        assert_eq!(names[i].to_lowercase().trim(), first.to_lowercase().trim());
    }

    /// Opens a small window of its own and sizes only that one:
    /// cargo test -p skyrush-windows --bin skyrush-overlay sizes_the_open -- --ignored
    #[test]
    #[ignore = "shows a window for a few seconds"]
    fn sizes_the_open_window_and_goes_to_it_without_opening_another() {
        use std::process::Command;
        use windows::Win32::UI::WindowsAndMessaging::IsZoomed;
        let form = "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; \
                    $f.Text = 'Zebra sizing check'; $t = New-Object Windows.Forms.Timer; $t.Interval = 25000; \
                    $t.add_Tick({ $f.Close() }); $t.Start(); [void]$f.ShowDialog()";
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", form])
            .spawn()
            .unwrap();
        let ours = || -> Vec<HWND> {
            (open_windows().into_iter())
                .filter(|(_, w)| w.title == "Zebra sizing check")
                .map(|(h, _)| h)
                .collect()
        };
        let until = |done: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !done() && start.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(50));
            }
            done()
        };
        let result = std::panic::catch_unwind(|| {
            assert!(until(&|| ours().len() == 1), "the window did not come");
            let h = ours()[0].0 as isize;
            // SAFETY: plain queries on a window handle.
            let big = || unsafe { IsZoomed(probe::hwnd(h)) }.as_bool();
            open("maximize window zebra sizing check").unwrap();
            assert!(until(&big), "it is not big");
            open("restore window Zebra sizing check").unwrap();
            assert!(until(&|| !big()), "it is still big");
            open("minimize window zebra").unwrap();
            assert!(
                until(&|| unsafe { IsIconic(probe::hwnd(h)) }.as_bool()),
                "it is not small"
            );
            assert_eq!(open("Zebra sizing check").unwrap().kind, "app");
            assert!(until(&|| hands::front().0 as isize == h), "it is not in front");
            assert_eq!(ours().len(), 1, "a second one was opened");
            open("close window zebra sizing check").unwrap();
            assert!(until(&|| ours().is_empty()), "it is still there");
        });
        let _ = child.kill();
        let _ = child.wait();
        result.unwrap();
    }
}
