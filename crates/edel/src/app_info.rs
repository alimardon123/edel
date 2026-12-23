//! `app info NAME` (roadmap M10.24): what a person wants to know of an app
//! before they install it, or of one they have: its version, where it comes
//! from, its licence, how large it is and what it may reach.
//!
//! What it may reach is read from the app's own Flatpak metadata and said
//! in plain words ([`reach`]), so the answer is the same before and after
//! it is installed.

use edel::i18n::{n_, tr, trf};

/// What Flatpak's word stands for: the group and the key it is in, the
/// word, and what it lets an app reach.
const WORDS: &[(&str, &str, &str, &str)] = &[
    ("Context", "shared", "network", n_("the internet")),
    (
        "Context",
        "sockets",
        "pulseaudio",
        n_("the speakers and the microphone"),
    ),
    (
        "Context",
        "devices",
        "all",
        n_("cameras and every other device"),
    ),
    ("Context", "devices", "input", n_("game controllers")),
    ("Context", "devices", "usb", n_("USB devices")),
    ("Context", "sockets", "cups", n_("printers")),
    ("Context", "sockets", "pcsc", n_("smart cards")),
    ("Context", "sockets", "ssh-auth", n_("your SSH keys")),
    ("Context", "sockets", "gpg-agent", n_("your GPG keys")),
    (
        "Context",
        "sockets",
        "session-bus",
        n_("everything on your desktop"),
    ),
    (
        "Context",
        "sockets",
        "system-bus",
        n_("the system's services"),
    ),
    (
        "Context",
        "filesystems",
        "host",
        n_("all files on this computer"),
    ),
    ("Context", "filesystems", "home", n_("all your files")),
    ("Context", "filesystems", "~", n_("all your files")),
    (
        "Context",
        "filesystems",
        "xdg-desktop",
        n_("your Desktop folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-documents",
        n_("your Documents folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-download",
        n_("your Downloads folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-music",
        n_("your Music folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-pictures",
        n_("your Pictures folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-public-share",
        n_("your Public folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-templates",
        n_("your Templates folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-videos",
        n_("your Videos folder"),
    ),
    (
        "Context",
        "filesystems",
        "xdg-config",
        n_("other apps' settings"),
    ),
    ("Context", "filesystems", "xdg-data", n_("other apps' data")),
    (
        "Session Bus Policy",
        "org.freedesktop.secrets",
        "talk",
        n_("your saved passwords"),
    ),
    (
        "Session Bus Policy",
        "org.freedesktop.Flatpak",
        "talk",
        n_("anything you can, as it may run commands outside its limits"),
    ),
];

/// What an app with this Flatpak metadata may reach beyond its own files
/// and those a person opens in it, in plain words. A folder of its own
/// (`~/Games`, `/media`) is said by its path; small technical ones, such as
/// one file of `xdg-config` or a socket in `/run`, are left out.
pub(crate) fn reach(metadata: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut group = "";
    for line in metadata.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = name;
            continue;
        }
        let Some((key, values)) = line.split_once('=') else {
            continue;
        };
        for value in values.split(';').map(str::trim).filter(|v| !v.is_empty()) {
            let (value, read_only) = match value.rsplit_once(':') {
                Some((path, mode)) if key == "filesystems" => (path, mode == "ro"),
                _ => (value, false),
            };
            let known = WORDS
                .iter()
                .find(|(g, k, v, _)| (*g, *k, *v) == (group, key, value));
            let own_folder = key == "filesystems"
                && (value.starts_with("~/") || value.starts_with('/'))
                && !["/run", "/tmp", "/var", "/etc", "/sys"]
                    .iter()
                    .any(|place| value.starts_with(place));
            let words = match known {
                Some((_, _, _, words)) => tr(words).to_string(),
                None if own_folder => value.to_string(),
                None => continue,
            };
            let words = match read_only {
                true => trf("{what}, only to read", &[("what", &words)]),
                false => words,
            };
            if !found.contains(&words) {
                found.push(words);
            }
        }
    }
    found
}

/// A licence as people say it: an SPDX name as it is, and `proprietary` for
/// AppStream's `LicenseRef-proprietary=ADDRESS`.
pub(crate) fn licence(spdx: &str) -> String {
    match spdx.strip_prefix("LicenseRef-proprietary") {
        Some(_) => tr("proprietary").to_string(),
        None => spdx.to_string(),
    }
}

/// The two sizes of `id` in a listing of ids and sizes, each with a tab
/// between: what it downloads and what it takes on the disk.
pub(crate) fn sizes(listing: &str, id: &str) -> Option<(String, String)> {
    listing.lines().find_map(|line| {
        let mut fields = line.split('\t').map(str::trim);
        (fields.next() == Some(id)).then_some(())?;
        let mut next = || Some(fields.next()?.replace('\u{a0}', " "));
        Some((next()?, next()?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_firefox_may_reach_is_said_plainly() {
        let firefox = "[Application]\nname=org.mozilla.firefox\n\n[Context]\nshared=network;ipc;\nsockets=x11;wayland;pulseaudio;fallback-x11;pcsc;cups;\ndevices=all;\nfilesystems=xdg-config/gtk-3.0:ro;xdg-download;/run/udev:ro;xdg-run/speech-dispatcher:ro;\npersistent=.mozilla;\n\n[Session Bus Policy]\norg.a11y.Bus=talk\n";
        assert_eq!(
            reach(firefox),
            [
                "the internet",
                "the speakers and the microphone",
                "smart cards",
                "printers",
                "cameras and every other device",
                "your Downloads folder",
            ]
        );
    }

    #[test]
    fn folders_and_the_way_out_of_the_sandbox_are_said() {
        let text = "[Context]\nfilesystems=host:ro;~/Games;!home;/media;\n[Session Bus Policy]\norg.freedesktop.Flatpak=talk\n";
        assert_eq!(
            reach(text),
            [
                "all files on this computer, only to read",
                "~/Games",
                "/media",
                "anything you can, as it may run commands outside its limits",
            ]
        );
        let calculator = "[Context]\nshared=ipc;\nsockets=fallback-x11;wayland;\ndevices=dri;\n";
        assert!(reach(calculator).is_empty());
        // The same word in another group is not the same thing.
        assert!(reach("[Environment]\nshared=network;\n").is_empty());
    }

    #[test]
    fn licences_and_sizes_read() {
        assert_eq!(licence("MPL-2.0"), "MPL-2.0");
        assert_eq!(licence("LicenseRef-proprietary=https://a.b"), "proprietary");
        let listing = "org.a.App.Base\t1 MB\t2 MB\norg.a.App\t132.6\u{a0}MB\t352.1\u{a0}MB\n";
        assert_eq!(
            sizes(listing, "org.a.App"),
            Some(("132.6 MB".into(), "352.1 MB".into()))
        );
        assert_eq!(sizes(listing, "org.b.App"), None);
    }
}
