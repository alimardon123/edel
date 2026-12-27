//! PDF files joined by `qpdf`, which copies their pages as they are.

use std::fs::File;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use crate::disk::{Progress, Why, ending};
use crate::pack;

const TOOL: &str = "qpdf";

/// Whether this machine has the tool.
pub fn there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| pack::has(TOOL))
}

pub fn is(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    ending(name).eq_ignore_ascii_case(b".pdf")
}

/// Writes all pages of `what`, in that order, into the empty file `to`. The
/// paths are whole, so none can be taken for an option. It says them to us:
/// Ubuntu lets the tool itself write only to names that end as a PDF's do.
pub fn join(what: &[PathBuf], mut to: File, progress: &Progress) -> Result<(), Why> {
    let mut tool = Command::new(TOOL);
    // Many files are a little wrong and read well all the same.
    tool.args(["--warning-exit-0", "--no-warn", "--empty", "--pages"]);
    tool.args(what).args(["--", "-"]);
    let (mut says, out) = std::io::pipe().map_err(pack::why)?;
    let write = std::thread::spawn(move || std::io::copy(&mut says, &mut to));
    let done = pack::run(tool, Some(OwnedFd::from(out).into()), None, 0, progress);
    // A full disk is told here; the tool only sees that nobody listens.
    let written = write.join().map_err(|_| Why::Broken)?;
    written.map_err(pack::why)?;
    done.map(drop)
}
