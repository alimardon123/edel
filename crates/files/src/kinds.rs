//! What kind a file is, by the end of its name: the word for it, its icon in
//! the icon theme, and whether a preview can show it.

use std::path::Path;

use edel::i18n::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    Picture,
    Video,
    Sound,
    Document,
    Sheet,
    Slides,
    Text,
    Code,
    Archive,
    Font,
    Web,
    Other,
}

/// The ends of names of each kind, in small letters.
const ENDS: &[(Kind, &[&str])] = &[
    (
        Kind::Picture,
        &[
            "jpg", "jpeg", "png", "gif", "webp", "avif", "heic", "svg", "bmp", "tif", "tiff",
            "ico", "raw", "jxl",
        ],
    ),
    (
        Kind::Video,
        &[
            "mp4", "mkv", "webm", "mov", "avi", "m4v", "mpg", "mpeg", "ogv",
        ],
    ),
    (
        Kind::Sound,
        &[
            "mp3", "flac", "ogg", "opus", "wav", "m4a", "aac", "mid", "midi",
        ],
    ),
    (
        Kind::Document,
        &["pdf", "odt", "doc", "docx", "rtf", "epub", "ps", "djvu"],
    ),
    (Kind::Sheet, &["ods", "xls", "xlsx", "csv", "tsv"]),
    (Kind::Slides, &["odp", "ppt", "pptx"]),
    (
        Kind::Text,
        &["txt", "md", "log", "tex", "org", "rst", "srt"],
    ),
    (
        Kind::Code,
        &[
            "rs", "py", "sh", "c", "h", "cpp", "js", "ts", "go", "java", "toml", "json", "yaml",
            "yml", "xml", "css", "ini", "conf", "lua", "rb", "diff", "patch",
        ],
    ),
    (
        Kind::Archive,
        &[
            "zip", "gz", "xz", "zst", "bz2", "tar", "7z", "rar", "tgz", "deb", "rpm", "apk", "iso",
            "img",
        ],
    ),
    (Kind::Font, &["ttf", "otf", "woff", "woff2"]),
    (Kind::Web, &["html", "htm", "webloc", "url"]),
];

impl Kind {
    pub fn of(name: &Path) -> Kind {
        let Some(end) = name.extension().and_then(|end| end.to_str()) else {
            return Kind::Other;
        };
        let is = |one: &&str| end.eq_ignore_ascii_case(one);
        let found = ENDS.iter().find(|(_, ends)| ends.iter().any(&is));
        found.map_or(Kind::Other, |(kind, _)| *kind)
    }

    /// The icon theme's name for it.
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::Picture => "image-x-generic",
            Kind::Video => "video-x-generic",
            Kind::Sound => "audio-x-generic",
            Kind::Document => "x-office-document",
            Kind::Sheet => "x-office-spreadsheet",
            Kind::Slides => "x-office-presentation",
            Kind::Text | Kind::Other => "text-x-generic",
            Kind::Code => "text-x-script",
            Kind::Archive => "package-x-generic",
            Kind::Font => "font-x-generic",
            Kind::Web => "text-html",
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Kind::Folder => tr("Folder"),
            Kind::Picture => tr("Picture"),
            Kind::Video => tr("Video"),
            Kind::Sound => tr("Sound"),
            Kind::Document => tr("Document"),
            Kind::Sheet => tr("Spreadsheet"),
            Kind::Slides => tr("Slides"),
            Kind::Text => tr("Text"),
            Kind::Code => tr("Code"),
            Kind::Archive => tr("Archive"),
            Kind::Font => tr("Font"),
            Kind::Web => tr("Web page"),
            Kind::Other => tr("File"),
        }
    }
}

/// A size as people read it.
pub fn size(bytes: u64) -> String {
    const STEPS: [&str; 4] = ["kB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return edel::i18n::trf("{n} bytes", &[("n", &bytes.to_string())]);
    }
    let mut n = bytes as f64 / 1000.0;
    let mut step = 0;
    while n >= 999.95 && step + 1 < STEPS.len() {
        n /= 1000.0;
        step += 1;
    }
    format!("{n:.1} {}", STEPS[step])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_told_by_the_end_of_the_name() {
        assert_eq!(Kind::of(Path::new("a/Lake.JPG")), Kind::Picture);
        assert_eq!(Kind::of(Path::new("backup.tar.gz")), Kind::Archive);
        assert_eq!(Kind::of(Path::new("README")), Kind::Other);
        assert_eq!(Kind::of(Path::new(".bashrc")), Kind::Other);
    }

    #[test]
    fn sizes_read_as_people_write_them() {
        assert_eq!(size(2), "2 bytes");
        assert_eq!(size(413_100), "413.1 kB");
        assert_eq!(size(999_960), "1.0 MB");
        assert_eq!(size(2_500_000_000), "2.5 GB");
    }
}
