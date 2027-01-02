//! The parts without a screen, found by role and name as a screen reader
//! finds them.

use cpui::accesskit::Role;
use cpui::{App, Shortcut, Ui};
use cpui_test::{Harness, Setup};

use crate::Look;
use crate::buttons::{Round, Shades, Stand, pill};
use crate::menu::{self, Item};

/// A window with two buttons on one ground, and a menu under the first.
struct Window {
    look: Look,
    pressed: Vec<&'static str>,
}

impl App for Window {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (look, pressed) = (&mut self.look, &mut self.pressed);
        let shades = Shades::of(look.tokens(ui.theme().is_dark()));
        let more = pill(ui, &shades, (34.0, 1), |ui| {
            let off = Round::new("search", "Search").stand(Stand::Off);
            if off.show(ui, look).clicked() {
                pressed.push("Search");
            }
            Round::new("more", "Menu").show(ui, look)
        });
        ui.dropdown_menu(&more).children(|ui| {
            menu::wide(ui, 200.0);
            let key = Some(Shortcut::new('c').ctrl());
            if Item::new("copy", "Copy").key(key).show(ui, look) {
                pressed.push("Copy");
            }
            if Item::new("trash", "Delete")
                .red(true)
                .can(false)
                .show(ui, look)
            {
                pressed.push("Delete");
            }
            let inside = |ui: &mut Ui<'_>, look: &mut Look| {
                Item::new("", "Large").show(ui, look).then_some("Large")
            };
            pressed.extend(menu::aside(ui, look, "picture", "Smaller", inside));
        });
    }
}

fn window() -> Harness<Window> {
    let look = Look::built_in(Vec::new());
    let setup = Setup::new().size(500.0, 400.0).theme(look.themes().0);
    let pressed = Vec::new();
    Harness::with(setup, Window { look, pressed })
}

#[test]
fn a_button_says_its_name_and_one_that_is_off_cannot_be_pressed() {
    let mut harness = window();
    harness.get(Role::Button, "Search");
    harness.get(Role::Button, "Menu");
    harness.click(Role::Button, "Search");
    harness.settle();
    assert!(harness.app.pressed.is_empty());
}

#[test]
fn a_menu_gives_back_what_was_chosen_in_it_and_beside_it() {
    let mut harness = window();
    for name in ["Copy", "Delete", "Smaller"] {
        harness.click(Role::Button, "Menu");
        harness.settle();
        harness.click(Role::MenuItem, name);
        harness.settle();
        if name == "Delete" {
            harness.key(cpui::Key::Escape);
            harness.settle();
        }
    }
    harness.click(Role::MenuItem, "Large");
    harness.settle();
    assert_eq!(harness.app.pressed, ["Copy", "Large"]);
}

#[test]
fn larger_is_heard_from_every_keyboard() {
    let plus = Shortcut::new('+').ctrl();
    for pressed in [plus, plus.shift(), Shortcut::new('=').ctrl()] {
        assert!(crate::keys::larger(&pressed));
    }
    assert!(!crate::keys::larger(&Shortcut::new('-').ctrl()));
    assert!(!crate::keys::larger(&Shortcut::new('+')));
}
