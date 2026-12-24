//! What a person chose in the View menu: the `[task_manager]` keys of the
//! settings file, read as every part reads its own and saved away from the
//! drawing. A choice that is the release's own takes its key out again.

use std::path::PathBuf;
use std::sync::Once;

use edel::settings::{self, TASK_MANAGER_ORDER, TASK_MANAGER_TILES, TASK_MANAGER_TOTALS};
use edel::{places, saving};

/// The View menu's choices.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// What each category is sorted by when the window opens, one of the
    /// key's own names.
    pub order: String,
    /// Whether each category shows what it uses together.
    pub totals: bool,
    /// Whether a click on a tile also sorts the list.
    pub tiles_sort: bool,
}

impl Default for View {
    fn default() -> View {
        View {
            order: "processor".into(),
            totals: false,
            tiles_sort: false,
        }
    }
}

impl View {
    /// The choices in the settings files now, one on its way there included.
    pub fn read() -> View {
        let person = own_file().and_then(|path| saving::read(&path));
        View::of(machine().as_deref(), person.as_deref())
    }

    /// The choices these files' texts hold, the person's over the machine's.
    fn of(machine: Option<&str>, person: Option<&str>) -> View {
        let own = View::default();
        let flag = |key, own| settings::flag(key, machine, person).unwrap_or(own);
        let names = settings::choices(TASK_MANAGER_ORDER);
        let order = settings::chosen(TASK_MANAGER_ORDER, machine, person);
        View {
            order: order
                .filter(|order| names.contains(&order.as_str()))
                .unwrap_or(own.order),
            totals: flag(TASK_MANAGER_TOTALS, own.totals),
            tiles_sort: flag(TASK_MANAGER_TILES, own.tiles_sort),
        }
    }

    /// Saves what differs from `before` in the person's file. `failed` is
    /// told, later and on another thread, when the disk would not take it.
    pub fn save(
        &self,
        before: &View,
        failed: impl Fn(String) + Send + 'static,
    ) -> Result<(), String> {
        let edits = self.edits(before, &View::of(machine().as_deref(), None));
        let Some(path) = own_file() else {
            return Ok(());
        };
        static THREAD: Once = Once::new();
        THREAD.call_once(|| saving::start(move |_, why| failed(format!("{why:#}"))));
        saving::save(&path, edits).map_err(|why| format!("{why:#}"))
    }

    /// The keys to write, or to take out where `without`, what applies with
    /// no choice of the person's, says the same.
    fn edits(&self, before: &View, without: &View) -> saving::Edits {
        let flag = |now: bool, without: bool| (now != without).then(|| now.to_string());
        let mut edits = saving::Edits::new();
        if self.order != before.order {
            let order = (self.order != without.order).then(|| self.order.clone());
            edits.push((TASK_MANAGER_ORDER.into(), order));
        }
        if self.totals != before.totals {
            edits.push((
                TASK_MANAGER_TOTALS.into(),
                flag(self.totals, without.totals),
            ));
        }
        if self.tiles_sort != before.tiles_sort {
            let tiles = flag(self.tiles_sort, without.tiles_sort);
            edits.push((TASK_MANAGER_TILES.into(), tiles));
        }
        edits
    }
}

/// The person's settings file; none for the tests, which must not change
/// the choices of whoever runs them.
fn own_file() -> Option<PathBuf> {
    match cfg!(test) {
        true => None,
        false => places::person_settings(),
    }
}

/// The machine's settings file.
fn machine() -> Option<String> {
    std::fs::read_to_string(places::machine_settings()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_persons_choices_stand_over_the_machines_and_odd_ones_are_left() {
        assert_eq!(View::of(None, None), View::default());
        let machine = "format = 1\n[task_manager]\ncategory_totals = true\n";
        let person = "format = 1\n[task_manager]\ncategory_order = \"memory\"\n";
        let view = View::of(Some(machine), Some(person));
        assert!(view.totals && !view.tiles_sort);
        assert_eq!(view.order, "memory");
        let odd = "format = 1\n[task_manager]\ncategory_order = \"loudness\"\n";
        assert_eq!(View::of(None, Some(odd)), View::default());
    }

    #[test]
    fn a_choice_writes_its_key_alone_and_the_releases_own_takes_it_out() {
        let own = View::default();
        let name = View {
            order: "name".into(),
            ..own.clone()
        };
        let written = [(
            "task_manager.category_order".to_string(),
            Some("name".into()),
        )];
        assert_eq!(name.edits(&own, &own), written);
        let taken = [("task_manager.category_order".to_string(), None)];
        assert_eq!(own.edits(&name, &own), taken);
        // Off, where the machine says on, is a choice to write.
        let on = View {
            totals: true,
            ..own.clone()
        };
        let off = [(
            "task_manager.category_totals".to_string(),
            Some("false".into()),
        )];
        assert_eq!(own.edits(&on, &on), off);
    }
}
