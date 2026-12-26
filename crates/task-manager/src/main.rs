//! `edel-task-manager` (roadmap M8.109): what this computer is busy with,
//! and which app does it. It runs only while its window is open, reads
//! everything as the person who opened it, with no service and no extra
//! right, and one window is enough: a second start brings the first
//! forward.

// One write per line, so the session's processes never mix their lines
// in its log (edel::session_log::write_line).
macro_rules! eprintln {
    ($($arg:tt)*) => {
        edel::session_log::write_line(format_args!($($arg)*))
    };
}

mod apps;
mod connections;
mod ending;
mod graphics;
mod machine;
mod model;
mod processes;
mod sampler;
mod story;
mod ui;
mod view;
mod windows;
mod words;

use std::fs::File;
use std::process::ExitCode;
use std::time::Duration;

use windows::Windows;

/// The app's id: its desktop file's name and its windows' app id.
const APP_ID: &str = edel::places::TASK_MANAGER_APP;

fn main() -> ExitCode {
    edel::i18n::init("task-manager");
    let _only = match only() {
        Ok(lock) => lock,
        Err(()) => {
            show_first();
            return ExitCode::SUCCESS;
        }
    };
    match ui::run(APP_ID) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("edel-task-manager: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The lock of the one running Task Manager, gone when it ends however it
/// ends; `Err` when another has it. Without a place for it none is kept:
/// two windows are better than no window.
fn only() -> Result<Option<File>, ()> {
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return Ok(None);
    };
    let path = std::path::Path::new(&dir).join("edel-task-manager.lock");
    let Ok(file) = File::create(path) else {
        return Ok(None);
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Err(()),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

/// Brings the first Task Manager's window forward. It may only just be
/// opening, so it is looked for during a second.
fn show_first() {
    let Some(mut windows) = Windows::connect() else {
        return;
    };
    for _ in 0..10 {
        if let Some(window) = windows.list().into_iter().find(|w| w.app_id == APP_ID) {
            windows.activate(window.id);
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
