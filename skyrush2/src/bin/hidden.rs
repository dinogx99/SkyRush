//! hidden PROGRAM ARGS…: runs it on a desktop of its own that is never shown,
//! together with all that it starts, and ends all of it afterwards.

use windows::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0};
use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, DESKTOP_CONTROL_FLAGS};
use windows::Win32::System::Threading::*;
use windows::core::{HSTRING, PWSTR};

const ALL: u32 = 0x1000_0000;
/// Seconds before it is ended whatever it does.
const LONGEST: u32 = 900;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("hidden PROGRAM ARGS…");
        std::process::exit(2);
    }
    let line = args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ");
    let name = format!("sky2-{}", std::process::id());
    std::process::exit(run(&line, &name).unwrap_or_else(|e| {
        eprintln!("hidden: {e}");
        3
    }))
}

fn run(line: &str, name: &str) -> windows::core::Result<i32> {
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let mut desk: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: every structure tells its size and lives until the call is over;
    // the desktop stays open until the program on it has ended.
    unsafe {
        let _desktop = CreateDesktopW(&HSTRING::from(name), None, None, DESKTOP_CONTROL_FLAGS(0), ALL, None)?;
        let job = CreateJobObjectW(None, None)?;
        let info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION { LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, ..Default::default() },
            ..Default::default()
        };
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32)?;
        let (out, err) = (GetStdHandle(STD_OUTPUT_HANDLE)?, GetStdHandle(STD_ERROR_HANDLE)?);
        for h in [out, err] {
            let _ = SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT);
        }
        let start = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desk.as_mut_ptr()),
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: HANDLE::default(),
            hStdOutput: out,
            hStdError: err,
            ..Default::default()
        };
        let mut p = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, CREATE_SUSPENDED | CREATE_NO_WINDOW, None, None, &start, &mut p)?;
        if let Err(e) = AssignProcessToJobObject(job, p.hProcess) {
            let _ = TerminateProcess(p.hProcess, 3);
            return Err(e);
        }
        ResumeThread(p.hThread);
        let mut code = 4u32;
        if WaitForSingleObject(p.hProcess, LONGEST * 1000) == WAIT_OBJECT_0 {
            GetExitCodeProcess(p.hProcess, &mut code)?;
        } else {
            eprintln!("hidden: it took longer than {LONGEST} s and was ended");
        }
        let _ = CloseHandle(p.hThread);
        let _ = CloseHandle(p.hProcess);
        let _ = CloseHandle(job); // ends what is left
        Ok(code as i32)
    }
}
