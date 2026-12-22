//! The changes to the system an AI agent proposes (roadmap M8.89, part c1).
//! An agent is a Flatpak app of the `ai-agents` add-on or a command-line
//! agent in a box of its own (`edel-agent-box`, part c2). Neither can run
//! the host's commands, so an agent changes the system only by
//! writing a proposal: the file `config/edel/proposal` in its own folder,
//! which is `~/.var/app/ID/config/edel/proposal` on the host. One
//! assignment per line, as `edel settings set` takes them. `show` prints
//! what the proposal would change, `apply` makes the changes and
//! `throw_away` drops the proposal. The person makes a change only by
//! confirming with their own password (ADR-014: an agent is a guest with
//! limits, and only a person answers a system question).
//!
//! The file is written by an untrusted agent, so root reads it only as
//! described here. The privilege gate asks the password before `apply`
//! runs, and then the digest the person was shown must match the bytes
//! read: the file is read once, hashed and parsed from those same bytes,
//! so what the person saw is what is made. The file must be a plain file
//! in the agent's own folder, not a link, and owned by the person. Lines
//! that reach what an app may do, that give lasting power or that repaint
//! the text the person reads are refused, and a key the desktop follows is
//! the person's own setting, not a change to the system.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use edel::app_permissions;
use edel::i18n::{tr, trf};
use edel::places;
use edel::settings;
use edel::users;

use crate::agent_copy::{self, APPS_IN_HOME};
use crate::machine;

/// The most assignments one proposal may hold.
const MAX_LINES: usize = 64;
/// The most bytes a proposal file may be.
const MAX_BYTES: u64 = 16 * 1024;

/// The file a proposal is read from: the agent's own folder, `id`'s, with
/// `places::AGENT_PROPOSAL` in it.
fn file_in(home: &Path, id: &str) -> PathBuf {
    home.join(APPS_IN_HOME)
        .join(id)
        .join(places::AGENT_PROPOSAL)
}

/// The folder the proposal file must sit in: the part of
/// `places::AGENT_PROPOSAL` before the file name, under `id`'s folder.
fn folder_in(home: &Path, id: &str) -> PathBuf {
    let rel = Path::new(places::AGENT_PROPOSAL)
        .parent()
        .unwrap_or(Path::new(""));
    home.join(APPS_IN_HOME).join(id).join(rel)
}

/// How many folders from `folder` up to `.var` must be real folders and not
/// links: `config/edel`, `config`, `ID`, `app` and `.var`.
const CHAIN: usize = 5;

/// A refusal `edel app proposal` gives: nothing is read or changed.
fn refused(words: String) -> anyhow::Error {
    agent_copy::refused(words)
}

/// Refuses a `folder` that is not a real folder inside the agent's own
/// folder chain: a link anywhere on the way from `.var` to it, or a file.
/// Returns false when the folder is not there at all, and true when it is.
fn own_folder(folder: &Path, path: &Path) -> Result<bool> {
    let meta = match fs::symlink_metadata(folder) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let outside = || {
        refused(trf(
            "{path} is not in the agent's own folder; nothing was read",
            &[("path", &path.display().to_string())],
        ))
    };
    if !meta.is_dir() {
        bail!(outside());
    }
    for dir in folder.ancestors().take(CHAIN) {
        if fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink()) {
            bail!(outside());
        }
    }
    Ok(true)
}

/// Reads the proposal at `path`, once and whole, when there is one.
/// `folder` is the agent's own folder for it, which must be real (see
/// [`own_folder`]); `owner`, when given, must own the file. A file that is
/// missing gives None; a link, a file that is not regular, one bigger than
/// [`MAX_BYTES`] (even if it grew while read) or one of another owner is
/// refused.
fn read_limited(path: &Path, folder: &Path, owner: Option<u32>) -> Result<Option<Vec<u8>>> {
    if !own_folder(folder, path)? {
        return Ok(None);
    }
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            bail!(refused(trf(
                "{path} is a link, not a file the agent wrote; nothing was read",
                &[("path", &path.display().to_string())]
            )))
        }
        Err(e) => return Err(e.into()),
    };
    let meta = file.metadata()?;
    let shown = path.display().to_string();
    if !meta.file_type().is_file() {
        bail!(refused(trf(
            "{path} is not a plain file; nothing was read",
            &[("path", &shown)]
        )));
    }
    if meta.len() > MAX_BYTES {
        bail!(refused(trf(
            "{path} is bigger than {max} bytes; nothing was read",
            &[("path", &shown), ("max", &MAX_BYTES.to_string())]
        )));
    }
    if owner.is_some_and(|uid| meta.uid() != uid) {
        bail!(refused(trf(
            "{path} is not yours; nothing was read",
            &[("path", &shown)]
        )));
    }
    let mut bytes = Vec::new();
    (&mut file).take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        bail!(refused(trf(
            "{path} grew past {max} bytes while it was read; nothing was read",
            &[("path", &shown), ("max", &MAX_BYTES.to_string())]
        )));
    }
    Ok(Some(bytes))
}

/// Splits one assignment line into its key, its operation as written (`=`,
/// `+=` or `-=`) and its value, as `edel settings set` splits them.
fn split(line: &str) -> Option<(&str, &str, &str)> {
    let (left, value) = line.split_once('=')?;
    let left = left.trim();
    let (key, op) = if let Some(key) = left.strip_suffix('+') {
        (key, "+=")
    } else if let Some(key) = left.strip_suffix('-') {
        (key, "-=")
    } else {
        (left, "=")
    };
    Some((key.trim(), op, value.trim()))
}

/// Whether `c` is a bidirectional control, which can repaint the text the
/// person reads.
fn is_bidi(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// The assignment lines of a proposal, trimmed, with blank lines and `#`
/// comments left out. Refuses a proposal that is too long, a line with no
/// `=`, a line holding a control or bidi character, and a key that gives
/// lasting power or reaches what an app may do, which only the person gives.
pub(crate) fn lines(text: &str) -> Result<Vec<String>> {
    let mut kept = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let number = (index + 1).to_string();
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.chars().any(|c| c.is_control() || is_bidi(c)) {
            bail!(refused(trf(
                "line {number} holds a hidden or direction-changing character; nothing was changed",
                &[("number", &number)]
            )));
        }
        let Some((key, _, _)) = split(line) else {
            bail!(refused(trf(
                "line {number} has no =; write KEY=VALUE, such as region.timezone=Asia/Tashkent",
                &[("number", &number)]
            )));
        };
        if key == "system.developer_mode" || key == "users" || key.starts_with("users.") {
            bail!(refused(trf(
                "{key} gives lasting power over the computer, which an agent never proposes; set it yourself if you want it",
                &[("key", key)]
            )));
        }
        if app_permissions::reach_key(key) {
            bail!(refused(trf(
                "{key} sets what an app may reach, which only you give an agent, on its page in Settings' Apps",
                &[("key", key)]
            )));
        }
        kept.push(line.to_string());
        if kept.len() > MAX_LINES {
            bail!(refused(trf(
                "a proposal holds at most {max} changes; ask the agent for fewer",
                &[("max", &MAX_LINES.to_string())]
            )));
        }
    }
    Ok(kept)
}

/// A proposal as it was read: its lines, the digest of the bytes they came
/// from, and whether making it would change the machine.
struct Proposal {
    lines: Vec<String>,
    digest: String,
    changes: bool,
}

/// Checks the bytes of `id`'s proposal against the machine's settings
/// without changing anything. Refuses what `edel settings set` would
/// refuse, and the keys the desktop follows, which are the person's own.
fn checked(id: &str, bytes: &[u8]) -> Result<Proposal> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        bail!(refused(trf(
            "{app}'s proposal is not text; nothing was changed",
            &[("app", id)]
        )));
    };
    let lines = lines(text)?;
    for line in &lines {
        let key = split(line).map(|(key, _, _)| key).unwrap_or_default();
        if machine::desktop_follows(key) {
            bail!(refused(trf(
                "{key} is your own setting, which you change yourself in Settings, not a change to the system",
                &[("key", key)]
            )));
        }
    }
    let changes = machine::would_change(&lines).map_err(|why| {
        refused(trf(
            "{app} proposes a change edel settings set refuses: {why}",
            &[("app", id), ("why", &format!("{why:#}"))],
        ))
    })?;
    Ok(Proposal {
        digest: agent_copy::digest(bytes),
        changes: changes && !lines.is_empty(),
        lines,
    })
}

/// Says that `id`'s proposal changes nothing.
fn no_change(id: &str) {
    println!(
        "{}",
        trf("{app} proposes no change to the system", &[("app", id)])
    );
}

/// Refuses an id that is no AI agent: not of the `ai-agents` add-on, and
/// not a command-line agent's box.
fn check_agent(id: &str) -> Result<()> {
    if !app_permissions::is_agent(&app_permissions::agent_apps(), id) {
        bail!(refused(trf(
            "{app} is not an AI agent of the AI agents add-on or an agent's box, so it proposes nothing",
            &[("app", id)]
        )));
    }
    Ok(())
}

/// Refuses root for the commands that read and drop the person's own
/// proposals: run as root, they would be root's, in root's home.
fn refuse_root() -> Result<()> {
    if users::current() == Some(0) {
        bail!(refused(trf(
            "edel app proposal shows and drops the proposals of the person who runs it; run it as that person, without {as_root}",
            &[("as_root", places::AS_ROOT)]
        )));
    }
    Ok(())
}

/// `edel app proposal ID`: prints the changes the agent proposes, with the
/// value each key has now and the digest that `--apply` takes.
pub(crate) fn show(id: &str) -> Result<()> {
    refuse_root()?;
    agent_copy::check_app(id)?;
    check_agent(id)?;
    let home = agent_copy::home()?;
    let Some(bytes) = read_limited(&file_in(&home, id), &folder_in(&home, id), None)? else {
        no_change(id);
        return Ok(());
    };
    let proposal = checked(id, &bytes)?;
    if !proposal.changes {
        no_change(id);
        return Ok(());
    }
    for line in &proposal.lines {
        let Some((key, op, value)) = split(line) else {
            continue;
        };
        let now = settings::on_machine(key).unwrap_or_else(|| tr("the default").to_string());
        println!(
            "propose {key}{op}{value:?} ({})",
            trf("now {value}", &[("value", &now)])
        );
    }
    println!("digest {}", proposal.digest);
    println!(
        "{}",
        trf(
            "to make these changes, run {as_root} edel app proposal {app} --apply {digest}; it asks your password",
            &[
                ("as_root", places::AS_ROOT),
                ("app", id),
                ("digest", &proposal.digest),
            ]
        )
    );
    Ok(())
}

/// `edel app proposal ID --apply DIGEST`, run as root by doas: makes the
/// changes the agent proposed, if the proposal still holds the bytes that
/// were shown under `digest`. The privilege gate asked the password already.
pub(crate) fn apply(id: &str, digest: &str) -> Result<()> {
    agent_copy::check_app(id)?;
    check_agent(id)?;
    let as_root = places::AS_ROOT;
    let user = std::env::var(places::AS_ROOT_USER).unwrap_or_default();
    if users::current() != Some(0) || user.is_empty() {
        bail!(refused(trf(
            "making an agent's proposal changes the system, so it runs as root; run {as_root} edel app proposal {app} --apply DIGEST",
            &[("as_root", as_root), ("app", id)]
        )));
    }
    let Some(person) = users::read(None).into_iter().find(|p| p.name == user) else {
        bail!(refused(trf(
            "{user} is not a person of this machine; nothing was changed",
            &[("user", &user)]
        )));
    };
    let home = PathBuf::from(&person.home);
    let Some(bytes) = read_limited(&file_in(&home, id), &folder_in(&home, id), Some(person.uid))?
    else {
        bail!(refused(trf(
            "{app} proposes nothing now; nothing was changed",
            &[("app", id)]
        )));
    };
    if agent_copy::digest(&bytes) != digest.trim().to_ascii_lowercase() {
        bail!(refused(trf(
            "{app} changed its proposal after it was shown; look at it again with edel app proposal {app}; nothing was changed",
            &[("app", id)]
        )));
    }
    let proposal = checked(id, &bytes)?;
    if !proposal.changes {
        no_change(id);
        return Ok(());
    }
    machine::set(&proposal.lines)?;
    machine::apply(false)?;
    println!(
        "{}",
        trf("edel app: made the changes {app} proposed", &[("app", id)])
    );
    Ok(())
}

/// `edel app proposal ID --drop`: throws the proposal away, changing nothing
/// else. A link is removed itself, never what it points to.
pub(crate) fn throw_away(id: &str) -> Result<()> {
    refuse_root()?;
    agent_copy::check_app(id)?;
    let home = agent_copy::home()?;
    let file = file_in(&home, id);
    if !own_folder(&folder_in(&home, id), &file)? {
        no_change(id);
        return Ok(());
    }
    match fs::remove_file(&file) {
        Ok(()) => println!(
            "{}",
            trf("{app}'s proposal was thrown away", &[("app", id)])
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => no_change(id),
        Err(e) => return Err(e).context(tr("could not throw the proposal away")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder for one test, named after the test and the process,
    /// removed when the test ends, even on a failure.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("edel-agent-proposal-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn skips_blank_lines_and_comments_and_trims_the_rest() {
        let text = "# a comment\n\n   region.timezone=Asia/Tashkent  \n   # another\n";
        assert_eq!(lines(text).unwrap(), ["region.timezone=Asia/Tashkent"]);
    }

    #[test]
    fn refuses_more_than_the_most_lines() {
        let text = (0..=MAX_LINES)
            .map(|i| format!("apps.installed+=org.example.App{i}\n"))
            .collect::<String>();
        assert!(lines(&text).is_err());
    }

    #[test]
    fn refuses_a_line_without_equals() {
        assert!(lines("region.timezone Asia/Tashkent\n").is_err());
    }

    #[test]
    fn refuses_a_control_or_bidi_character() {
        assert!(lines("region.timezone=Asia/\u{202E}Tashkent\n").is_err());
        assert!(lines("region.timezone=Asia\u{7}/Tashkent\n").is_err());
    }

    #[test]
    fn refuses_the_keys_that_reach_apps_and_give_lasting_power() {
        assert!(lines("apps.folder={ \"x.y.Z\" = \"~/\" }\n").is_err());
        assert!(lines("apps.keys+=x.y.Z\n").is_err());
        assert!(lines(" apps.logins = never\n").is_err());
        assert!(lines("system.developer_mode=true\n").is_err());
        assert!(lines("users.ali.admin=true\n").is_err());
    }

    #[test]
    fn keeps_an_ordinary_setting_and_an_app_addition() {
        let text = "region.timezone=Asia/Tashkent\napps.installed+=org.example.App\n";
        assert_eq!(
            lines(text).unwrap(),
            [
                "region.timezone=Asia/Tashkent",
                "apps.installed+=org.example.App"
            ]
        );
    }

    #[test]
    fn a_missing_proposal_is_none() {
        let scratch = Scratch::new("missing");
        let folder = scratch.0.join("config/edel");
        fs::create_dir_all(&folder).unwrap();
        assert!(
            read_limited(&folder.join("proposal"), &folder, None)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_link_to_a_real_file_is_refused() {
        let scratch = Scratch::new("link");
        let folder = scratch.0.join("config/edel");
        fs::create_dir_all(&folder).unwrap();
        fs::write(scratch.0.join("real"), "region.timezone=UTC\n").unwrap();
        std::os::unix::fs::symlink(scratch.0.join("real"), folder.join("proposal")).unwrap();
        assert!(read_limited(&folder.join("proposal"), &folder, None).is_err());
    }

    #[test]
    fn a_file_of_the_most_bytes_plus_one_is_refused() {
        let scratch = Scratch::new("big");
        let folder = scratch.0.join("config/edel");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("proposal");
        fs::write(&path, vec![b'#'; MAX_BYTES as usize + 1]).unwrap();
        assert!(read_limited(&path, &folder, None).is_err());
    }

    #[test]
    fn a_file_of_our_own_is_read_and_another_owners_is_refused() {
        let scratch = Scratch::new("owner");
        let folder = scratch.0.join("config/edel");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("proposal");
        fs::write(&path, "region.timezone=UTC\n").unwrap();
        let own = users::current().unwrap();
        assert!(read_limited(&path, &folder, Some(own)).unwrap().is_some());
        assert!(read_limited(&path, &folder, Some(own + 1)).is_err());
    }

    #[test]
    fn a_config_folder_that_is_a_link_is_refused() {
        let scratch = Scratch::new("config-link");
        let other = scratch.0.join("other/edel");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("proposal"), "region.timezone=UTC\n").unwrap();
        let app = scratch.0.join("home/.var/app/org.edel.Agent");
        fs::create_dir_all(&app).unwrap();
        std::os::unix::fs::symlink(scratch.0.join("other"), app.join("config")).unwrap();
        let folder = app.join("config/edel");
        assert!(read_limited(&folder.join("proposal"), &folder, None).is_err());
    }

    #[test]
    fn the_digest_of_abc_is_the_known_sha256() {
        assert_eq!(
            agent_copy::digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
