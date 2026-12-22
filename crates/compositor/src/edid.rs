//! Who made a screen and which one it is (M8.57b), read from its EDID, the
//! block of facts every monitor and panel hands its computer. Apps learn the
//! maker and model from `wl_output` (a colour tool or a screen recorder
//! names the screen by them), and the state file lists them for Settings.
//!
//! Pure: `Identity::from_edid` reads the bytes, tested without a screen.

/// A screen's maker, model and serial number, as its EDID gives them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Identity {
    /// The three-letter maker's code, such as `DEL` or `BOE`.
    pub make: String,
    /// The model's name if the EDID has one, else its product code in hex.
    pub model: String,
    /// The serial number's text if the EDID has one, else its number, or
    /// empty when the maker left both at 0.
    pub serial: String,
}

impl Identity {
    /// The name the settings file knows this screen by (M8.57c), the same
    /// on every machine and port: `edel::settings::display_key`.
    pub fn key(&self) -> String {
        edel::settings::display_key(&self.make, &self.model, &self.serial)
    }

    /// Reads an EDID block; None when it is too short or its header is
    /// not EDID's.
    pub fn from_edid(edid: &[u8]) -> Option<Self> {
        const HEADER: [u8; 8] = [0, 255, 255, 255, 255, 255, 255, 0];
        if edid.len() < 128 || edid[..8] != HEADER {
            return None;
        }
        // The maker: three letters of 5 bits each, 1 meaning A.
        let code = u16::from_be_bytes([edid[8], edid[9]]);
        let letter = |shift: u16| {
            let n = ((code >> shift) & 0x1f) as u8;
            if (1..=26).contains(&n) {
                char::from(b'A' + n - 1)
            } else {
                '?'
            }
        };
        let make: String = [letter(10), letter(5), letter(0)].iter().collect();
        let product = u16::from_le_bytes([edid[10], edid[11]]);
        let number = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);
        let mut name = None;
        let mut serial_text = None;
        // Four 18-byte descriptors; a text one starts 0, 0, 0, its kind.
        for at in [54, 72, 90, 108] {
            let d = &edid[at..at + 18];
            if d[0] != 0 || d[1] != 0 || d[2] != 0 {
                continue;
            }
            let text = descriptor_text(&d[5..]);
            match d[3] {
                0xfc if !text.is_empty() => name = Some(text),
                0xff if !text.is_empty() => serial_text = Some(text),
                _ => {}
            }
        }
        Some(Identity {
            make,
            model: name.unwrap_or_else(|| format!("{product:04x}")),
            serial: serial_text.unwrap_or_else(|| {
                if number == 0 {
                    String::new()
                } else {
                    number.to_string()
                }
            }),
        })
    }
}

/// The settings file names of the screens connected together (M8.57c):
/// a name two of them share, two alike without serial numbers, is taken
/// from both, so each is known by its connector and neither takes the
/// other's keys.
pub fn unique_keys(keys: Vec<Option<String>>) -> Vec<Option<String>> {
    let shared = |key: &String| keys.iter().flatten().filter(|k| *k == key).count() > 1;
    keys.iter()
        .map(|key| key.clone().filter(|k| !shared(k)))
        .collect()
}

/// A descriptor's text: up to 13 bytes of ASCII, ended by a line feed and
/// padded with spaces; anything not printable is left out.
fn descriptor_text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|&&b| b != b'\n')
        .filter(|b| b.is_ascii_graphic() || **b == b' ')
        .map(|&b| char::from(b))
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An EDID with maker `code`, product 0x1234, serial number 7, and the
    /// given text descriptors.
    fn edid(code: [u8; 2], texts: &[(u8, &str)]) -> Vec<u8> {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        e[8..10].copy_from_slice(&code);
        e[10..12].copy_from_slice(&0x1234u16.to_le_bytes());
        e[12..16].copy_from_slice(&7u32.to_le_bytes());
        for (i, (kind, text)) in texts.iter().enumerate() {
            let at = 54 + i * 18;
            e[at + 3] = *kind;
            let mut body = text.as_bytes().to_vec();
            body.push(b'\n');
            body.resize(13, b' ');
            e[at + 5..at + 18].copy_from_slice(&body);
        }
        e
    }

    #[test]
    fn the_maker_model_and_serial_are_read_from_the_descriptors() {
        // DEL: D=4, E=5, L=12 -> 00100 00101 01100 -> 0x10ac.
        let id = Identity::from_edid(&edid(
            [0x10, 0xac],
            &[(0xfc, "DELL U2720Q"), (0xff, "ABC123")],
        ))
        .unwrap();
        assert_eq!(id.make, "DEL");
        assert_eq!(id.model, "DELL U2720Q");
        assert_eq!(id.serial, "ABC123");
    }

    #[test]
    fn without_text_the_product_code_and_number_stand_in() {
        let id = Identity::from_edid(&edid([0x10, 0xac], &[])).unwrap();
        assert_eq!(id.model, "1234");
        assert_eq!(id.serial, "7");
    }

    #[test]
    fn a_short_or_foreign_block_is_no_edid() {
        assert_eq!(Identity::from_edid(&[0; 127]), None);
        let mut e = edid([0x10, 0xac], &[]);
        e[0] = 1;
        assert_eq!(Identity::from_edid(&e), None);
    }

    #[test]
    fn two_alike_screens_are_known_by_their_connectors() {
        let some = |k: &str| Some(k.to_string());
        assert_eq!(
            unique_keys(vec![
                some("RHT-QEMU_Monitor"),
                some("RHT-QEMU_Monitor"),
                some("DEL-U2720Q-7"),
                None
            ]),
            vec![None, None, some("DEL-U2720Q-7"), None]
        );
    }

    #[test]
    fn unprintable_bytes_are_left_out_of_a_name() {
        let mut e = edid([0x10, 0xac], &[(0xfc, "AB")]);
        e[54 + 5] = 0x07;
        assert_eq!(Identity::from_edid(&e).unwrap().model, "B");
    }
}
