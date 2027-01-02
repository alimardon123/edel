//! Folders on other computers: the dialog that connects to one, and what the
//! side list asks for.

use std::path::PathBuf;

use cpui::Ui;
use edel::i18n::{tr, trf};
use edel_look::buttons::Shades;
use edel_look::grown;

use super::tab::Where;
use super::{Go, Window};
use crate::kept::Search;
use crate::servers::{Address, Kind, News, Server, Trouble};

pub const SERVER: &str = "server";
const NAME: &str = "name";
pub const ICON: &str = "globe";

/// What the side list asks for.
pub enum Far {
    New,
    Join(Address),
    Leave(Server),
    Forget(Address),
    Name(Server),
}

/// The dialog as it is filled in.
#[derive(Default)]
pub struct Joining {
    address: Address,
    host: String,
    password: String,
    /// The person's own name for it; empty for the usual one.
    called: String,
    /// The password goes into the keyring.
    keep: bool,
    trouble: Option<Trouble>,
    /// What tells a server apart that is new here, to be trusted or not.
    mark: Option<String>,
    /// The one trusted in this dialog. Each try with a password asks anew,
    /// but the person is not to answer twice.
    trusted: Option<String>,
    /// The shared folders to choose from.
    shares: Vec<String>,
    /// Which field wants the keyboard.
    wants: Option<Field>,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Host,
    User,
    Password,
}

/// The dialog that gives a server or a kept search another name.
pub struct Naming {
    what: Named,
    name: String,
    fresh: bool,
}

impl Naming {
    pub fn cloud(name: String) -> Naming {
        Naming {
            name: name.clone(),
            what: Named::Cloud(name),
            fresh: true,
        }
    }
}

enum Named {
    Cloud(String),
    Server(Server),
    Search(Search),
}

enum Said {
    No,
    Go,
    Trust,
    Share(String),
}

impl Window {
    /// An empty dialog, for a server that is new.
    pub(super) fn new_server(&mut self) {
        self.joining = Some(Joining {
            wants: Some(Field::Host),
            ..Joining::default()
        });
    }

    /// Connects, and asks only for what turns out to be missing.
    pub(super) fn join(&mut self, address: Address) {
        let Some(servers) = &mut self.servers else {
            return;
        };
        servers.connect(address.clone(), None, false);
        self.joining = Some(Joining {
            called: servers.called(&address).to_owned(),
            host: address.host_text(),
            address,
            ..Joining::default()
        });
    }

    pub(super) fn far(&mut self, far: Far) {
        match far {
            Far::New => self.new_server(),
            Far::Name(server) => {
                self.naming = Some(Naming {
                    name: server.name(),
                    what: Named::Server(server),
                    fresh: true,
                });
            }
            Far::Join(address) => self.join(address),
            Far::Leave(server) => {
                if let Some(servers) = &mut self.servers {
                    servers.disconnect(&server);
                }
            }
            Far::Forget(address) => {
                if let Some(servers) = &mut self.servers {
                    servers.forget(&address);
                }
            }
        }
    }

    pub(super) fn hear_servers(&mut self, ui: &mut Ui<'_>) {
        let Some(servers) = &mut self.servers else {
            return;
        };
        let tops = |all: &[Server]| -> Vec<PathBuf> {
            let all = all.iter().filter_map(|one| one.at.as_ref());
            all.map(|at| at.0.clone()).collect()
        };
        let before = tops(&servers.all);
        let news = servers.hear();
        let now = tops(&servers.all);
        for news in news {
            match (news, &mut self.joining) {
                (News::Unknown(mark), Some(joining)) => {
                    let again = !mark.is_empty() && joining.trusted.as_ref() == Some(&mark);
                    if let (true, Some(servers)) = (again, &self.servers) {
                        servers.trust(true);
                    } else {
                        joining.mark = Some(mark);
                    }
                }
                (News::Shares(shares), Some(joining)) => joining.shares = shares,
                (News::Failed(why), Some(joining)) => {
                    joining.wants = Some(match why {
                        Trouble::WantsPassword if joining.address.user.is_empty() => Field::User,
                        Trouble::WantsPassword | Trouble::WrongPassword => Field::Password,
                        _ => Field::Host,
                    });
                    joining.trouble = Some(why);
                }
                (News::In(address, at, kept), Some(joining)) => {
                    if let Some(servers) = &mut self.servers {
                        servers.call(&address, &joining.called);
                    }
                    if !kept {
                        ui.toast(tr("The password could not be remembered"))
                            .key("server");
                    }
                    self.joining = None;
                    ui.close_dialog(SERVER);
                    self.go(Go::Here(Where::Folder(at)));
                }
                (News::Out(address, done), _) => {
                    let servers = self.servers.iter();
                    let mut all = servers.flat_map(|servers| &servers.all);
                    let one = all.find(|one| one.address == address);
                    let name = one.map_or_else(|| address.name(), Server::name);
                    let words = match done {
                        Ok(()) => trf("“{name}” is disconnected", &[("name", &name)]),
                        Err(why) => why.words(),
                    };
                    ui.toast(words).key("server");
                }
                _ => {}
            }
        }
        let gone: Vec<_> = before.into_iter().filter(|at| !now.contains(at)).collect();
        self.leave(&gone);
    }

    pub(super) fn name_search(&mut self, search: Search) {
        self.naming = Some(Naming {
            name: search.name.clone(),
            what: Named::Search(search),
            fresh: true,
        });
    }

    pub(super) fn ask_name(&mut self, ui: &mut Ui<'_>) {
        let Some(naming) = &mut self.naming else {
            return;
        };
        ui.open_dialog(NAME);
        let (title, usual, more) = match &naming.what {
            Named::Cloud(name) => (tr("Name of the cloud"), name.clone(), String::new()),
            Named::Server(one) => (
                tr("Name of the server"),
                one.address.name(),
                one.address.text(),
            ),
            Named::Search(one) => (
                tr("Name of the search"),
                one.want.name(),
                one.folder.as_ref().map_or_else(
                    || tr("In all your folders").to_owned(),
                    |at| at.display().to_string(),
                ),
            ),
        };
        let dialog = ui.dialog(NAME).title(title);
        let said = dialog.children(|ui| {
            let field = ui.text_input(&mut naming.name).w_fill();
            let field = field.placeholder(&usual).aria_label(tr("Name"));
            let field = field.response();
            if std::mem::take(&mut naming.fresh) {
                ui.focus(&field);
                ui.select_text(&field, 0..naming.name.len());
            }
            let quiet = ui.theme().muted_foreground;
            let small = ui.theme().font_size - 1.0;
            if !more.is_empty() {
                ui.text(more).text_size(small).text_color(quiet).truncate();
            }
            ui.row().w_fill().gap(8).pt(4).justify_end().children(|ui| {
                let no = ui.button(tr("Cancel")).clicked();
                let yes = ui.button(tr("Rename")).primary().clicked() || field.submitted();
                (no || yes).then_some(yes)
            })
        });
        let yes = match said.flatten() {
            None if ui.dialog_dismissed(NAME) => false,
            None => return,
            Some(yes) => yes,
        };
        if let Some(naming) = self.naming.take().filter(|_| yes) {
            let name = naming.name.trim();
            match (naming.what, &mut self.servers) {
                (Named::Server(server), Some(servers)) => {
                    // The usual name is none of the person's own.
                    let own = Some(name).filter(|name| *name != usual);
                    servers.call(&server.address, own.unwrap_or_default());
                }
                (Named::Cloud(old), _) => {
                    let clouds = self.clouds.as_mut().filter(|_| !name.is_empty());
                    if clouds.is_some_and(|clouds| old != name && !clouds.call(&old, name)) {
                        ui.toast(tr("That name cannot be used")).key("cloud");
                    }
                }
                (Named::Search(search), _) => {
                    let name = if name.is_empty() { &usual } else { name };
                    self.kept.call(&search, name);
                }
                _ => {}
            }
        }
        ui.close_dialog(NAME);
        ui.request_repaint();
    }

    pub(super) fn ask_server(&mut self, ui: &mut Ui<'_>) {
        let (Some(joining), Some(servers)) = (&mut self.joining, &mut self.servers) else {
            return;
        };
        ui.open_dialog(SERVER);
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let going = servers.is_going();
        let dialog = ui.dialog(SERVER).title(tr("Connect to a server"));
        let said = dialog.children(|ui| match &joining.mark {
            Some(mark) => unknown(ui, &shades, joining, mark),
            None => joining.form(ui, &shades, going),
        });
        let said = match said.flatten() {
            None if ui.dialog_dismissed(SERVER) => Said::No,
            None => return,
            Some(said) => said,
        };
        match said {
            Said::No => {
                servers.stop();
                self.joining = None;
                ui.close_dialog(SERVER);
                return;
            }
            Said::Trust => {
                joining.trusted = joining.mark.take();
                servers.trust(true);
                return;
            }
            Said::Share(share) => joining.address.path = share,
            Said::Go => {}
        }
        if let Some(address) = joining.read() {
            let password = Some(joining.password.clone()).filter(|word| !word.is_empty());
            servers.connect(address, password, joining.keep);
        }
        ui.request_repaint();
    }
}

#[cfg(test)]
impl Window {
    /// The dialog after a wrong password, or before a server that is new.
    pub fn made_up_joining(&mut self, address: &str, mark: Option<&str>) {
        let address = Address::read(address).unwrap();
        self.joining = Some(Joining {
            host: address.host_text(),
            address,
            password: "not it".into(),
            trouble: Some(Trouble::WrongPassword),
            mark: mark.map(str::to_owned),
            ..Joining::default()
        });
    }
}

impl Joining {
    /// The address as filled in; a whole one in the server's field counts as
    /// if each part was typed.
    fn read(&mut self) -> Option<Address> {
        self.trouble = None;
        self.shares.clear();
        if let Some(whole) = Address::read(&self.host) {
            let user = std::mem::take(&mut self.address.user);
            let path = std::mem::take(&mut self.address.path);
            self.address = whole;
            for (own, typed) in [
                (&mut self.address.user, user),
                (&mut self.address.path, path),
            ] {
                if own.is_empty() {
                    *own = typed;
                }
            }
            self.host = self.address.host_text();
        } else if !self.address.set_host(&self.host) {
            self.trouble = Some(Trouble::NoComputer);
            self.wants = Some(Field::Host);
            return None;
        }
        let path = self.address.path.trim().trim_matches(['/', '\\']);
        self.address.path = path.to_owned();
        self.address.user = self.address.user.trim().to_owned();
        Some(self.address.clone())
    }

    fn form(&mut self, ui: &mut Ui<'_>, shades: &Shades, going: bool) -> Option<Said> {
        let theme = ui.theme();
        let small = theme.font_size - 1.0;
        let (mut said, mut enter) = (None, false);
        let mut kind = match self.address.kind {
            Kind::WebPlain => Kind::Web,
            kind => kind,
        };
        let choice = ui.segmented(&mut kind).w_fill().aria_label(tr("Kind"));
        let turned = choice.children(|group| {
            for kind in [Kind::Windows, Kind::Ssh, Kind::Ftp, Kind::Web] {
                group.item(kind, kind.name());
            }
        });
        if turned {
            self.address.kind = kind;
            self.shares.clear();
        }
        let wants = self.wants.take();
        let mut field = |ui: &mut Ui<'_>, words: &str, text: &mut String, what, hint: &str| {
            ui.column().w_fill().gap(5).children(|ui| {
                ui.text(words).text_size(small).text_color(shades.quiet);
                let field = ui.text_input(text).w_fill().disabled(going);
                let field = field.placeholder(hint).aria_label(words);
                let secret = what == Some(Field::Password);
                let field = field.when(secret, |field| field.password()).response();
                if wants.is_some() && wants == what {
                    ui.focus(&field);
                }
                enter |= field.submitted();
            });
        };
        let (address, host) = (&mut self.address, &mut self.host);
        ui.row().w_fill().gap(12).children(|ui| {
            let hint = tr("Name or address");
            field(ui, tr("Server"), host, Some(Field::Host), hint);
            let (words, hint) = match kind {
                Kind::Windows => (tr("Shared folder"), tr("Empty shows all")),
                _ => (tr("Folder"), tr("If you know it")),
            };
            field(ui, words, &mut address.path, None, hint);
        });
        ui.row().w_fill().gap(12).children(|ui| {
            let words = tr("Your name there");
            field(ui, words, &mut address.user, Some(Field::User), "");
            let password = Some(Field::Password);
            field(ui, tr("Password"), &mut self.password, password, "");
        });
        let hint = tr("What you like to call it");
        field(
            ui,
            tr("Name in the side list"),
            &mut self.called,
            None,
            hint,
        );
        ui.checkbox(&mut self.keep, tr("Remember the password"));
        if !self.shares.is_empty() {
            ui.text(tr("Which shared folder?"))
                .text_size(small)
                .text_color(shades.quiet);
            let tall = grown(&theme, 34.0) * self.shares.len().min(4) as f32;
            ui.scroll().w_fill().h(tall).children(|ui| {
                for share in &self.shares {
                    if ui.button(share.as_str()).w_fill().clicked() {
                        said = Some(Said::Share(share.clone()));
                    }
                }
            });
        }
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let (words, ink) = match &self.trouble {
                _ if going => (tr("Connecting…").to_owned(), shades.quiet),
                Some(Trouble::WantsPassword) => (Trouble::WantsPassword.words(), shades.quiet),
                Some(why) => (why.words(), theme.danger),
                None => (String::new(), shades.quiet),
            };
            ui.text(words).text_size(small).text_color(ink).w_fill();
            if ui.button(tr("Cancel")).clicked() {
                said = Some(Said::No);
            }
            let ready = !going && !self.host.trim().is_empty();
            let yes = ui.button(tr("Connect")).primary().disabled(!ready);
            if yes.clicked() || (enter && ready) {
                said = Some(Said::Go);
            }
        });
        said
    }
}

/// A server that was never met, or whose certificate nobody vouches for:
/// anybody could pretend to be it.
fn unknown(ui: &mut Ui<'_>, shades: &Shades, joining: &Joining, mark: &str) -> Option<Said> {
    let (words, more) = match joining.address.kind {
        Kind::Web | Kind::WebPlain => (
            tr(
                "“{server}” cannot prove that it is the real one. If somebody looks after it, ask \
                 them whether this is its fingerprint:",
            ),
            tr(
                "A server of your own at home is often like this. On the internet it is a warning: \
                 somebody else may be reading along.",
            ),
        ),
        _ => (
            tr(
                "This computer has not met “{server}” before. If somebody looks after it, ask them \
                 whether this is its fingerprint:",
            ),
            tr("On your own network at home it is most likely right. You are asked only once."),
        ),
    };
    let host = joining.address.host.as_str();
    ui.text(trf(words, &[("server", host)])).w_fill();
    match mark.is_empty() {
        true => ui.text(tr("The fingerprint could not be read.")).w_fill(),
        false => ui.text(mark).mono().w_fill(),
    };
    ui.text(more).text_color(shades.quiet).w_fill();
    ui.row().w_fill().gap(8).pt(4).justify_end().children(|ui| {
        let no = ui.button(tr("Cancel")).clicked();
        let yes = ui.button(tr("Trust it and connect")).primary().clicked();
        match (no, yes) {
            (true, _) => Some(Said::No),
            (_, true) => Some(Said::Trust),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use cpui::accesskit::Role;

    use super::super::pictures::wait;
    use super::super::tests::Made;
    use super::*;
    use crate::servers::Servers;

    #[test]
    fn a_server_is_trusted_once_and_only_as_the_one_it_was() {
        let made = Made::new("trust");
        let mut harness = made.open();
        harness.app.servers = Some(Servers::made_up(&[]));
        harness
            .app
            .made_up_joining("davs://ann@box/", Some("SHA1 AA"));
        wait(&mut harness, 200);
        harness.click(Role::Button, "Trust it and connect");
        let mut asked = |mark: &str| {
            let servers = harness.app.servers.as_ref().unwrap();
            servers.tell(News::Unknown(mark.into()));
            wait(&mut harness, 60);
            harness.app.joining.as_mut().unwrap().mark.take()
        };
        assert_eq!(asked("SHA1 AA"), None);
        assert_eq!(asked("SHA1 BB").as_deref(), Some("SHA1 BB"));
        assert_eq!(asked("").as_deref(), Some(""));
    }
}
