//! A QR code as a picture (roadmap M8.106): a Wi-Fi network's page shows
//! one, so a phone joins without anybody typing the password. The code is
//! made here on the computer and drawn black on white whatever the theme,
//! with the four empty modules around it the standard asks for, as cameras
//! read it best.

use gtk::prelude::*;
use qrcodegen::{QrCode, QrCodeEcc};

/// The code's side on screen, with its border.
const SIDE: i32 = 220;

/// The empty modules around the code.
const QUIET: i32 = 4;

/// `text` as a QR code named `label` for a screen reader; none when it is
/// too long for one.
pub fn picture(text: &str, label: &str) -> Option<gtk::DrawingArea> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let area = gtk::DrawingArea::builder()
        .content_width(SIDE)
        .content_height(SIDE)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    area.update_property(&[gtk::accessible::Property::Label(label)]);
    area.set_draw_func(move |_, cr, w, h| {
        let modules = code.size() + 2 * QUIET;
        let step = f64::from(w.min(h)) / f64::from(modules);
        // A failed drawing leaves the area empty; there is nothing to undo.
        let _ = (|| {
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.paint()?;
            // No soft edges, which would leave light lines between modules.
            cr.set_antialias(gtk::cairo::Antialias::None);
            cr.set_source_rgb(0.0, 0.0, 0.0);
            for y in 0..code.size() {
                for x in 0..code.size() {
                    if code.get_module(x, y) {
                        cr.rectangle(
                            f64::from(x + QUIET) * step,
                            f64::from(y + QUIET) * step,
                            step,
                            step,
                        );
                    }
                }
            }
            cr.fill()
        })();
    });
    Some(area)
}
