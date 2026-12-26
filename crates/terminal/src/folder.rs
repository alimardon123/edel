//! What the status line and the tabs say about a folder: its short name,
//! its path from home and the Git branch it is on. Read from the files
//! themselves, so no program is started for it.

use std::path::Path;

/// The path as people write it, home as `~`.
pub fn short(dir: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| dir.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => dir.display().to_string(),
    }
}

/// The folder's own name; home is `~`.
pub fn name(dir: &Path, home: Option<&Path>) -> String {
    match dir.file_name() {
        Some(name) if home != Some(dir) => name.to_string_lossy().into_owned(),
        _ => short(dir, home),
    }
}

/// The Git branch `dir` is on, or the start of the commit where it is on
/// none; None outside Git.
pub fn branch(dir: &Path) -> Option<String> {
    let git = dir
        .ancestors()
        .map(|up| up.join(".git"))
        .find(|git| git.exists())?;
    // In a worktree or a submodule `.git` is a file that names the folder.
    let git = match std::fs::read_to_string(&git) {
        Ok(text) => git.parent()?.join(text.strip_prefix("gitdir:")?.trim()),
        Err(_) => git,
    };
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref:") {
        Some(at) => {
            let at = at.trim();
            Some(at.strip_prefix("refs/heads/").unwrap_or(at).to_string())
        }
        None => Some(head.chars().take(7).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_named_as_people_write_it() {
        let home = Some(Path::new("/home/ann"));
        let both = |dir: &str| (short(Path::new(dir), home), name(Path::new(dir), home));
        assert_eq!(both("/home/ann"), ("~".into(), "~".into()));
        assert_eq!(both("/home/ann/a/b"), ("~/a/b".into(), "b".into()));
        assert_eq!(both("/home/anna"), ("/home/anna".into(), "anna".into()));
        assert_eq!(both("/"), ("/".into(), "/".into()));
    }

    #[test]
    fn the_branch_is_read_from_inside_a_worktree_and_with_none_checked_out() {
        let top = std::env::temp_dir().join(format!("edel-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let write = |path: &str, text: &str| {
            let path = top.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        std::fs::create_dir_all(top.join("main/deep/er")).unwrap();
        assert_eq!(branch(&top.join("main/deep")), None);
        write("main/.git/HEAD", "ref: refs/heads/fix/roses\n");
        assert_eq!(branch(&top.join("main/deep/er")).unwrap(), "fix/roses");
        write(
            "main/.git/HEAD",
            "4f1c2aa9d0e1f2a3b4c5d6e7f8091a2b3c4d5e6f\n",
        );
        assert_eq!(branch(&top.join("main")).unwrap(), "4f1c2aa");
        write("tree/.git", "gitdir: ../main/.git/worktrees/tree\n");
        write("main/.git/worktrees/tree/HEAD", "ref: refs/heads/side\n");
        assert_eq!(branch(&top.join("tree")).unwrap(), "side");
        std::fs::remove_dir_all(top).unwrap();
    }
}
