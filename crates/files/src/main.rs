//! `edel-files`, our own files app (roadmap M10.29): places, tabs, the path,
//! icons and a list, search and a preview; copying, moving, renaming and the
//! Trash, each with a way back. Only `jobs`, `disk` and `trash` change files.

// One write per line, so the session's processes never mix their lines
// in its log (edel::session_log::write_line).
macro_rules! eprintln {
    ($($arg:tt)*) => {
        edel::session_log::write_line(format_args!($($arg)*))
    };
}

mod details;
mod disk;
mod disks;
mod doing;
mod folder;
mod jobs;
mod keyring;
mod kinds;
mod names;
mod opens;
mod pack;
mod places;
mod servers;
mod trash;
mod ui;
mod views;
mod work;

use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
Usage: edel-files [FOLDER...]

Opens the folders, each in a tab, or the home folder.
";

fn main() -> ExitCode {
    let mut folders: Vec<PathBuf> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        if arg == "--help" || arg == "-h" {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        folders.push(std::path::absolute(&arg).unwrap_or_else(|_| arg.into()));
    }
    if folders.is_empty() {
        folders.push(places::home());
    }
    edel::i18n::init("files");
    let ended = ui::run(folders);
    doing::finish();
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("edel-files: {error}");
            ExitCode::FAILURE
        }
    }
}
