//! The About page (M5.6a): this release, read from `/usr/lib/os-release`
//! as `edel image build` writes it, and the last lines of the person's
//! session log (M5.28b), so a problem is found without a terminal.

//! The About page (M5.6a, made friendly in M5.8d at Alimardon's ask of
//! 2026-10-08): what a familiar "About this computer" says. The system's
//! name large, its version and channel under it, then Check for updates
//! (which opens the Updates page) and Copy system info, then plain rows
//! for this computer and, folded, its hardware details (`computer.rs`), a
//! row left out when the machine does not say. The release comes from
//! `/usr/lib/os-release` as `edel image build` writes it. The last lines
//! of the person's session log (M5.28b) follow, so a problem is found
//! without a terminal.

use std::path::Path;

use gtk::prelude::*;

use edel::i18n::{n_, tr, trf};
use edel::{places, session_log};

use crate::computer::{self, Computer};
use crate::{actions, card, rows, widgets};

pub(crate) const OS_RELEASE: &str = "/usr/lib/os-release";

/// What the settings file is, said once for every page.
const SETTINGS_NOTE: &str = n_(
    "Every choice in Settings is also a line of your settings file and an edel settings command. Each group's copy button gives the command.",
);

/// The action Check for updates calls: the window shows the page named.
pub(crate) const SHOW_PAGE: &str = "win.show-page";

pub fn page() -> gtk::Widget {
    let release = std::fs::read_to_string(OS_RELEASE).unwrap_or_default();
    let (page, content, _) = widgets::page(tr("About"), "");
    let name = field(&release, "NAME").unwrap_or_else(|| tr("Edel OS").into());
    let version = field(&release, "VERSION_ID");
    let channel = field(&release, "EDEL_CHANNEL").map(|c| rows::label(&c));
    let line = rows::version_line(version.as_deref(), channel.as_deref());
    let state = std::fs::read_to_string(places::STATE_FILE).ok();
    let computer = computer::read(Path::new("/"), state.as_deref());

    let buttons = widgets::banner(&content, &name, &line);
    let check = widgets::add_big(&buttons, tr("Check for updates"), true);
    check.connect_clicked(|button| {
        let _ = button.activate_action(SHOW_PAGE, Some(&actions::CHECK.page.to_variant()));
    });
    let copy = widgets::add_big(&buttons, tr("Copy system info"), false);
    let text = info_text(&name, &line, &computer);
    copy.connect_clicked(move |button| {
        button.clipboard().set_text(&text);
        let label = button.label();
        button.set_label(tr("Copied"));
        let button = button.downgrade();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || {
            if let (Some(button), Some(label)) = (button.upgrade(), label) {
                button.set_label(&label);
            }
        });
    });

    widgets::heading(&content, tr("This computer"));
    let group = widgets::group(&content);
    for (title, value) in &computer.short {
        widgets::value_row(&group, title, value);
    }
    if !computer.details.is_empty() {
        let inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        for (heading, facts) in &computer.details {
            widgets::heading(&inner, heading);
            let group = widgets::group(&inner);
            for (title, value) in facts {
                widgets::value_row(&group, title, value);
            }
        }
        card::fold(&content, tr("Hardware details"), &inner);
    }
    widgets::heading(&content, tr("Session log"));
    let group = widgets::group(&content);
    let dir = places::person_state_dir();
    match log_lines(dir.as_deref()) {
        Some(lines) => widgets::log_row(&group, tr("The last lines of this session"), &lines),
        None => widgets::text_row(&group, &nothing_yet(dir.as_deref())),
    }
    // The one place that says what the settings file is for: the other
    // pages leave it out.
    widgets::heading(&content, tr("Settings and the command line"));
    let group = widgets::group(&content);
    widgets::text_row(&group, tr(SETTINGS_NOTE));
    page
}

/// The rows as plain text for Copy system info: the name and version, a
/// line for each short row, then the details group by group.
fn info_text(name: &str, version: &str, computer: &Computer) -> String {
    let mut text = format!("{name}\n");
    if !version.is_empty() {
        text.push_str(&format!("{version}\n"));
    }
    for (title, value) in &computer.short {
        text.push_str(&format!("{title}: {value}\n"));
    }
    for (heading, facts) in &computer.details {
        text.push_str(&format!("\n{heading}\n"));
        for (title, value) in facts {
            text.push_str(&format!("{title}: {value}\n"));
        }
    }
    text
}

/// The last [`session_log::LAST_LINES`] lines of the session log in `dir`
/// (a person's state folder), or none when there is no log or it is empty.
fn log_lines(dir: Option<&Path>) -> Option<String> {
    let bytes = std::fs::read(dir?.join(places::SESSION_LOG)).ok()?;
    let lines = session_log::tail(&String::from_utf8_lossy(&bytes), session_log::LAST_LINES);
    (!lines.trim().is_empty()).then_some(lines)
}

/// What the page says when there is no log to show, and where one will be.
fn nothing_yet(dir: Option<&Path>) -> String {
    match dir {
        Some(dir) => trf(
            "There is no session log yet. The desktop starts one when you log in, in {folder}.",
            &[(
                "folder",
                &dir.join(places::SESSION_LOG).display().to_string(),
            )],
        ),
        None => tr("There is no session log: neither XDG_STATE_HOME nor HOME is set.").into(),
    }
}

/// `key`'s value in this machine's os-release, its quotes taken off.
pub fn os_release_field(key: &str) -> Option<String> {
    field(
        &std::fs::read_to_string(OS_RELEASE).unwrap_or_default(),
        key,
    )
}

/// `key`'s value in os-release text, its quotes taken off.
fn field(text: &str, key: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .map(|value| value.trim().trim_matches('"').to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_come_out_of_os_release_without_quotes() {
        let text = "NAME=\"Edel OS\"\nPRETTY_NAME=\"Edel OS 2026.10\"\nVERSION_ID=2026.10.1\nEDEL_CHANNEL=preview\n";
        assert_eq!(
            field(text, "PRETTY_NAME").as_deref(),
            Some("Edel OS 2026.10")
        );
        assert_eq!(field(text, "VERSION_ID").as_deref(), Some("2026.10.1"));
        assert_eq!(field(text, "NAME").as_deref(), Some("Edel OS"));
        assert_eq!(field(text, "BUILD_ID"), None);
    }

    #[test]
    fn the_log_shows_its_last_lines_and_says_when_there_is_none() {
        let dir = std::env::temp_dir().join(format!("edel-about-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join(places::SESSION_LOG);
        assert_eq!(log_lines(Some(&dir)), None, "no file yet");
        assert_eq!(log_lines(None), None, "no folder");
        std::fs::write(&log, "").unwrap();
        assert_eq!(log_lines(Some(&dir)), None, "an empty file");
        let text: String = (1..=100)
            .map(|n| format!("edel-compositor: line {n}\n"))
            .collect();
        std::fs::write(&log, text).unwrap();
        let shown = log_lines(Some(&dir)).unwrap();
        assert_eq!(shown.lines().count(), session_log::LAST_LINES);
        assert!(shown.starts_with("edel-compositor: line 41\n"));
        assert!(shown.ends_with("edel-compositor: line 100\n"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_page_says_plainly_where_the_log_will_be() {
        assert_eq!(
            nothing_yet(Some(Path::new("/home/ali/.local/state/edel"))),
            "There is no session log yet. The desktop starts one when you log in, in /home/ali/.local/state/edel/session.log."
        );
        assert_eq!(
            nothing_yet(None),
            "There is no session log: neither XDG_STATE_HOME nor HOME is set."
        );
    }

    #[test]
    fn copied_info_holds_the_rows_and_then_the_details() {
        let fact = |a: &str, b: &str| (a.to_string(), b.to_string());
        let computer = Computer {
            short: vec![fact("Name", "family"), fact("Memory", "4 GB")],
            details: vec![("Processor", vec![fact("Cores", "2")])],
        };
        assert_eq!(
            info_text("Edel OS", "Version 2026.10.5 · Stable", &computer),
            "Edel OS\nVersion 2026.10.5 · Stable\nName: family\nMemory: 4 GB\n\nProcessor\nCores: 2\n"
        );
    }
}
