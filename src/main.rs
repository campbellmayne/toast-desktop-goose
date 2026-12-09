//! Toast: a pixel-art desktop goose who grows tomatoes with your pomodoro sessions.
#![cfg_attr(not(test), windows_subsystem = "windows")]
#![cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]

mod atlas;
mod game;
mod garden;
mod gfx;
mod pet;
mod pomodoro;
mod save;
mod toy;

#[cfg(windows)]
mod win;
#[cfg(target_os = "macos")]
mod mac;

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("Toast lives on Windows and macOS.");
}
