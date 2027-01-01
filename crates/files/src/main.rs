//! `edel-files`, our own files app (roadmap M10.29): places, tabs, the path,
//! icons and a list, search and a preview; copying, moving, renaming and the
//! Trash, each with a way back. Only `jobs`, `disk` and `trash` change
//! files, and `details` who may use them.

// One write per line, so the session's processes never mix their lines
// in its log (edel::session_log::write_line).
macro_rules! eprintln {
    ($($arg:tt)*) => {
        edel::session_log::write_line(format_args!($($arg)*))
    };
}

mod actions;
mod clouds;
mod details;
mod disk;
mod disks;
mod doing;
mod folder;
mod front;
mod jobs;
mod kept;
mod keyring;
mod kinds;
mod names;
mod opens;
mod pack;
mod pdf;
mod photo;
mod places;
mod seek;
mod servers;
mod service;
mod start;
mod tags;
mod trash;
mod twice;
mod ui;
mod views;
mod work;

use std::ffi::OsString;
use std::process::ExitCode;

use start::{First, How};

const HELP: &str = "\
Usage: edel-files [FOLDER | FILE | ADDRESS]...
       edel-files --show FILE...
       edel-files --details FILE...

Opens each in a tab, or the home page: a folder, the folder of a file with
the file chosen, what is in an archive, or a server such as sftp://ann@box/.
--show only chooses the files in their folder, and --details shows their
details.

This software is based in part on the work of the Independent JPEG Group.
";

fn main() -> ExitCode {
    let mut words: Vec<OsString> = std::env::args_os().skip(1).collect();
    let how = match words.first().and_then(|word| word.to_str()) {
        Some("--help" | "-h") => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        // For the session bus, which starts it so.
        Some("--service") => {
            return match service::run() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("edel-files: {error}");
                    ExitCode::FAILURE
                }
            };
        }
        Some("--show") => Some(How::Show),
        Some("--folders") => Some(How::Folders),
        Some("--details") => Some(How::Details),
        _ => None,
    };
    if how.is_some() {
        words.remove(0);
    }
    let mut first = start::read(how.unwrap_or(How::Open), &words);
    if first.is_empty() {
        first.push(First::Home);
    }
    edel::i18n::init("files");
    let ended = ui::run(first);
    doing::finish();
    edel::saving::finish();
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("edel-files: {error}");
            ExitCode::FAILURE
        }
    }
}
