//! Toast: a pixel-art desktop goose who grows tomatoes with your pomodoro sessions.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod atlas;
mod garden;
mod gfx;
mod pet;
mod pomodoro;
mod save;

#[cfg(windows)]
mod app;

#[cfg(windows)]
fn main() {
    app::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Toast lives on Windows. Build with --target x86_64-pc-windows-gnu (or on Windows).");
}
