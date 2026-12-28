//! What other apps and the person's own scripts offer for files: one plain
//! file each, in the form Nemo reads, so what is there already works here
//! too. Nothing of it runs inside this app: a press starts the program it
//! names, with the files as its arguments.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::disk::ending;
use crate::pack;

/// Below each folder that holds what apps share.
const FOLDER: &str = "nemo/actions";
const END: &str = "nemo_action";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Action {
    /// May hold a `%f` or the like too.
    name: String,
    words: Vec<String>,
    many: Many,
    /// Endings in small letters, `any`, `dir`, `none` or `nodirs`.
    endings: Vec<String>,
    kinds: Vec<String>,
    terminal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Many {
    One,
    Several,
    Some,
    /// A press beside the files.
    None,
    #[default]
    Any,
    Just(usize),
}

/// What an action is for: the files chosen and the folder they are in.
pub struct On<'a> {
    pub over: &'a Path,
    pub files: &'a [PathBuf],
}

/// Those that fit, by name. What was changed or added counts at once, as
/// they are read each time they are asked for.
pub fn fitting(on: &On<'_>) -> Vec<Action> {
    let dirs = edel::apps::data_dirs();
    let mut all = read_all(dirs.iter().map(|dir| dir.join(FOLDER)));
    all.retain(|one| one.fits_number(on.files.len()));
    let folders: Vec<bool> = on.files.iter().map(|one| one.is_dir()).collect();
    // Asked for only where one wants to know, as that takes a moment.
    let kinds = match all.iter().any(|one| !one.kinds.is_empty()) {
        true => crate::opens::kinds(on.files),
        false => Vec::new(),
    };
    all.retain(|one| one.fits(on.files, &folders, &kinds));
    all.sort_by_key(|one| one.name.to_lowercase());
    all
}

/// The first of a name counts: the person's own comes before the system's.
fn read_all(folders: impl Iterator<Item = PathBuf>) -> Vec<Action> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for folder in folders {
        for one in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = one.path();
            if path.extension() != Some(OsStr::new(END)) || !seen.insert(one.file_name()) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            all.extend(read(&text, &folder, &language()));
        }
    }
    all
}

/// `de` of `de_DE.UTF-8`.
fn language() -> String {
    let all = ["LC_ALL", "LC_MESSAGES", "LANG"];
    let set = all.iter().filter_map(|name| std::env::var(name).ok());
    let first = set.into_iter().find(|value| !value.is_empty());
    let first = first.unwrap_or_default();
    first
        .split(['_', '.', '@'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// None where it is switched off, lacks a program, or asks for something not
/// known here: better no row than one that does the wrong thing.
fn read(text: &str, folder: &Path, language: &str) -> Option<Action> {
    let mut one = Action::default();
    let (mut own_name, mut exec, mut inside) = (None, None, false);
    let own = format!("Name[{language}]");
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Nemo Action]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let list = || {
            let all = value.split(';').map(str::trim);
            all.filter(|one| !one.is_empty()).map(str::to_owned)
        };
        match key {
            "Active" if value == "false" => return None,
            "Name" => one.name = plain(value),
            "Exec" => exec = Some(value),
            "Selection" => {
                one.many = match value.to_ascii_lowercase().as_str() {
                    "s" | "single" => Many::One,
                    "m" | "multiple" => Many::Several,
                    "notnone" => Many::Some,
                    "none" => Many::None,
                    "any" => Many::Any,
                    number => Many::Just(number.parse().ok()?),
                }
            }
            "Extensions" => one.endings = list().map(|one| one.to_lowercase()).collect(),
            "Mimetypes" => one.kinds = list().collect(),
            "Dependencies" => {
                let there = |one: String| match one.strip_prefix('!') {
                    Some(one) => !is_there(one),
                    None => is_there(&one),
                };
                if !list().all(there) {
                    return None;
                }
            }
            "Terminal" => one.terminal = value == "true",
            // Each file is an argument of its own here, so nothing is lost.
            "Quote" | "EscapeSpaces" | "Comment" | "Icon-Name" | "Stock-Id" => {}
            "UriScheme" if value == "file" => {}
            "Conditions" | "UriScheme" | "Locations" | "Files" | "Separator"
                if !value.is_empty() =>
            {
                return None;
            }
            _ if key == own => own_name = Some(plain(value)),
            _ => {}
        }
    }
    one.name = own_name.unwrap_or(one.name);
    let mut exec = exec?;
    // A program that lies beside the file.
    let beside = exec
        .strip_prefix('<')
        .and_then(|rest| rest.rsplit_once('>'));
    if let Some((inner, _)) = beside {
        exec = inner;
    }
    one.words = split(exec)?;
    let first = one.words.first_mut()?;
    if beside.is_some() {
        *first = folder.join(&*first).to_str()?.to_owned();
    }
    let fits = !one.endings.is_empty() || !one.kinds.is_empty();
    let done = fits && !one.name.is_empty() && is_there(&one.words[0]) && !one.is_risky();
    done.then_some(one)
}

fn is_there(program: &str) -> bool {
    match program.starts_with('/') {
        true => Path::new(program).exists(),
        false => pack::has(program),
    }
}

/// One line of it, with the escapes a key file knows undone.
fn plain(value: &str) -> String {
    let mut out = String::new();
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => match letters.next() {
                Some('\\') | None => out.push('\\'),
                Some(_) => out.push(' '),
            },
            letter => out.push(letter),
        }
    }
    out
}

/// The words as a shell would split them, `%` codes left in; None where a
/// quote does not end.
fn split(exec: &str) -> Option<Vec<String>> {
    let (mut all, mut word) = (Vec::new(), None::<String>);
    let mut quote = None;
    let mut letters = exec.chars();
    while let Some(letter) = letters.next() {
        match (quote, letter) {
            (Some(end), letter) if letter == end => quote = None,
            (None, '"' | '\'') => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            (None | Some('"'), '\\') => word.get_or_insert_default().push(letters.next()?),
            (None, letter) if letter.is_whitespace() => all.extend(word.take()),
            (_, letter) => word.get_or_insert_default().push(letter),
        }
    }
    all.extend(word);
    quote.is_none().then_some(all)
}

impl Action {
    /// A file's name inside a line for a shell would be read as a part of
    /// that line: a file somebody sent could run what it likes.
    fn is_risky(&self) -> bool {
        let shell = |word: &String| {
            let program = word.rsplit('/').next().unwrap_or_default();
            let program = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
            let known = [
                "sh", "ash", "bash", "dash", "fish", "ksh", "zsh", "busybox", "node", "perl",
                "python", "ruby",
            ];
            known.contains(&program)
        };
        let runs = self.words.iter().any(shell);
        runs && self.words.windows(2).any(|two| {
            let code = two[0].starts_with('-') && !two[0].starts_with("--");
            code && two[0].ends_with(['c', 'e']) && two[1].replace("%%", "").contains('%')
        })
    }

    fn fits_number(&self, files: usize) -> bool {
        match self.many {
            Many::One => files == 1,
            Many::Several => files > 1,
            Many::Some => files > 0,
            Many::None => files == 0,
            Many::Any => true,
            Many::Just(n) => files == n,
        }
    }

    /// `kinds` are the files', where any action asked for them.
    fn fits(&self, files: &[PathBuf], folders: &[bool], kinds: &[String]) -> bool {
        let by_ending = |(file, folder): (&PathBuf, &bool)| {
            let name = file.file_name().unwrap_or_default();
            let end = String::from_utf8_lossy(ending(name)).to_lowercase();
            let end = end.trim_start_matches('.');
            self.endings.iter().any(|one| match one.as_str() {
                "any" => true,
                "dir" => *folder,
                "nodirs" => !folder,
                "none" => !folder && end.is_empty(),
                one => !folder && end == one,
            })
        };
        let by_kind = |kind: &String| {
            self.kinds.iter().any(|one| match one.strip_suffix('*') {
                Some(start) => kind.starts_with(start),
                None => kind == one,
            })
        };
        if files.is_empty() {
            return true;
        }
        (!self.endings.is_empty() && files.iter().zip(folders).all(by_ending))
            || (kinds.len() == files.len() && !kinds.is_empty() && kinds.iter().all(by_kind))
    }

    /// The words of its row.
    pub fn words(&self, on: &On<'_>) -> String {
        let all = filled(&self.name, on);
        let words = all.join(OsStr::new(" "));
        words.to_string_lossy().replace(char::is_control, " ")
    }

    /// The program and its arguments, to be started in the files' folder.
    pub fn command(&self, on: &On<'_>) -> Command {
        // A file called `-r` must not be read as an option.
        let safe = |word: &str, one: OsString| {
            let odd = word.starts_with('%') && one.as_encoded_bytes().starts_with(b"-");
            match odd {
                true => [OsStr::new("./"), &one].into_iter().collect(),
                false => one,
            }
        };
        let words = self.words.iter();
        let mut all =
            words.flat_map(|word| filled(word, on).into_iter().map(move |one| safe(word, one)));
        let mut command = match self.terminal {
            true => {
                let mut terminal = Command::new("edel-terminal");
                terminal.arg("-e").args(all);
                terminal
            }
            false => {
                let mut command = Command::new(all.next().unwrap_or_default());
                command.args(all);
                command
            }
        };
        command.current_dir(on.over);
        command
    }
}

/// `word` with its codes filled in: one word, or one for each file where it
/// is only the code for all of them.
fn filled(word: &str, on: &On<'_>) -> Vec<OsString> {
    let each = |url: bool| -> Vec<OsString> {
        let all = on.files.iter();
        all.map(|file| match url {
            true => format!("file://{}", crate::places::escaped(file)).into(),
            false => file.clone().into_os_string(),
        })
        .collect()
    };
    match word {
        "%F" => return each(false),
        "%U" => return each(true),
        _ => {}
    }
    let name = |path: Option<&Path>| {
        let name = path.and_then(Path::file_name);
        name.unwrap_or_default().to_owned()
    };
    let first = on.files.first().map(PathBuf::as_path);
    let mut out = OsString::new();
    let mut letters = word.chars();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            out.push(letter.encode_utf8(&mut [0; 4]));
            continue;
        }
        match letters.next() {
            Some('F') => out.push(each(false).join(OsStr::new(" "))),
            Some('U') => out.push(each(true).join(OsStr::new(" "))),
            Some('P') => out.push(on.over),
            Some('f' | 'N') => out.push(name(first)),
            Some('p') => out.push(name(Some(on.over))),
            Some('e') => {
                let name = name(first);
                out.push(Path::new(&name).file_stem().unwrap_or_default());
            }
            Some('%') => out.push("%"),
            // The rest is of a window or a disk, which is not told.
            _ => {}
        }
    }
    vec![out]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(more: &str) -> Option<Action> {
        let text = format!("# one\n[Nemo Action]\nName=Send %f\nName[de]=Sende %f\n{more}");
        read(&text, Path::new("/usr/share/nemo/actions"), "en")
    }

    #[test]
    fn an_action_fits_only_what_it_is_for() {
        let one = made("Exec=true %F\nSelection=s\nExtensions=jpg;PNG;").unwrap();
        let fits = |action: &Action, names: &[&str], folder: bool| {
            let files: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
            let folders = vec![folder; files.len()];
            action.fits_number(files.len()) && action.fits(&files, &folders, &[])
        };
        assert!(fits(&one, &["/a/Lake.JPG"], false) && fits(&one, &["/a/b.png"], false));
        assert!(!fits(&one, &["/a/b.txt"], false) && !fits(&one, &["/a/b.jpg"], true));
        assert!(!fits(&one, &["/a/b.jpg", "/a/c.jpg"], false) && !fits(&one, &[], false));
        let any = made("Exec=true\nSelection=notnone\nExtensions=dir;").unwrap();
        assert!(fits(&any, &["/a", "/b"], true) && !fits(&any, &["/a"], false));
        let kind = made("Exec=true\nMimetypes=image/*;").unwrap();
        let file = [PathBuf::from("/a/b")];
        assert!(kind.fits(&file, &[false], &["image/png".into()]));
        assert!(!kind.fits(&file, &[false], &["text/plain".into()]));
        assert!(!kind.fits(&file, &[false], &[]));
    }

    #[test]
    fn what_is_not_understood_is_left_out() {
        for more in [
            "Exec=true",
            "Extensions=any;",
            "Active=false\nExec=true\nExtensions=any;",
            "Exec=no-such-program-here\nExtensions=any;",
            "Exec=true\nExtensions=any;\nDependencies=no-such-program-here;",
            "Exec=true\nExtensions=any;\nDependencies=!true;",
            "Exec=true\nExtensions=any;\nConditions=removable;",
            "Exec=true \"open\nExtensions=any;",
            "Exec=<beside.sh %F>\nExtensions=any;",
            // A name with a quote in it would be a command there.
            "Exec=sh -c \"echo '%F'\"\nExtensions=any;",
        ] {
            assert_eq!(made(more), None, "{more}");
        }
        let safe = "Exec=sh -c 'echo \"$@\"' sh %F\nExtensions=any;\nDependencies=sh;!no-such-one;";
        assert!(made(safe).is_some());
    }

    #[test]
    fn each_file_stays_one_argument() {
        let files = ["/a b/it's; rm.txt".into(), "/a b/two.txt".into()];
        let on = On {
            over: Path::new("/a b"),
            files: &files,
        };
        let one = made("Exec=true --at=%P \"%F\" '100%%' %e %U\nExtensions=any;").unwrap();
        let command = one.command(&on);
        let args: Vec<_> = command.get_args().map(OsStr::to_string_lossy).collect();
        assert_eq!(
            args,
            [
                "--at=/a b",
                "/a b/it's; rm.txt",
                "/a b/two.txt",
                "100%",
                "it's; rm",
                "file:///a%20b/it%27s%3B%20rm.txt",
                "file:///a%20b/two.txt",
            ]
        );
        assert_eq!(one.words(&on), "Send it's; rm.txt");
        let german = "[Nemo Action]\nName=Send\nName[de]=Sende\nExec=true\nExtensions=any;";
        assert_eq!(read(german, Path::new("/"), "de").unwrap().name, "Sende");
    }
}
