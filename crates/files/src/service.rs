//! What other apps ask the desktop's files app for over the session bus:
//! "Show in folder" in a browser, the desktop's own menu. The bus starts
//! this when somebody asks; it opens a window for it and soon ends, so
//! nothing stays behind.

use std::process::{Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

const NAME: &str = "org.freedesktop.FileManager1";
/// An app that asks once often asks again.
const LINGER: Duration = Duration::from_secs(10);

struct Asked(Sender<()>);

impl Asked {
    /// Only what is on this computer, and only to look at.
    fn window(&self, how: &str, all: Vec<String>, id: &str) {
        let _ = self.0.send(());
        let ours = |one: &String| one.starts_with("file:///") || one.starts_with("trash:/");
        let all: Vec<String> = all.into_iter().filter(ours).collect();
        let me = std::env::current_exe();
        let (Ok(me), false) = (me, all.is_empty()) else {
            return;
        };
        let mut window = Command::new(me);
        window.arg(how).args(all);
        if !id.is_empty() {
            // Without it the new window may stay behind the others.
            window.env("XDG_ACTIVATION_TOKEN", id);
        }
        let quiet = window.stdin(Stdio::null()).stdout(Stdio::null());
        match quiet.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(error) => eprintln!("edel-files: {error}"),
        }
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Asked {
    #[zbus(name = "ShowFolders")]
    fn show_folders(&self, uris: Vec<String>, startup_id: &str) {
        self.window("--folders", uris, startup_id);
    }

    #[zbus(name = "ShowItems")]
    fn show_items(&self, uris: Vec<String>, startup_id: &str) {
        self.window("--show", uris, startup_id);
    }

    #[zbus(name = "ShowItemProperties")]
    fn show_item_properties(&self, uris: Vec<String>, startup_id: &str) {
        self.window("--details", uris, startup_id);
    }
}

pub fn run() -> zbus::Result<()> {
    let (say, asked) = channel();
    let bus = zbus::blocking::connection::Builder::session()?
        .serve_at("/org/freedesktop/FileManager1", Asked(say))?
        .name(NAME)?
        .build()?;
    while asked.recv_timeout(LINGER).is_ok() {}
    // What came in just now is still answered.
    bus.release_name(NAME)?;
    while asked.recv_timeout(Duration::from_millis(300)).is_ok() {}
    Ok(())
}
