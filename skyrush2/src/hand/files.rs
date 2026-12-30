//! Files and folders of the owner: a new folder, a copy, a move, another name,
//! the recycle bin. Windows' own way does it, so that Ctrl+Z in the Explorer
//! takes it back. Nothing is ever written over, and nothing outside of the
//! owner's own folders is touched.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::*;
use windows::core::HSTRING;

use super::open::{fits, place, plain, PLACES};
use crate::words::{fold, tokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deal {
    New,
    Copy,
    Move,
    Rename,
    Trash,
}

/// Where the owner keeps things.
const OWN: [&str; 6] = ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"];

/// All with this name, best first; of those that fit alike the newest first.
pub fn named(name: &str, home: &Path, good: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut found: Vec<(u8, std::cmp::Reverse<SystemTime>, PathBuf)> = Vec::new();
    let mut to_read: Vec<(PathBuf, u8)> = OWN.iter().map(|p| (place(home, p), 0)).collect();
    let mut seen = 0;
    while let Some((dir, deep)) = to_read.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 20_000 {
                break;
            }
            let p = e.path();
            if p.is_dir() && deep < 2 && !e.file_name().to_string_lossy().starts_with('.') {
                to_read.push((p.clone(), deep + 1));
            }
            let whole = e.file_name().to_string_lossy().into_owned();
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let r = [&whole, &stem].into_iter().filter_map(|n| fits(name, n)).min();
            if let Some(r) = r.filter(|r| *r <= 2)
                && good(&p)
            {
                found.push((r, std::cmp::Reverse(when(&p)), p));
            }
        }
    }
    found.sort();
    found.into_iter().map(|f| f.2).collect()
}

fn when(p: &Path) -> SystemTime {
    p.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// "The latest download", "آخر صورة": the newest file of a place.
pub fn newest(said: &str, home: &Path) -> Option<PathBuf> {
    let t = tokens(&fold(said));
    let is = |all: &[&str]| t.iter().any(|w| all.iter().any(|a| fold(a) == w.strip_prefix("ال").unwrap_or(w) || fold(a) == *w));
    if !is(&["last", "latest", "newest", "recent", "آخر", "أخير", "أحدث"]) || t.len() > 6 {
        return None;
    }
    let dir = if is(&["download", "downloads", "downloaded", "تنزيل", "تنزيلات", "تحميل", "تحميلات"]) {
        place(home, "Downloads")
    } else if is(&["screenshot", "screenshots", "لقطة"]) {
        place(home, "Pictures").join("Screenshots")
    } else if is(&["document", "وثيقة", "مستند"]) {
        place(home, "Documents")
    } else {
        return None;
    };
    // What is still being loaded down is no file yet.
    let ready = |p: &PathBuf| p.is_file() && !["crdownload", "part", "tmp", "ini"].iter().any(|e| p.extension().is_some_and(|x| x == *e));
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(ready).max_by_key(|p| when(p))
}

/// The owner's own folders and other drives, never Windows and its programs.
fn own(p: &Path, home: &Path) -> bool {
    let low = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    let s = low(p);
    let system = ["windir", "programfiles", "programfiles(x86)", "programdata"].iter().filter_map(std::env::var_os).any(|d| s.starts_with(&low(Path::new(&d))));
    // Beside the home of the owner: what programs keep for themselves in it.
    let rest = p.strip_prefix(home).map_or(s.clone(), |r| format!("\\{}\\", low(r)));
    let hidden = rest.contains("\\appdata\\") || s.contains("$recycle") || s.contains("\\..");
    !system && !hidden && p.components().count() > 2 && !(home.starts_with(p))
}

/// What was dealt with last, and how the owner called it: "the latest
/// download" is the same file still when it lies elsewhere now.
static LAST: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);

/// The file or folder that is meant.
fn find(name: &str, home: &Path) -> Result<PathBuf, String> {
    let last = LAST.lock().unwrap().clone().filter(|l| l.1.starts_with(home) && l.1.exists());
    if let Some((called, p)) = last
        && (called == fold(name) || ["it", "this", "that", "the file", "this file", "that file"].contains(&fold(name).as_str()) || p.file_name().is_some_and(|n| fold(&n.to_string_lossy()) == fold(name)))
    {
        return Ok(p);
    }
    let p = PathBuf::from(name.trim());
    let found = if p.is_absolute() { Some(p).filter(|p| p.exists()) } else { newest(name, home).or_else(|| named(&plain(name), home, &|_| true).into_iter().next()) };
    found.filter(|p| own(p, home)).ok_or(format!("no file or folder called \"{name}\" is in the owner's folders: look at the list in the Explorer, or ask for its name"))
}

/// The folder that is meant; empty: the desktop.
pub fn folder(name: &str, home: &Path) -> Result<PathBuf, String> {
    let p = PathBuf::from(name.trim());
    if p.is_absolute() {
        return if p.is_dir() && (own(&p, home) || p.components().count() == 2) { Ok(p) } else { Err(format!("there is no folder {name}")) };
    }
    let short = plain(name);
    if name.trim().is_empty() {
        return Ok(place(home, "Desktop"));
    }
    if let Some((_, to)) = PLACES.iter().find(|(n, to)| !to.contains(':') && fold(n) == short) {
        return Ok(place(home, to));
    }
    named(&short, home, &|p| p.is_dir()).into_iter().next().ok_or(format!("there is no folder called \"{name}\""))
}

/// What will be done: with which file, and what stands there afterwards.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub deal: Deal,
    pub what: PathBuf,
    pub to: PathBuf,
}

pub fn plan(deal: Deal, what: &str, to: &str, home: &Path) -> Result<Plan, String> {
    let clean = |n: &str| {
        let n = n.trim().trim_end_matches('.').to_string();
        if n.is_empty() || n.chars().count() > 120 || n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) { Err(format!("\"{n}\" cannot be the name of a file")) } else { Ok(n) }
    };
    Ok(match deal {
        Deal::New => {
            let dir = folder(to, home)?;
            Plan { deal, to: dir.join(clean(what)?), what: dir }
        }
        Deal::Trash => {
            let what = find(what, home)?;
            Plan { deal, to: PathBuf::new(), what }
        }
        Deal::Rename => {
            let what = find(what, home)?;
            let mut name = clean(to)?;
            // "Call it summer": it stays the kind of file it is.
            if let Some(e) = what.extension().filter(|_| what.is_file() && !name.contains('.')) {
                name += &format!(".{}", e.to_string_lossy());
            }
            let to = what.with_file_name(name);
            if to.exists() && fold(&to.to_string_lossy()) != fold(&what.to_string_lossy()) {
                return Err(format!("there is something called \"{}\" already", to.file_name().unwrap_or_default().to_string_lossy()));
            }
            Plan { deal, what, to }
        }
        Deal::Copy | Deal::Move => {
            let what = find(what, home)?;
            let dir = folder(to, home)?;
            if dir.starts_with(&what) {
                return Err("a folder cannot go into itself".into());
            }
            Plan { deal, to: dir.join(what.file_name().unwrap_or_default()), what }
        }
    })
}

/// Done, and remembered under the name the owner gave it.
pub fn done(p: &Plan, called: &str) -> Result<(), String> {
    carry_out(p)?;
    *LAST.lock().unwrap() = (p.deal != Deal::Trash && p.to.exists()).then(|| (fold(called), p.to.clone()));
    Ok(())
}

/// Done by the shell. With the same name there already, the new one gets a
/// number behind its name.
fn carry_out(p: &Plan) -> Result<(), String> {
    if p.deal == Deal::Move && p.to == p.what {
        return Ok(());
    }
    let p = p.clone();
    let works = move || -> windows::core::Result<()> {
        // SAFETY: the shell's own objects, made and used on this thread only.
        unsafe {
            let item = |p: &Path| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.to_string_lossy().replace('/', "\\")), None);
            let name = HSTRING::from(p.to.file_name().unwrap_or_default());
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI | FOF_RENAMEONCOLLISION | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD)?;
            match p.deal {
                Deal::New => op.NewItem(&item(&p.what)?, windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY.0, &name, None, None)?,
                Deal::Copy => op.CopyItem(&item(&p.what)?, &item(p.to.parent().unwrap_or(&p.to))?, None, None)?,
                Deal::Move => op.MoveItem(&item(&p.what)?, &item(p.to.parent().unwrap_or(&p.to))?, None, None)?,
                Deal::Rename => op.RenameItem(&item(&p.what)?, &name, None)?,
                Deal::Trash => op.DeleteItem(&item(&p.what)?, None)?,
            }
            op.PerformOperations()?;
            if op.GetAnyOperationsAborted()?.as_bool() { Err(windows::core::Error::new(windows::core::HRESULT(0x8000_4004u32 as i32), "Windows ended it")) } else { Ok(()) }
        }
    };
    std::thread::spawn(move || {
        // SAFETY: as many ends as beginnings.
        let begun = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let r = works();
        if begun {
            unsafe { CoUninitialize() };
        }
        r
    })
    .join()
    .map_err(|_| "Windows could not do it".to_string())?
    .map_err(|e| format!("Windows could not do it: {}", e.message()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Puts one small file into the bin of this computer: by hand only, and
    /// that file is taken out of it again.
    #[test]
    #[ignore]
    fn what_is_thrown_away_lies_in_the_bin() {
        let p = std::env::temp_dir().join("sky2-thrown-away.txt");
        std::fs::write(&p, "a trial").unwrap();
        carry_out(&Plan { deal: Deal::Trash, what: p.clone(), to: PathBuf::new() }).unwrap();
        assert!(!p.exists());
    }

    #[test]
    fn files_go_where_they_are_told_and_nothing_is_written_over() {
        let home = std::env::temp_dir().join(format!("sky2-files-{}", std::process::id()));
        for d in ["Desktop", "Documents/Trips", "Downloads"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }

        let go = |deal, a: &str, b: &str| plan(deal, a, b, &home);
        assert!(go(Deal::Trash, "nothing like this", "").is_err());
        std::fs::write(home.join("Downloads/ticket.pdf"), "1").unwrap();
        std::fs::write(home.join("Documents/Trips/ticket.pdf"), "2").unwrap();
        assert_eq!(newest("the latest download", &home), Some(home.join("Downloads/ticket.pdf")));
        assert_eq!(folder("the Trips folder", &home), Ok(home.join("Documents").join("Trips")));
        assert!(!own(&home.join("AppData").join("Local").join("x.txt"), &home));
        let p = go(Deal::New, "Summer", "documents").unwrap();
        carry_out(&p).unwrap();
        assert!(home.join("Documents/Summer").is_dir());
        carry_out(&Plan { deal: Deal::Copy, what: home.join("Downloads/ticket.pdf"), to: home.join("Documents").join("Trips").join("ticket.pdf") }).unwrap();
        assert_eq!(std::fs::read_to_string(home.join("Documents/Trips/ticket.pdf")).unwrap(), "2");
        assert_eq!(std::fs::read_dir(home.join("Documents/Trips")).unwrap().count(), 2, "both are there");
        carry_out(&Plan { deal: Deal::Move, what: home.join("Downloads/ticket.pdf"), to: home.join("Desktop").join("ticket.pdf") }).unwrap();
        assert!(home.join("Desktop/ticket.pdf").is_file() && !home.join("Downloads/ticket.pdf").exists());
        carry_out(&Plan { deal: Deal::Rename, what: home.join("Desktop/ticket.pdf"), to: home.join("Desktop").join("train.pdf") }).unwrap();
        assert!(home.join("Desktop/train.pdf").is_file());
        for bad in ["a/b", "..\\x", "a:b", ""] {
            assert!(go(Deal::New, bad, "desktop").is_err(), "{bad}");
        }
        let win = PathBuf::from(std::env::var_os("windir").unwrap());
        assert!(!own(&win.join("notepad.exe"), &home) && !own(Path::new("C:\\"), &home) && !own(home.parent().unwrap(), &home));
        assert!(own(Path::new("D:\\music\\a.mp3"), &home));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
