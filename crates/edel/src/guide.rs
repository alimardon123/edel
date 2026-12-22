//! The guide on the machine (M8.91): `edel image build` writes these files
//! into `places::GUIDE_DIR`, so a person offline and an agent both read
//! what is true for the version that runs. Each is written from the owner
//! of its facts: the commands from the command table, the settings from
//! the key table, the scripts' forms from the page the site shows. The two
//! short files are for AI agents, in the open formats they already read,
//! `AGENTS.md` and a skill's `SKILL.md`; both say [`RULES`].

use crate::effects;
use edel::{exit, key_help, places};

/// The `--toml` forms, as the docs site shows them.
const SCRIPTS: &str = include_str!(concat!(env!("EDEL_SOURCE"), "/docs/guide/scripts.md"));

/// What a skill is for, by which an agent decides to read it.
const SKILL_ABOUT: &str = "How to look at and change an Edel OS computer safely with the edel command. Use it before changing a setting, an add-on, an app or the version of Edel OS, or when /etc/os-release says ID=edel.";

/// How an agent works on this system, the same words in both files. Every
/// command in it is one the command table has, which a test checks.
const RULES: &str = "\
This computer runs Edel OS. Its system files are read-only and change only as a whole, with an update, so commands from other systems (`apt`, `dnf`, `systemctl`, files edited in `/usr` or `/etc`) do not apply. One command, `edel`, looks at the system and changes it.

1. **Look first.** `edel status --toml`, `edel settings get --toml` and `edel addon list --toml` print the state in a form that stays the same.
2. **Change settings only with** `edel settings set KEY=VALUE`, never by editing the settings file or a file of the system. `edel settings get` lists the keys with their values.
3. **Show the change before you make it.** `edel settings diff` shows what `edel settings apply` would do; `edel update`, `edel rollback` and `edel factory-reset` take `--plan`. Show the person what it says.
4. **Leave the yes to the person.** Never answer a question or type a password for them, and never add `--yes` they did not ask for.
5. **Undo.** `edel settings reset KEY` gives a setting back to the release, and `edel rollback` starts the version before the last update.
6. **Read the exit status, not the words.** 0 is done; the others are in `commands.md`. Messages are translated and may be reworded.

A change of the whole system needs an administrator: `doas edel COMMAND`. Apps come from Flathub with `apps.installed`, and tools for development belong in a container, not in the system.
";

/// Where the full guide lies, from the folder both files name.
fn index() -> String {
    format!(
        "\nThe full guide for this version is in `{dir}`: `commands.md` (every command, and whether it changes anything), `settings.md` (every setting, with its default) and `scripts.md` (what `--toml` prints).\n",
        dir = places::GUIDE_DIR
    )
}

/// The guide's files, each with its place under `places::GUIDE_DIR`.
pub fn files() -> [(&'static str, String); 5] {
    [
        ("commands.md", commands()),
        (
            "settings.md",
            format!(
                "# Settings\n\nEvery key of the settings file, under the page of the Settings app that shows it. Read one with `edel settings get KEY` and change it with `edel settings set KEY=VALUE`.\n\n{}",
                key_help::settings_markdown()
            ),
        ),
        ("scripts.md", SCRIPTS.to_string()),
        ("AGENTS.md", format!("# Edel OS\n\n{RULES}{}", index())),
        (
            "skills/edel-os/SKILL.md",
            format!(
                "---\nname: edel-os\ndescription: {SKILL_ABOUT}\n---\n\n# Edel OS\n\n{RULES}{}",
                index()
            ),
        ),
    ]
}

/// One line of help text, its `|` escaped for a table cell.
fn cell(text: impl ToString) -> String {
    text.to_string()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

/// `edel NAME ARGS`: the command line a person types.
fn usage(path: &str, cmd: &clap::Command) -> String {
    let mut line = path.to_string();
    for arg in cmd.get_positionals().filter(|a| !a.is_hide_set()) {
        let name = arg.get_value_names().and_then(|n| n.first()).map_or_else(
            || arg.get_id().to_string().to_uppercase(),
            |n| n.to_string(),
        );
        let required = arg.is_required_set();
        let name = if matches!(arg.get_action(), clap::ArgAction::Append) {
            format!("{name}...")
        } else {
            name
        };
        line.push_str(&if required {
            format!(" {name}")
        } else {
            format!(" [{name}]")
        });
    }
    if cmd.get_opts().any(|a| !a.is_hide_set()) {
        line.push_str(" [OPTIONS]");
    }
    line
}

/// The reference for `cmd`, called `path`, and for its subcommands.
fn describe(path: &str, cmd: &clap::Command, depth: usize, out: &mut String) {
    let subcommands: Vec<&clap::Command> =
        cmd.get_subcommands().filter(|c| !c.is_hide_set()).collect();
    if depth > 0 {
        let hashes = "#".repeat(depth + 1);
        out.push_str(&format!("\n{hashes} `{}`\n\n", usage(path, cmd)));
        if let Some(about) = cmd.get_about() {
            out.push_str(&format!("{}.\n", cell(about)));
        }
        if let Some(effect) = path.strip_prefix("edel ").and_then(effects::of) {
            out.push_str(&format!("\n{}\n", effect.line()));
        }
        let args: Vec<&clap::Arg> = cmd.get_arguments().filter(|a| !a.is_hide_set()).collect();
        if !args.is_empty() {
            out.push_str("\n| | What it does |\n|---|---|\n");
            for arg in args {
                let value = arg
                    .get_value_names()
                    .and_then(|n| n.first())
                    .map(|n| n.to_string());
                let name = match (arg.get_long(), value) {
                    (Some(long), Some(value)) if arg.get_action().takes_values() => {
                        format!("--{long} {value}")
                    }
                    (Some(long), _) => format!("--{long}"),
                    (None, Some(value)) => value,
                    (None, None) => arg.get_id().to_string().to_uppercase(),
                };
                let help = arg.get_help().map(cell).unwrap_or_default();
                out.push_str(&format!("| `{name}` | {help} |\n"));
            }
        }
    }
    for sub in subcommands {
        describe(&format!("{path} {}", sub.get_name()), sub, depth + 1, out);
    }
}

/// The command reference (M8.10a), written from the command table, so the
/// page says what `--help` says.
pub fn commands() -> String {
    let cli = crate::cli_command();
    let mut out = String::from(
        "# Commands\n\n\
         `edel` is the one tool of Edel OS: it updates and rolls back the system, \
         applies and describes the settings file, installs Edel OS on a disk and \
         reports on the hardware. Each command below says what `edel COMMAND --help` \
         says. Commands that change the machine need root: an administrator runs \
         them with `doas edel COMMAND`, and some ask the administrator's \
         password first, as `edel rollback` does (roadmap M6.5). Each says whether \
         it changes anything; `--plan` shows a change without making it.\n\n\
         | Command | What it does |\n|---|---|\n",
    );
    for sub in cli.get_subcommands().filter(|c| !c.is_hide_set()) {
        let name = format!("edel {}", sub.get_name());
        let about = sub.get_about().map(cell).unwrap_or_default();
        out.push_str(&format!("| `{name}` | {about} |\n"));
    }
    out.push_str(
        "\n## Exit statuses\n\nWhat a command ends with, for scripts (`echo $?`).\n\n\
         | Status | Means |\n|---|---|\n",
    );
    for (code, means) in exit::ALL {
        out.push_str(&format!("| {code} | {means} |\n"));
    }
    describe("edel", &cli, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command `text` names in backquotes, without its arguments.
    fn named(text: &str) -> Vec<String> {
        text.split('`')
            .skip(1)
            .step_by(2)
            .filter_map(|code| code.strip_prefix("edel "))
            .map(|line| {
                line.split(' ')
                    .take_while(|word| word.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
                    .take_while(|word| !word.starts_with("--"))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    #[test]
    fn the_agents_files_name_only_commands_edel_has() {
        let table = crate::cli_command();
        let files = files();
        for name in ["AGENTS.md", "skills/edel-os/SKILL.md"] {
            let (_, text) = files.iter().find(|(n, _)| *n == name).unwrap();
            let commands = named(text);
            assert!(commands.len() > 8, "{name} names {commands:?}");
            for command in commands {
                let mut at = &table;
                for word in command.split(' ') {
                    at = at
                        .find_subcommand(word)
                        .unwrap_or_else(|| panic!("{name} names edel {command}"));
                }
            }
            assert!(text.contains(places::GUIDE_DIR) && text.contains(RULES));
        }
    }

    /// The skill opens as the Agent Skills format asks: its folder's name
    /// and one line saying when to use it, 1024 characters at most.
    #[test]
    fn the_skill_has_the_head_agents_read() {
        let (at, text) = files().into_iter().last().unwrap();
        assert_eq!(at, "skills/edel-os/SKILL.md");
        assert!(text.starts_with("---\nname: edel-os\ndescription: "));
        assert!(SKILL_ABOUT.len() <= 1024 && !SKILL_ABOUT.contains([':', '\n']));
    }

    /// The files link only to each other, so they read well where they lie.
    #[test]
    fn the_guide_links_only_to_itself() {
        let files = files();
        for (name, text) in &files {
            for link in text.split("](").skip(1) {
                let to = link.split([')', '#']).next().unwrap_or_default();
                assert!(
                    files.iter().any(|(n, _)| *n == to),
                    "{name} links to {to:?}, which is not in the guide"
                );
            }
        }
    }
}
