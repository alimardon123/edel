//! PDF files joined by `qpdf`, which copies their pages as they are.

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

/// Writes all pages of `what`, in that order, into the new file `to`. The
/// paths are whole, so none can be taken for an option.
pub fn join(what: &[PathBuf], to: &Path, progress: &Progress) -> Result<(), Why> {
    let mut tool = Command::new(TOOL);
    // Many files are a little wrong and read well all the same.
    tool.args(["--warning-exit-0", "--no-warn", "--empty", "--pages"]);
    tool.args(what).arg("--").arg(to);
    pack::run(tool, None, None, 0, progress).map(drop)
}
