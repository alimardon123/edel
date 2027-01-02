//! Keys every app of ours takes the same way. What a key does in an app is
//! the app's own list.

use cpui::Shortcut;

/// Ctrl and plus, for larger text or icons, as every keyboard sends it: some
/// have the plus over the equals sign.
pub fn larger(pressed: &Shortcut) -> bool {
    let plus = Shortcut::new('+').ctrl();
    [plus, plus.shift(), Shortcut::new('=').ctrl()].contains(pressed)
}
