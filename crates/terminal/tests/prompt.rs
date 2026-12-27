//! The prompt bar (`features/terminal/etc/bash/edel-prompt.sh`) in a real
//! bash: when it is drawn, and whose prompt it leaves alone.

use std::process::Command;

/// What `script` prints in a bash that has read the prompt's file as the
/// system does: `prompt` draws one, `shown` prints it as a person sees it.
fn bash(setup: &str, script: &str) -> String {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../features/terminal/etc/bash/edel-prompt.sh"
    );
    let home = std::env::temp_dir().join(format!(
        "edel-prompt-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(home.join("garden/.git")).unwrap();
    std::fs::write(home.join("garden/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let whole = format!(
        r#"PS1='\h:\w\$ '; COLUMNS=120; cd "$HOME/garden"
{setup}
. '{file}'
edel() {{ echo "$bar_is"; }}
prompt() {{ __edel_prompt >/dev/null; }}
shown() {{ local p=${{PS1@P}}; p=${{p//[$'\001\002']}}; printf '%s\n' "$p" | sed 's/\x1b\][^\x07]*\x07//g; s/\x1b\[[0-9;]*m//g'; }}
{script}"#
    );
    let out = Command::new("bash")
        .args(["--norc", "--noprofile", "-c", &whole])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("TERM", "xterm-256color")
        .env("LC_ALL", "C.UTF-8")
        .output()
        .expect("bash");
    std::fs::remove_dir_all(&home).unwrap();
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

const PERSON: char = '\u{f007}';
const FOLDER: char = '\u{f07c}';
const BRANCH: char = '\u{f418}';

#[test]
fn the_bar_names_the_folder_and_the_branch() {
    let shown = bash("", "prompt; shown");
    assert!(shown.contains(&format!("{FOLDER} ~/garden")), "{shown}");
    assert!(shown.contains(&format!("{BRANCH} main")), "{shown}");
    assert!(shown.contains(PERSON), "{shown}");
    // What is typed has the next line to itself.
    assert!(shown.ends_with("\n❯ \n"), "{shown}");
}

#[test]
fn a_narrow_terminal_keeps_what_matters_most() {
    // The bar must never be wider than the line it is on.
    let of = |columns| {
        let shown = bash(&format!("COLUMNS={columns}"), "prompt; shown");
        let bar = shown.lines().next().unwrap().to_string();
        assert!(bar.chars().count() < columns, "{columns}: {bar}");
        bar
    };
    assert!(!of(25).contains(PERSON) && of(25).contains(BRANCH));
    assert!(!of(20).contains(BRANCH) && of(20).contains(FOLDER));
}

#[test]
fn its_colours_are_the_same_everywhere_and_near_where_only_sixteen_are() {
    let raw = "prompt; printf '%s' \"$PS1\"";
    let whole = bash("COLORTERM=truecolor", raw);
    assert!(whole.contains("48;2;"), "{whole}");
    let few = bash("", raw);
    assert!(few.contains("[33;42m") && !few.contains(";2;"), "{few}");
}

#[test]
fn the_switch_makes_it_a_plain_line() {
    let shown = bash("bar_is=false", "prompt; shown");
    assert!(shown.ends_with(":~/garden (main) ❯ \n"), "{shown}");
    assert!(!shown.contains(FOLDER), "{shown}");
}

#[test]
fn no_shapes_where_no_font_can_draw_them() {
    for setup in [
        "SSH_CONNECTION=there",
        "TERM=linux",
        "TERM=vt100",
        "LC_ALL=C",
    ] {
        let shown = bash(setup, "prompt; shown");
        assert!(shown.is_ascii() && shown.contains("~/garden"), "{shown}");
    }
}

#[test]
fn a_persons_own_prompt_stays() {
    for (setup, script) in [
        ("PS1='mine> '", "prompt; prompt; shown"),
        ("", "prompt; PS1='mine> '; prompt; prompt; shown"),
    ] {
        assert_eq!(bash(setup, script), "mine> \n");
    }
}

#[test]
fn what_a_tool_writes_beside_the_bar_stays_beside_it() {
    // Python's environments put their name before it and take it off again.
    let shown = bash(
        "",
        r#"prompt; old=$PS1; PS1="(venv) $PS1"; prompt; prompt; shown
           PS1=$old; echo 'ref: refs/heads/other' >.git/HEAD; prompt; shown"#,
    );
    // Every other line is the one to type on.
    let lines: Vec<&str> = shown.lines().step_by(2).collect();
    assert!(lines[0].starts_with("(venv) "), "{shown}");
    assert_eq!(lines[0].matches(BRANCH).count(), 1, "{shown}");
    assert!(!lines[1].contains("venv"), "{shown}");
    assert!(lines[1].contains(&format!("{BRANCH} other")), "{shown}");
}

#[test]
fn a_code_editor_that_wraps_the_bar_does_not_stop_it() {
    // As VS Code's shell integration does after every prompt.
    let shown = bash(
        "",
        r#"wrap() { [[ $__vsc_custom_PS1 == "$PS1" ]] || { __vsc_original_PS1=$PS1; __vsc_custom_PS1="<$PS1>"; PS1=$__vsc_custom_PS1; }; }
           for i in 1 2 3; do prompt; wrap; done; shown"#,
    );
    assert!(shown.contains(FOLDER), "{shown}");
    assert_eq!(shown.matches('<').count(), 1, "{shown}");
}
