//! SkyRush on the screen (`src/overlay`).
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(skyrush_windows::win::overlay::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("skyrush-overlay runs on Windows only");
    std::process::exit(2);
}
