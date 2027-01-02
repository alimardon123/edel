//! What a default app's first download takes from this computer itself
//! (roadmap M10.37). Most of our apps' libraries are Alpine's, the same
//! files byte for byte as the desktop's own below `/usr`, so they are
//! copied into the default apps' store before Flatpak fetches the rest.
//!
//! Our store names them in one commit, the ref [`LIST`]
//! (`ci/alpine-apps/seed.sh`): a flat folder, each file named by its place
//! below `/usr`. This puts the computer's files of those places in the
//! store, where OSTree keeps a file under its own checksum, so a file that
//! differs is never taken for the store's; then it takes the commit itself,
//! which fetches only the ones that differed. The libraries come as the
//! pack made from that commit (`ci/alpine-apps/pack.sh`). Everything stays
//! checked against the store's signature, and when any of it fails the
//! whole pack is downloaded as before.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// The ref of our store that names the files the desktop holds too.
const LIST: &str = "seed/x86_64";
/// The computer's own files in the store, until the apps are installed.
const MINE: &str = "edel-own-files";
/// A system this far from the store's list, one file in so many differing,
/// downloads the whole pack instead: each file that differs is a request.
const FEW: usize = 4;

/// The files lent to the store in `repo`; [`OwnFiles::take_back`] once the
/// libraries are installed.
pub(crate) struct OwnFiles {
    repo: String,
    remote: String,
}

/// A file of the list: its checksum in OSTree and its place below `/usr`.
#[derive(Debug, PartialEq)]
struct Listed {
    sum: String,
    place: String,
}

/// The files of `ostree ls -C`'s lines: mode, owner, group, size, checksum
/// and name.
fn listed(text: &str) -> Vec<Listed> {
    text.lines()
        .filter(|line| line.starts_with('-'))
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let sum = words.nth(4)?.to_string();
            let place = words.next()?.trim_start_matches('/').replace('%', "/");
            // One of ours never leaves /usr, whoever wrote the list.
            let inside = !place.split('/').any(|part| part.is_empty() || part == "..");
            (inside && sum.len() == 64).then_some(Listed { sum, place })
        })
        .collect()
}

impl OwnFiles {
    fn ostree(&self, args: &[&str]) -> Command {
        let mut command = Command::new("ostree");
        command.arg(format!("--repo={}", self.repo)).args(args);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn done(&self, args: &[&str]) -> Result<()> {
        let out = self
            .ostree(args)
            .stderr(Stdio::piped())
            .output()
            .context("could not start ostree")?;
        if !out.status.success() {
            bail!("ostree: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    }

    fn files(&self, commit: &str) -> Result<Vec<Listed>> {
        let out = self
            .ostree(&["ls", "-C", "-R", commit])
            .stdout(Stdio::piped())
            .output()
            .context("could not start ostree")?;
        if !out.status.success() {
            bail!("ostree could not list {commit}");
        }
        Ok(listed(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Puts the files below `usr` that `remote` lists into the store in
    /// `repo`, and takes the rest of the list from `remote`.
    pub(crate) fn lend(repo: &Path, remote: &str, usr: &Path) -> Result<OwnFiles> {
        let lent = OwnFiles {
            repo: repo.display().to_string(),
            remote: remote.to_string(),
        };
        // What fails half way is taken back too.
        match lent.put(usr) {
            Ok(()) => Ok(lent),
            Err(err) => {
                lent.take_back();
                Err(err)
            }
        }
    }

    fn put(&self, usr: &Path) -> Result<()> {
        let list = format!("{}:{LIST}", self.remote);
        // A place no file has: the folder comes, its files do not.
        self.done(&["pull", "--subpath=/none", &self.remote, LIST])?;
        let wanted = self.files(&list)?;
        if wanted.is_empty() {
            bail!("the store lists no files");
        }
        let have: String = wanted
            .iter()
            .filter(|file| usr.join(&file.place).is_file())
            .map(|file| format!("{}\n", file.place))
            .collect();
        let mut tar = Command::new("tar")
            .arg("-C")
            .arg(usr)
            .args(["-cf", "-", "-T", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("could not start tar")?;
        let packed = tar.stdout.take().context("tar has no output")?;
        let mut names = tar.stdin.take().context("tar has no input")?;
        // tar reads every name before it writes.
        let told = std::thread::spawn(move || names.write_all(have.as_bytes()));
        let committed = self
            .ostree(&[
                "commit",
                &format!("--branch={MINE}"),
                "--tree=tar=/dev/stdin",
                "--tar-autocreate-parents",
                "--owner-uid=0",
                "--owner-gid=0",
            ])
            .stdin(packed)
            .status()
            .context("could not start ostree")?;
        let _ = told.join();
        if !tar.wait()?.success() || !committed.success() {
            bail!("the computer's own files could not be put into the apps' store");
        }
        let mine: BTreeSet<String> = self.files(MINE)?.into_iter().map(|file| file.sum).collect();
        let lacking = wanted.iter().filter(|f| !mine.contains(&f.sum)).count();
        if lacking > wanted.len() / FEW {
            bail!("{lacking} of {} files differ", wanted.len());
        }
        self.done(&["pull", &self.remote, LIST])
    }

    /// Takes the list and the computer's files out of the store again; the
    /// ones the apps' libraries use stay, as theirs.
    pub(crate) fn take_back(&self) {
        let list = format!("{}:{LIST}", self.remote);
        for name in [list.as_str(), MINE] {
            let Ok(out) = self
                .ostree(&["rev-parse", name])
                .stdout(Stdio::piped())
                .output()
            else {
                continue;
            };
            let commit = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !out.status.success() || commit.is_empty() {
                continue;
            }
            let gone = self
                .done(&["refs", "--delete", name])
                .and_then(|()| self.done(&["prune", &format!("--delete-commit={commit}")]));
            if let Err(err) = gone {
                eprintln!("warning: {name} stays in the apps' store: {err:#}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_gives_each_file_its_place_and_none_outside_usr() {
        let sum = "a".repeat(64);
        let text = format!(
            "d00755 0 0      0 {sum} {sum} /\n\
             -00755 0 0  20000 {sum} /lib%libc.so\n\
             -00644 0 0  20000 {sum} /..%etc%shadow\n\
             -00644 0 0  20000 short /share%x\n\
             l00777 0 0      0 {sum} /lib%link -> libc.so\n"
        );
        let place = "lib/libc.so".to_string();
        assert_eq!(listed(&text), [Listed { sum, place }]);
    }
}
