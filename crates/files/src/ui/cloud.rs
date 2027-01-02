//! Clouds, such as Google Drive: the dialog that signs in to one, and what
//! the side list asks for.

use std::path::PathBuf;

use cpui::{IconSource, Ui};
use edel::i18n::{tr, trf};
use edel_look::buttons::Shades;

use super::far::Naming;
use super::tab::Where;
use super::{Go, Window};
use crate::clouds::{self, Cloud, Key, Kind, News, Trouble};
use crate::opens;

pub const CLOUD: &str = "cloud-dialog";
pub const ICON: &str = "cloud";

/// What the side list asks for.
pub enum Sky {
    New,
    Open(String),
    Leave(String),
    Forget(String),
    Name(String),
}

/// The dialog as far as it has come.
#[derive(Default)]
pub struct Adding {
    kind: Option<Kind>,
    key: Key,
    /// Its name, once it is asked for.
    name: Option<String>,
    /// One that was there before; the dialog shows only what goes wrong.
    known: bool,
    page: Option<String>,
    trouble: Option<Trouble>,
}

enum Said {
    No,
    Fetch,
    Kind(Kind),
    Page(String),
    Go,
}

impl Window {
    pub(super) fn sky(&mut self, ui: &mut Ui<'_>, sky: Sky) {
        let Some(clouds) = &mut self.clouds else {
            return;
        };
        match sky {
            Sky::New => {
                let trouble = clouds::tool().is_none().then_some(Trouble::NoTool);
                self.adding = Some(Adding {
                    trouble: trouble.filter(|_| !cfg!(test)),
                    ..Adding::default()
                });
            }
            Sky::Open(name) => {
                clouds.open(&name);
                self.adding = Some(Adding {
                    name: Some(name),
                    known: true,
                    ..Adding::default()
                });
            }
            Sky::Leave(name) => clouds.leave(&name),
            Sky::Forget(name) => {
                let words = match clouds.forget(&name) {
                    Ok(()) => tr("“{name}” is forgotten. The files stay in the cloud."),
                    Err(Trouble::Waiting(_)) => {
                        tr("Not all is sent to “{name}” yet. Open it once more before.")
                    }
                    Err(why) => {
                        eprintln!("edel-files: {name}: {}", why.words());
                        tr("“{name}” could not be forgotten")
                    }
                };
                ui.toast(trf(words, &[("name", &name)])).key("cloud");
            }
            Sky::Name(name) => self.naming = Some(Naming::cloud(name)),
        }
    }

    pub(super) fn hear_clouds(&mut self, ui: &mut Ui<'_>) {
        let Some(clouds) = &mut self.clouds else {
            return;
        };
        let tops = |all: &[Cloud]| -> Vec<PathBuf> {
            all.iter().filter_map(|one| one.at.clone()).collect()
        };
        let before = tops(&clouds.all);
        let news = clouds.hear();
        let now = tops(&clouds.all);
        for news in news {
            match (news, &mut self.adding) {
                (News::Page(page, unopened), Some(adding)) => {
                    if unopened {
                        opens::page(&page);
                    }
                    adding.page = Some(page);
                }
                (News::Failed(why, known), Some(adding)) => {
                    adding.known |= known;
                    adding.page = None;
                    adding.trouble = Some(why);
                }
                (News::Fetched, Some(adding)) => adding.trouble = None,
                (News::In(at), Some(_)) => {
                    self.adding = None;
                    ui.close_dialog(CLOUD);
                    self.go(Go::Here(Where::Folder(at)));
                }
                (News::Out(name, done), _) => {
                    let words = match done {
                        Ok(()) => trf("“{name}” is closed", &[("name", &name)]),
                        Err(why) => why.words(),
                    };
                    ui.toast(words).key("cloud");
                }
                _ => {}
            }
        }
        let gone: Vec<_> = before.into_iter().filter(|at| !now.contains(at)).collect();
        self.leave(&gone);
    }

    pub(super) fn ask_cloud(&mut self, ui: &mut Ui<'_>) {
        let (Some(adding), Some(clouds)) = (&mut self.adding, &mut self.clouds) else {
            return;
        };
        ui.open_dialog(CLOUD);
        let shades = Shades::of(self.look.tokens(ui.theme().is_dark()));
        let going = clouds.is_going();
        let title = match (&adding.name, adding.kind) {
            (Some(name), _) => name.as_str(),
            (_, Some(kind)) => kind.name(),
            _ => tr("Add a cloud"),
        };
        let dialog = ui.dialog(CLOUD).title(title);
        let look = &mut self.look;
        let said = dialog.children(|ui| adding.show(ui, look, &shades, going));
        let said = match said.flatten() {
            None if ui.dialog_dismissed(CLOUD) => Said::No,
            None => return,
            Some(said) => said,
        };
        match said {
            Said::No => {
                clouds.stop();
                self.adding = None;
                ui.close_dialog(CLOUD);
            }
            Said::Fetch => {
                adding.trouble = None;
                clouds.fetch();
            }
            Said::Kind(kind) => {
                adding.kind = Some(kind);
                if !kind.wants_key() {
                    adding.name = Some(clouds.add(kind, None));
                }
            }
            Said::Page(page) => opens::page(&page),
            Said::Go => {
                let signed_out = adding.trouble == Some(Trouble::SignIn);
                adding.trouble = None;
                match (&adding.name, adding.kind) {
                    (Some(name), _) if adding.known && !signed_out => clouds.open(name),
                    (Some(name), _) if adding.known => clouds.again(name),
                    (_, Some(kind)) => {
                        let key = kind.wants_key().then(|| adding.key.clone());
                        adding.name = Some(clouds.add(kind, key));
                    }
                    _ => {}
                }
            }
        }
        ui.request_repaint();
    }
}

impl Adding {
    fn show(
        &mut self,
        ui: &mut Ui<'_>,
        look: &mut edel_look::Look,
        shades: &Shades,
        going: bool,
    ) -> Option<Said> {
        let theme = ui.theme();
        let small = theme.font_size - 1.0;
        let mut said = None;
        let mut yes = None;
        let missing = matches!(self.trouble, Some(Trouble::NoTool | Trouble::NotFetched));
        if going {
            let words = match (&self.page, &self.name) {
                (Some(_), _) => tr(
                    "Sign in on the page that opened in your browser, and allow \
                                    rclone to see your files. This goes on by itself then.",
                ),
                (_, Some(_)) => tr("Opening…"),
                _ => tr("Fetching rclone…"),
            };
            ui.text(words).w_fill();
            if let Some(page) = &self.page
                && ui.button(tr("Open the page again")).clicked()
            {
                said = Some(Said::Page(page.clone()));
            }
        } else if missing {
            ui.text(tr(
                "Files opens clouds with rclone, a free program that is not on this computer yet. \
                 It is a download of about 40 MB, for you alone.",
            ))
            .w_fill();
            yes = Some((tr("Get rclone"), Said::Fetch, true));
        } else if self.known {
            let words = match self.trouble {
                Some(Trouble::SignIn) => tr("Sign in again"),
                _ => tr("Try again"),
            };
            yes = Some((words, Said::Go, true));
        } else if let Some(kind) = self.kind {
            if kind.wants_key() {
                self.key_form(ui, small, shades, &mut said);
            }
            let ready = !kind.wants_key()
                || !(self.key.id.trim().is_empty() || self.key.secret.trim().is_empty());
            yes = Some((tr("Sign in"), Said::Go, ready));
        } else {
            for kind in Kind::ALL {
                let picture = look.bitmap(ui, ICON, 18, shades.ink);
                let button = ui.button(kind.name()).w_fill();
                let button = button.when_some(picture, |button, picture| {
                    button.icon(IconSource::Bitmap(picture))
                });
                if button.clicked() {
                    said = Some(Said::Kind(kind));
                }
            }
            ui.text(tr("Nextcloud and others like it: connect to them as a web folder, under “Connect to a server”."))
                .text_size(small)
                .text_color(shades.quiet)
                .w_fill();
        }
        if let Some(why) = self
            .trouble
            .as_ref()
            .filter(|why| **why != Trouble::NoTool && !going)
        {
            ui.text(why.words())
                .text_size(small)
                .text_color(theme.danger)
                .w_fill();
        }
        ui.row().w_fill().gap(8).pt(4).justify_end().children(|ui| {
            if ui.button(tr("Cancel")).clicked() {
                said = Some(Said::No);
            }
            if let Some((words, go, ready)) = yes
                && ui.button(words).primary().disabled(!ready).clicked()
            {
                said = Some(go);
            }
        });
        said
    }

    fn key_form(&mut self, ui: &mut Ui<'_>, small: f32, shades: &Shades, said: &mut Option<Said>) {
        ui.text(tr(
            "Google lets in only programs it knows, so it wants a key of your own first. It is \
             free, takes about ten minutes, and you do it once.",
        ))
        .w_fill();
        if ui.button(tr("Show me how")).clicked() {
            *said = Some(Said::Page(clouds::KEY_PAGE.into()));
        }
        for (words, text) in [
            (tr("Client ID"), &mut self.key.id),
            (tr("Client secret"), &mut self.key.secret),
        ] {
            ui.column().w_fill().gap(5).children(|ui| {
                ui.text(words).text_size(small).text_color(shades.quiet);
                ui.text_input(text).w_fill().aria_label(words);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use cpui::accesskit::Role;

    use super::super::pictures::wait;
    use super::super::tests::Made;
    use super::*;
    use crate::clouds::Clouds;

    #[test]
    fn a_cloud_says_what_it_needs_and_what_went_wrong() {
        let made = Made::new("cloud");
        let mut harness = made.open();
        let one = |name: &str| Cloud {
            name: name.into(),
            ..Cloud::default()
        };
        harness.app.clouds = Some(Clouds::made_up(vec![one("Dropbox")]));
        wait(&mut harness, 60);
        harness.click(Role::Button, "Add a cloud");
        wait(&mut harness, 200);
        // Google wants a key first, so nothing is asked of it yet.
        harness.click(Role::Button, "Google Drive");
        wait(&mut harness, 60);
        let adding = harness.app.adding.as_ref().unwrap();
        assert!(adding.kind == Some(Kind::Google) && adding.name.is_none());
        assert!(!harness.app.clouds.as_ref().unwrap().is_going());
        harness.click(Role::Button, "Cancel");
        wait(&mut harness, 200);
        assert!(harness.app.adding.is_none());
        // One that is known and lets nobody in any more.
        harness.app.adding = Some(Adding {
            name: Some("Dropbox".into()),
            ..Adding::default()
        });
        let clouds = harness.app.clouds.as_ref().unwrap();
        clouds.tell(News::Failed(Trouble::SignIn, true));
        wait(&mut harness, 200);
        harness.get(Role::Button, "Sign in again");
        // It opens after all.
        let clouds = harness.app.clouds.as_ref().unwrap();
        clouds.tell(News::In(made.0.join("Photos")));
        wait(&mut harness, 100);
        assert!(harness.app.adding.is_none());
        let at = Where::Folder(made.0.join("Photos"));
        assert_eq!(harness.app.tab().unwrap().at, at);
    }
}
