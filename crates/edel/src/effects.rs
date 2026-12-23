//! Which commands only read and which change something (M8.91): one line
//! for each command people see, for the guide's commands page. A command
//! that changes something shows it first with `--plan`, the one word for
//! that, or says here why it has none. The test below holds the list
//! against the command table, so a new command cannot leave it out.

/// What a command does to the machine or the person's files.
pub enum Effect {
    /// It changes nothing.
    Reads,
    /// It changes something, and `--plan` shows what, changing nothing.
    Plans,
    /// It changes something with no `--plan`, for this reason, a sentence
    /// for people.
    Changes(&'static str),
}

use Effect::{Changes, Plans, Reads};

const SETTINGS: &str = "Look first with `edel settings diff`, the plan of `edel settings apply`";
const NEW_SETTING: &str =
    "It only adds to the settings file; `edel settings diff` shows what the file changes";
const OWN_LOOK: &str = "It touches only your own saved ones, never the one in use";
const POWER: &str = "Its name says all it does";

/// Every command, without `edel`, in the command table's order.
pub const EFFECTS: &[(&str, Effect)] = &[
    ("update", Plans),
    ("rollback", Plans),
    ("factory-reset", Plans),
    (
        "backup now",
        Changes("It adds a point to your files' history and touches no file of yours"),
    ),
    ("backup list", Reads),
    (
        "backup restore",
        Changes("The file comes back beside the current one, never over it"),
    ),
    (
        "backup forget",
        Changes(
            "It refuses a file that is still in the home, so it takes out only what you deleted already; that cannot be undone",
        ),
    ),
    ("backup disk list", Reads),
    (
        "backup disk make",
        Changes("It names the disk it erases and asks you to type that name first"),
    ),
    (
        "backup disk forget",
        Changes("The disk keeps everything and still opens with its passphrase"),
    ),
    (
        "backup send",
        Changes("It writes only to the backup disk, your files' newest point"),
    ),
    (
        "backup check",
        Changes("It only writes down what it found; your files stay as they are"),
    ),
    (
        "backup restore-machine",
        Changes(
            "The computer it is for has no account yet; another computer that used the disk stops backing up to it",
        ),
    ),
    ("status", Reads),
    ("platform status", Reads),
    ("restart", Changes(POWER)),
    ("shutdown", Changes(POWER)),
    ("suspend", Changes(POWER)),
    (
        "power profile",
        Changes(
            "Without NAME it only shows; with one it sets just that, and the old name sets it back",
        ),
    ),
    (
        "power charge-full",
        Changes("It ends by itself once the charger is unplugged"),
    ),
    ("install", Plans),
    (
        "report",
        Changes("It only writes the report's own file, which you can read before you send it"),
    ),
    ("settings get", Reads),
    ("settings set", Changes(SETTINGS)),
    ("settings reset", Changes(SETTINGS)),
    ("settings diff", Reads),
    ("settings apply", Changes(SETTINGS)),
    (
        "settings import",
        Changes("Look first with `edel settings diff FILE`"),
    ),
    ("settings export", Reads),
    ("settings check", Reads),
    ("image build", Plans),
    ("image check", Reads),
    ("image deps", Reads),
    ("theme list", Reads),
    ("theme save", Changes(NEW_SETTING)),
    ("theme delete", Changes(OWN_LOOK)),
    (
        "theme reset",
        Changes("It takes only your own changes off the theme in use"),
    ),
    (
        "theme export",
        Changes("It only writes the theme's own file"),
    ),
    ("theme import", Changes(NEW_SETTING)),
    ("preset list", Reads),
    ("preset save", Changes(NEW_SETTING)),
    ("preset delete", Changes(OWN_LOOK)),
    ("addon list", Reads),
    (
        "desktop on",
        Changes("It changes one line of the settings file, and the other word undoes it"),
    ),
    (
        "desktop off",
        Changes("It changes one line of the settings file, and the other word undoes it"),
    ),
    (
        "web-app add",
        Changes("It adds one app of yours, which `edel web-app remove` takes away"),
    ),
    (
        "web-app remove",
        Changes("It removes only the web app you name, with its profile"),
    ),
    ("web-app list", Reads),
    ("app find", Reads),
    ("app info", Reads),
    ("app install", Plans),
    ("app remove", Plans),
    ("app list", Reads),
    ("app update", Plans),
    ("app undo-update", Plans),
    (
        "app copy",
        Changes("It makes the app's own copy and leaves your folder as it is"),
    ),
    ("app changes", Reads),
    (
        "app accept",
        Changes("Look first with `edel app changes ID --diff`"),
    ),
    (
        "app discard",
        Changes("Look first with `edel app changes ID --diff`; your folder stays as it is"),
    ),
    (
        "app proposal",
        Changes("Without an option it only shows the changes; `--apply` makes those, as shown"),
    ),
];

impl Effect {
    /// The sentence the commands page gives it.
    pub fn line(&self) -> String {
        match self {
            Reads => "It only reads and changes nothing.".into(),
            Plans => "It changes something: `--plan` shows what, changing nothing.".into(),
            Changes(why) => format!("It changes something. {why}."),
        }
    }
}

/// The effect of the command `path`, without `edel`; none for a group of
/// commands.
pub fn of(path: &str) -> Option<&'static Effect> {
    EFFECTS
        .iter()
        .find(|(name, _)| *name == path)
        .map(|(_, e)| e)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command of `cmd` people see that has no commands under it, or
    /// runs without one, as its words and itself.
    fn commands(cmd: &clap::Command, path: &str, found: &mut Vec<(String, clap::Command)>) {
        for sub in cmd.get_subcommands().filter(|c| !c.is_hide_set()) {
            let path = format!("{path} {}", sub.get_name()).trim().to_string();
            if sub.has_subcommands() {
                commands(sub, &path, found);
            } else {
                found.push((path, sub.clone()));
            }
        }
    }

    #[test]
    fn every_command_that_changes_something_plans_or_says_why_not() {
        let mut found = Vec::new();
        commands(&crate::cli_command(), "", &mut found);
        let table: Vec<&str> = found.iter().map(|(path, _)| path.as_str()).collect();
        let listed: Vec<&str> = EFFECTS.iter().map(|(path, _)| *path).collect();
        assert_eq!(
            listed, table,
            "effects.rs lists the commands in the table's order"
        );
        for (path, cmd) in &found {
            let plan = cmd
                .get_arguments()
                .any(|a| a.get_long() == Some("plan") && !a.is_hide_set());
            match of(path).unwrap() {
                Reads => assert!(!plan, "edel {path} only reads, so it has nothing to plan"),
                Plans => assert!(plan, "edel {path} changes something and has no --plan"),
                Changes(why) => {
                    assert!(!plan, "edel {path} has --plan, so effects.rs says Plans");
                    assert!(
                        why.len() > 20 && !why.ends_with('.'),
                        "edel {path}: {why:?}"
                    );
                }
            }
        }
    }
}
