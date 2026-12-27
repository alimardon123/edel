//! `edel-terminal` (roadmap M8.117): a place to type commands, with tabs,
//! panes side by side and search. Ghostty's engine understands what the
//! programs print; the window and its look are ours.

// One write per line, so the session's processes never mix their lines
// in its log (edel::session_log::write_line).
macro_rules! eprintln {
    ($($arg:tt)*) => {
        edel::session_log::write_line(format_args!($($arg)*))
    };
}

mod folder;
mod marks;
mod panes;
mod prefs;
mod session;
mod suggest;
mod ui;

use std::process::ExitCode;

use session::Start;

/// The app's id: its desktop file's name and its windows' app id.
const APP_ID: &str = edel::places::TERMINAL_APP;
const HELP: &str = "\
Usage: edel-terminal [--working-directory FOLDER] [-e PROGRAM [ARGUMENT...]]

Opens a terminal. -e, or --, runs PROGRAM in it in place of the shell.
";

fn main() -> ExitCode {
    let start = match start(std::env::args().skip(1)) {
        Ok(Some(start)) => start,
        Ok(None) => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(odd) => {
            eprintln!("edel-terminal: {odd} is not known; --help lists what is");
            return ExitCode::from(2);
        }
    };
    let start = Start {
        dir: start.dir.or_else(|| std::env::current_dir().ok()),
        ..start
    };
    edel::i18n::init("terminal");
    match ui::run(APP_ID, start) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("edel-terminal: {error}");
            ExitCode::FAILURE
        }
    }
}

/// What the arguments ask for; None for the help, and an argument that is
/// not known as the error. The names are those other terminals take, as
/// apps that open one use them.
fn start(mut args: impl Iterator<Item = String>) -> Result<Option<Start>, String> {
    let mut start = Start::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-e" | "--" | "-x" => {
                start.command = args.collect();
                break;
            }
            "--working-directory" | "-D" => start.dir = args.next().map(Into::into),
            _ => match arg.strip_prefix("--working-directory=") {
                Some(dir) => start.dir = Some(dir.into()),
                None => return Err(arg),
            },
        }
    }
    Ok(Some(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_other_terminals_take_are_taken() {
        let read = |line: &str| start(line.split_whitespace().map(String::from));
        let got = read("--working-directory /srv -e top -d 1")
            .unwrap()
            .unwrap();
        assert_eq!(got.dir.unwrap().to_str(), Some("/srv"));
        assert_eq!(got.command, ["top", "-d", "1"]);
        assert!(read("").unwrap().unwrap().command.is_empty());
        assert_eq!(
            read("--working-directory=/a")
                .unwrap()
                .unwrap()
                .dir
                .unwrap()
                .to_str(),
            Some("/a")
        );
        assert!(read("--help").unwrap().is_none());
        assert_eq!(read("--geometry 3").unwrap_err(), "--geometry");
    }
}
