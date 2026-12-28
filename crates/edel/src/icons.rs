//! The shell's own icons (M5.5d): the menu button, the layout toggle, the
//! status area's and the title bar buttons, one SVG file each in
//! `design/icons/`, built into the compositor and shell-ui, so changing one
//! file changes every place that shows it. Each is drawn as a shape in black and coloured by the
//! caller with a token, as GNOME's symbolic icons are.

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

use crate::tokens::Colour;

/// Each icon's name and its file.
pub const BUILT_IN: [(&str, &str); 130] = [
    (
        "menu",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/menu.svg")),
    ),
    (
        "more",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/more.svg")),
    ),
    // Customize, a look's edit (M5.10c7b).
    (
        "edit",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/edit.svg")),
    ),
    // An app with no icon of its own, in the window list (M5.29).
    (
        "app-generic",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/app-generic.svg"
        )),
    ),
    (
        "layout-floating",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/layout-floating.svg"
        )),
    ),
    (
        "layout-tiling",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/layout-tiling.svg"
        )),
    ),
    (
        "minimize",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/minimize.svg")),
    ),
    (
        "maximize",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/maximize.svg")),
    ),
    (
        "restore",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/restore.svg")),
    ),
    (
        "close",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/close.svg")),
    ),
    // Settings' (M5.6a): its pages, its search field, Copy as command,
    // the chosen card, the way back from a page on a narrow window and a
    // value chosen from a few.
    // Settings' sidebar pages that had borrowed icons (M8.21).
    (
        "page-notifications",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-notifications.svg"
        )),
    ),
    (
        "page-shortcuts",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-shortcuts.svg"
        )),
    ),
    (
        "page-default-apps",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-default-apps.svg"
        )),
    ),
    (
        "page-startup",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-startup.svg"
        )),
    ),
    (
        "page-apps",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/page-apps.svg")),
    ),
    (
        "page-location",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-location.svg"
        )),
    ),
    (
        "page-layout",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-layout.svg"
        )),
    ),
    // The Panels, Workspaces and Appearance pages' (M5.2q).
    (
        "page-panels",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-panels.svg"
        )),
    ),
    (
        "page-workspaces",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-workspaces.svg"
        )),
    ),
    (
        "page-appearance",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-appearance.svg"
        )),
    ),
    (
        "page-displays",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-displays.svg"
        )),
    ),
    (
        "page-about",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/page-about.svg")),
    ),
    // Settings' Lock screen page (M5.32c).
    (
        "page-lock-screen",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-lock-screen.svg"
        )),
    ),
    // The Sound page's (M5.7b).
    (
        "page-sound",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/page-sound.svg")),
    ),
    // The Network and Bluetooth pages' (M5.8a), and the padlock of a Wi-Fi
    // network that asks for a password.
    (
        "page-network",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-network.svg"
        )),
    ),
    (
        "page-bluetooth",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-bluetooth.svg"
        )),
    ),
    // Settings' Region page (M6.11): a globe.
    (
        "page-region",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-region.svg"
        )),
    ),
    (
        "lock",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/lock.svg")),
    ),
    // The Power and Users pages' (M5.8b).
    (
        "page-power",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/page-power.svg")),
    ),
    (
        "page-users",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/page-users.svg")),
    ),
    // Settings' installer page, shown on a stick (M6.6a).
    (
        "page-install",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-install.svg"
        )),
    ),
    // The Backup page's clock with an arrow going back (M8.83).
    (
        "page-backup",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-backup.svg"
        )),
    ),
    // The chosen backup disk on that page (M8.84).
    (
        "disk",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/disk.svg")),
    ),
    // The Updates and System pages' (M5.8c).
    (
        "page-updates",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-updates.svg"
        )),
    ),
    (
        "page-system",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-system.svg"
        )),
    ),
    // The Add-ons page's (M7.2b).
    (
        "page-addons",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/page-addons.svg"
        )),
    ),
    // Add (M8.112): the Startup page's Add app and the picker's rows.
    (
        "add",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/add.svg")),
    ),
    (
        "search",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/search.svg")),
    ),
    (
        "copy",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/copy.svg")),
    ),
    (
        "check",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/check.svg")),
    ),
    (
        "back",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/back.svg")),
    ),
    (
        "updown",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/updown.svg")),
    ),
    // The Updates page's big status icons (M5.8d).
    (
        "status-ok",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/status-ok.svg")),
    ),
    (
        "status-sync",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/status-sync.svg"
        )),
    ),
    (
        "status-new",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/status-new.svg")),
    ),
    (
        "status-restart",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/status-restart.svg"
        )),
    ),
    (
        "status-problem",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/status-problem.svg"
        )),
    ),
    // The panel's status area and quick settings (M5.9a): the network by
    // its kind and signal, the volume by its level, the battery and the
    // marks of a charging one, and the tiles' and buttons' own.
    (
        "net-wired",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/net-wired.svg")),
    ),
    (
        "net-wifi-1",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/net-wifi-1.svg")),
    ),
    (
        "net-wifi-2",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/net-wifi-2.svg")),
    ),
    (
        "net-wifi-3",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/net-wifi-3.svg")),
    ),
    (
        "net-offline",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/net-offline.svg"
        )),
    ),
    (
        "airplane",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/airplane.svg")),
    ),
    (
        "volume-muted",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/volume-muted.svg"
        )),
    ),
    (
        "volume-low",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/volume-low.svg")),
    ),
    (
        "volume-medium",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/volume-medium.svg"
        )),
    ),
    (
        "volume-high",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/volume-high.svg"
        )),
    ),
    (
        "brightness",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/brightness.svg")),
    ),
    (
        "battery",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/battery.svg")),
    ),
    (
        "battery-level",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/battery-level.svg"
        )),
    ),
    (
        "battery-bolt",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/battery-bolt.svg"
        )),
    ),
    (
        "moon",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/moon.svg")),
    ),
    // Power: the lock screen's corner button and its menu (M5.10c).
    (
        "power",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/power.svg")),
    ),
    (
        "restart",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/restart.svg")),
    ),
    (
        "person",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/person.svg")),
    ),
    (
        "arrow-right",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/arrow-right.svg"
        )),
    ),
    (
        "caps-lock",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/caps-lock.svg")),
    ),
    (
        "chevron-right",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/chevron-right.svg"
        )),
    ),
    (
        "chevron-down",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/chevron-down.svg"
        )),
    ),
    (
        "chevron-up",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/chevron-up.svg")),
    ),
    (
        "gear",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/gear.svg")),
    ),
    // The game mode pop-up's pill (M7.7).
    (
        "game",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/game.svg")),
    ),
    // The notification centre's and the Do not disturb tile's (M5.9b).
    (
        "bell",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/bell.svg")),
    ),
    // What an app may use (M6.14a), each permission's own; the bell is
    // the notifications'.
    (
        "camera",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/camera.svg")),
    ),
    (
        "location",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/location.svg")),
    ),
    (
        "microphone",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/microphone.svg")),
    ),
    (
        "screenshot",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/screenshot.svg")),
    ),
    (
        "folder",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/folder.svg")),
    ),
    (
        "do-not-disturb",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/do-not-disturb.svg"
        )),
    ),
    // Developer mode in effect, in the panel's status pill (M7.1).
    (
        "developer",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/developer.svg")),
    ),
    (
        "chevron-left",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/chevron-left.svg"
        )),
    ),
    // Now playing's buttons (M5.9d): play, pause and the two track buttons.
    (
        "media-play",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/media-play.svg")),
    ),
    (
        "media-pause",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/media-pause.svg"
        )),
    ),
    (
        "media-previous",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/media-previous.svg"
        )),
    ),
    (
        "media-next",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/media-next.svg")),
    ),
    // The edit mode's parts (M5.10c6c3): the lock screen's clock, date,
    // message, picture and now playing, in its drawer and on its tiles.
    (
        "clock",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/clock.svg")),
    ),
    (
        "calendar",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/calendar.svg")),
    ),
    (
        "message",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/message.svg")),
    ),
    (
        "picture",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/picture.svg")),
    ),
    (
        "music",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/music.svg")),
    ),
    (
        "pin",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/pin.svg")),
    ),
    (
        "unpin",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/unpin.svg")),
    ),
    (
        "window-new",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/window-new.svg")),
    ),
    // The desktop's menu, Open terminal (M8.107).
    (
        "terminal",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/terminal.svg")),
    ),
    // The desktop and file menus (M8.51): the New, paste, view, sort, cut,
    // trash and open rows.
    (
        "plus",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/plus.svg")),
    ),
    // The app menu (M8.110): its favourites and its groups.
    (
        "star",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/star.svg")),
    ),
    (
        "globe",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/globe.svg")),
    ),
    (
        "document",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/document.svg")),
    ),
    (
        "document-new-solid",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/document-new-solid.svg"
        )),
    ),
    (
        "paste",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/paste.svg")),
    ),
    (
        "grid",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/grid.svg")),
    ),
    (
        "sort",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/sort.svg")),
    ),
    (
        "folder-new",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/folder-new.svg")),
    ),
    (
        "folder-new-solid",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/folder-new-solid.svg"
        )),
    ),
    (
        "link",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/link.svg")),
    ),
    (
        "info",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/info.svg")),
    ),
    (
        "cut",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/cut.svg")),
    ),
    (
        "trash",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/trash.svg")),
    ),
    (
        "open",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/open.svg")),
    ),
    (
        "tools",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/tools.svg")),
    ),
    (
        "learning",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/learning.svg")),
    ),
    // The terminal's (M8.117).
    (
        "split-right",
        include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/design/icons/split-right.svg"
        )),
    ),
    (
        "split-down",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/split-down.svg")),
    ),
    (
        "branch",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/branch.svg")),
    ),
    (
        "text-size",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/text-size.svg")),
    ),
    (
        "opacity",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/opacity.svg")),
    ),
    (
        "output",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/output.svg")),
    ),
    // The Files app's places and views (M8.116).
    (
        "home",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/home.svg")),
    ),
    (
        "download",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/download.svg")),
    ),
    (
        "video",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/video.svg")),
    ),
    (
        "list",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/list.svg")),
    ),
    (
        "columns",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/columns.svg")),
    ),
    (
        "tab-new",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/tab-new.svg")),
    ),
    // Files' own (M10.29).
    (
        "cloud",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/cloud.svg")),
    ),
    (
        "compact",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/compact.svg")),
    ),
    (
        "archive",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/archive.svg")),
    ),
    (
        "eject",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/eject.svg")),
    ),
    (
        "undo",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/undo.svg")),
    ),
    (
        "redo",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/redo.svg")),
    ),
    (
        "side-list",
        include_str!(concat!(env!("EDEL_SOURCE"), "/design/icons/side-list.svg")),
    ),
];

/// The icon `name` drawn `px` pixels square in `colour`; none for a name
/// this release lacks.
pub fn draw(name: &str, px: u32, colour: Colour) -> Option<Pixmap> {
    let mut pixmap = mask(name, px)?;
    tint(&mut pixmap, colour);
    Some(pixmap)
}

/// The icon `name` drawn `px` pixels square in black: its alpha is how
/// much of each pixel the shape covers.
pub fn mask(name: &str, px: u32) -> Option<Pixmap> {
    let (_, svg) = BUILT_IN.iter().find(|(n, _)| *n == name)?;
    svg_pixmap(svg.as_bytes(), px)
}

/// An SVG drawn `px` pixels square, kept to its shape and centred; app
/// icons (M5.4c) come through here too.
pub fn svg_pixmap(data: &[u8], px: u32) -> Option<Pixmap> {
    let tree = Tree::from_data(data, &Options::default()).ok()?;
    let size = tree.size();
    let (scale, dx, dy) = fit(size.width(), size.height(), px);
    let mut out = Pixmap::new(px, px)?;
    let at = Transform::from_translate(dx, dy).pre_scale(scale, scale);
    resvg::render(&tree, at, &mut out.as_mut());
    Some(out)
}

/// The scale that fits a `w` by `h` picture in `px` square, and where it
/// starts, centred.
pub fn fit(w: f32, h: f32, px: u32) -> (f32, f32, f32) {
    let px = px as f32;
    let scale = px / w.max(h).max(1.0);
    (scale, (px - w * scale) / 2.0, (px - h * scale) / 2.0)
}

/// Paints every pixel `colour`, keeping how much of it the shape covers.
fn tint(pixmap: &mut Pixmap, colour: Colour) {
    let [r, g, b, a] = colour.bytes();
    for pixel in pixmap.data_mut().chunks_exact_mut(4) {
        let cover = u32::from(pixel[3]) * u32::from(a) / 255;
        let mul = |c: u8| (u32::from(c) * cover / 255) as u8;
        pixel.copy_from_slice(&[mul(r), mul(g), mul(b), cover as u8]);
    }
}

/// The window glyphs of our title bars under the names GTK and libadwaita
/// ask their icon theme for (M6.16): each of our names and the freedesktop
/// name its copy has in the `Edel` icon theme, `features/shell/usr/share/icons/Edel`,
/// so apps' own header bars draw the glyphs our bars draw.
pub const SYMBOLIC: [(&str, &str); 4] = [
    ("close", "window-close-symbolic"),
    ("minimize", "window-minimize-symbolic"),
    ("maximize", "window-maximize-symbolic"),
    ("restore", "window-restore-symbolic"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Edel` icon theme's index (M6.16): it inherits Adwaita, which the
    /// apps' own glyphs come from, and hicolor, and holds one scalable
    /// context of the UI's icons from 8 to 512 px.
    fn index_theme() -> String {
        format!(
            "# Edel OS's icon theme (M6.16): the shell's own icons under the names\n\
             # apps ask for. Written from design/icons/ by edel::icons (a cargo test\n\
             # keeps it so: EDEL_WRITE_DOCS=1 cargo test -p edel the_edel_icon_theme).\n\
             [Icon Theme]\n\
             Name={theme}\n\
             Comment=Edel OS's own icons\n\
             Inherits=Adwaita,hicolor\n\
             Directories=scalable/ui\n\n\
             [scalable/ui]\n\
             Size=16\n\
             MinSize=8\n\
             MaxSize=512\n\
             Type=Scalable\n\
             Context=UI\n",
            theme = crate::settings::ICON_THEME_DEFAULT
        )
    }

    /// `svg` with every stroke turned into the filled shape it draws, as one
    /// path filled black: GTK fills a symbolic icon's shapes in the text's
    /// colour and draws no strokes (M6.16), so a stroked cross showed
    /// nothing and a stroked square a solid one. Coordinates are in the
    /// source's own units, kept to three decimals.
    fn outlined(svg: &[u8]) -> String {
        use resvg::tiny_skia::PathSegment;
        use resvg::usvg::{Group, Node};
        fn shapes(group: &Group, out: &mut String) {
            for node in group.children() {
                match node {
                    Node::Group(inner) => shapes(inner, out),
                    Node::Path(path) => {
                        let mut parts = Vec::new();
                        if path.fill().is_some() {
                            parts.push(path.data().clone());
                        }
                        if let Some(stroke) = path.stroke() {
                            parts.extend(path.data().stroke(&stroke.to_tiny_skia(), 16.0));
                        }
                        for part in parts {
                            let Some(part) = part.transform(path.abs_transform()) else {
                                continue;
                            };
                            for segment in part.segments() {
                                let points = match segment {
                                    PathSegment::MoveTo(p) => ("M", vec![p]),
                                    PathSegment::LineTo(p) => ("L", vec![p]),
                                    PathSegment::QuadTo(a, p) => ("Q", vec![a, p]),
                                    PathSegment::CubicTo(a, b, p) => ("C", vec![a, b, p]),
                                    PathSegment::Close => ("Z", vec![]),
                                };
                                out.push_str(points.0);
                                let numbers: Vec<String> = points
                                    .1
                                    .iter()
                                    .flat_map(|p| [p.x, p.y])
                                    .map(|n| {
                                        let text = format!("{n:.3}");
                                        let text = text.trim_end_matches('0').trim_end_matches('.');
                                        if text == "-0" {
                                            "0".to_string()
                                        } else {
                                            text.to_string()
                                        }
                                    })
                                    .collect();
                                out.push_str(&numbers.join(" "));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let tree = Tree::from_data(svg, &Options::default()).unwrap();
        let mut d = String::new();
        shapes(tree.root(), &mut d);
        let size = tree.size();
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\">\n\
             \x20 <!-- Written from design/icons/ by edel::icons, its strokes filled (M6.16). -->\n\
             \x20 <path fill=\"#000\" d=\"{d}\"/>\n\
             </svg>\n",
            size.width(),
            size.height()
        )
    }

    /// The `Edel` icon theme holds the window glyphs of [`SYMBOLIC`], each
    /// `design/icons/`'s glyph with its strokes filled ([`outlined`]), and
    /// its index (M6.16). With EDEL_WRITE_DOCS set, the test writes the
    /// glyphs and the index.
    #[test]
    fn the_edel_icon_theme_is_the_shells_icons() {
        let root = format!(
            "{}/../../features/shell/usr/share/icons/{}",
            env!("CARGO_MANIFEST_DIR"),
            crate::settings::ICON_THEME_DEFAULT
        );
        let ui = format!("{root}/scalable/ui");
        let write = std::env::var_os("EDEL_WRITE_DOCS").is_some();
        if write {
            std::fs::create_dir_all(&ui).unwrap();
            std::fs::write(format!("{root}/index.theme"), index_theme()).unwrap();
        }
        let shipped_index = std::fs::read_to_string(format!("{root}/index.theme"));
        assert!(
            shipped_index.unwrap_or_default() == index_theme(),
            "the Edel icon theme's index differs; run EDEL_WRITE_DOCS=1 cargo test -p edel the_edel_icon_theme"
        );
        let mut want = Vec::new();
        for (ours, freedesktop) in SYMBOLIC {
            let source = format!(
                "{}/../../design/icons/{ours}.svg",
                env!("CARGO_MANIFEST_DIR")
            );
            let source = outlined(&std::fs::read(&source).unwrap());
            let copy = format!("{ui}/{freedesktop}.svg");
            if write {
                std::fs::write(&copy, &source).unwrap();
            }
            assert!(
                std::fs::read_to_string(&copy).unwrap_or_default() == source,
                "{copy} differs from design/icons/{ours}.svg; run EDEL_WRITE_DOCS=1 cargo test -p edel the_edel_icon_theme"
            );
            want.push(format!("{freedesktop}.svg"));
        }
        let mut shipped: Vec<String> = std::fs::read_dir(&ui)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        shipped.sort();
        want.sort();
        assert_eq!(
            shipped, want,
            "the theme holds exactly the icons SYMBOLIC names"
        );
    }

    /// The icons the Files app draws (M8.113, M8.116), one line each in its
    /// package: the name GTK asks for, then the glyph of `design/icons/` with
    /// its strokes filled ([`outlined`]). Our own code there asks for
    /// `edel-NAME-symbolic`; `icons.txt` there says which glyph stands for
    /// each name Nemo asks for itself. With EDEL_WRITE_DOCS set, the test
    /// writes the list.
    #[test]
    fn the_files_apps_icons_are_the_shells() {
        let source = env!("CARGO_MANIFEST_DIR");
        let dir = format!("{source}/../../ci/alpine-apps/packages/nemo");
        let read = |name: &str| std::fs::read_to_string(format!("{dir}/{name}")).unwrap();
        let code = read("nemo-look.c") + &read("nemo-parts.c");
        let mut names: Vec<(String, &str)> = code
            .split("\"edel-")
            .skip(1)
            .filter_map(|rest| rest.split_once("-symbolic\""))
            .map(|(name, _)| (format!("edel-{name}-symbolic"), name))
            .collect();
        assert!(names.len() > 10, "nemo-look.c names the icons: {names:?}");
        let table = read("icons.txt");
        for line in table.lines().filter(|l| !l.starts_with('#')) {
            let (theirs, ours) = line.split_once(' ').unwrap();
            names.push((theirs.to_string(), ours));
        }
        names.sort_unstable();
        names.dedup();
        let list: String = names
            .iter()
            .map(|(theirs, ours)| {
                let svg = std::fs::read(format!("{source}/../../design/icons/{ours}.svg"));
                let svg = outlined(&svg.unwrap_or_else(|_| panic!("no icon {ours}")));
                let lines: Vec<&str> = svg.lines().map(str::trim).collect();
                format!("{theirs} {}\n", lines.join(" "))
            })
            .collect();
        let file = format!("{dir}/menu-icons.txt");
        if std::env::var_os("EDEL_WRITE_DOCS").is_some() {
            std::fs::write(&file, &list).unwrap();
        }
        assert!(
            std::fs::read_to_string(&file).unwrap_or_default() == list,
            "{file} differs from design/icons/; run EDEL_WRITE_DOCS=1 cargo test -p edel files_apps"
        );
    }

    /// Each glyph of the theme draws, filled, what our title bars draw
    /// from its strokes: at 64 px, at most 2 percent of the pixels differ
    /// by more than a quarter of their cover, and the theme's file has no
    /// stroke for GTK to leave out.
    #[test]
    fn the_theme_glyphs_draw_what_the_strokes_draw() {
        for (ours, _) in SYMBOLIC {
            let path = format!(
                "{}/../../design/icons/{ours}.svg",
                env!("CARGO_MANIFEST_DIR")
            );
            let source = std::fs::read(&path).unwrap();
            let filled = outlined(&source);
            assert!(!filled.contains("stroke="), "{ours}: {filled}");
            let a = svg_pixmap(&source, 64).unwrap();
            let b = svg_pixmap(filled.as_bytes(), 64).unwrap();
            let differ = a
                .pixels()
                .iter()
                .zip(b.pixels())
                .filter(|(x, y)| x.alpha().abs_diff(y.alpha()) > 64)
                .count();
            assert!(covered(&a) > 0, "{ours} draws nothing");
            assert!(
                differ * 50 <= a.pixels().len(),
                "{ours}: {differ} of {} pixels differ",
                a.pixels().len()
            );
        }
    }

    fn covered(pixmap: &Pixmap) -> usize {
        pixmap.data().chunks_exact(4).filter(|p| p[3] > 0).count()
    }

    #[test]
    fn every_icon_draws_from_its_file_in_the_colour_asked() {
        let red = Colour::parse("#ff0000").unwrap();
        for (name, _) in BUILT_IN {
            let icon = draw(name, 28, red).unwrap_or_else(|| panic!("{name} did not draw"));
            let n = covered(&icon);
            assert!(n > 10 && n < 28 * 28, "{name} covers {n} pixels");
            // Premultiplied red: no green or blue anywhere.
            assert!(
                icon.data()
                    .chunks_exact(4)
                    .all(|p| p[1] == 0 && p[2] == 0 && p[0] == p[3]),
                "{name} is not all red"
            );
        }
        assert!(draw("nope", 28, red).is_none());
    }

    #[test]
    fn every_file_in_design_icons_is_built_in() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/icons");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap().to_string();
            assert!(
                BUILT_IN.iter().any(|(n, _)| *n == name),
                "design/icons/{name}.svg is not in icons::BUILT_IN"
            );
        }
    }

    #[test]
    fn a_changed_file_draws_differently() {
        let (_, svg) = BUILT_IN[0];
        let changed = svg.replace("rx=\"1.8\"", "rx=\"0\"");
        let before = svg_pixmap(svg.as_bytes(), 30).unwrap();
        let after = svg_pixmap(changed.as_bytes(), 30).unwrap();
        assert_ne!(before.data(), after.data());
    }
}
