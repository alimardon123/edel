//! How a photo is to be turned to stand upright, which a camera writes as a
//! number of 1 to 8 beside the pixels (the Exif orientation tag of a JPEG).
//! Read here for every picture we draw, and written by Files to turn a photo
//! without losing any of it (M10.36).

const START: &[u8] = b"\xff\xd8";
const EXIF: &[u8] = b"Exif\0\0";
const TAG: u16 = 0x0112;
const SHORT: u16 = 3;

/// The marked parts before the pixels: each one's marker and where its
/// content is.
pub fn parts(jpeg: &[u8]) -> Vec<(u8, std::ops::Range<usize>)> {
    let mut parts = Vec::new();
    let mut at = if jpeg.starts_with(START) {
        2
    } else {
        return parts;
    };
    while let Some(&[0xff, marker, a, b]) = jpeg.get(at..at + 4) {
        let length = usize::from(u16::from_be_bytes([a, b]));
        let (start, end) = (at + 4, at + 2 + length);
        // The pixels begin, or it is damaged.
        if marker == 0xda || length < 2 || end > jpeg.len() {
            break;
        }
        parts.push((marker, start..end));
        at = end;
    }
    parts
}

/// The tag's own small world: numbers in the byte order of whoever wrote it.
struct Tiff<'a> {
    bytes: &'a [u8],
    big: bool,
}

impl Tiff<'_> {
    fn of(bytes: &[u8]) -> Option<Tiff<'_>> {
        let big = match bytes.get(..4)? {
            b"MM\0*" => true,
            b"II*\0" => false,
            _ => return None,
        };
        Some(Tiff { bytes, big })
    }

    fn short(&self, at: usize) -> Option<u16> {
        let two = self.bytes.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(match self.big {
            true => u16::from_be_bytes(two),
            false => u16::from_le_bytes(two),
        })
    }

    fn long(&self, at: usize) -> Option<usize> {
        let (a, b) = (self.short(at)?, self.short(at + 2)?);
        let (high, low) = if self.big { (a, b) } else { (b, a) };
        Some(usize::from(high) << 16 | usize::from(low))
    }

    fn write_short(&self, n: u16) -> [u8; 2] {
        match self.big {
            true => n.to_be_bytes(),
            false => n.to_le_bytes(),
        }
    }

    fn write_long(&self, n: u32) -> [u8; 4] {
        match self.big {
            true => n.to_be_bytes(),
            false => n.to_le_bytes(),
        }
    }

    /// Where its first list of tags begins, and how many are in it.
    fn list(&self) -> Option<(usize, usize)> {
        let at = self.long(4)?;
        Some((at, self.short(at)?.into()))
    }

    /// Where the number is, if it has one.
    fn place(&self) -> Option<usize> {
        let (list, count) = self.list()?;
        let entry = (0..count)
            .map(|n| list + 2 + 12 * n)
            .find(|at| self.short(*at) == Some(TAG))?;
        (self.short(entry + 2)? == SHORT && self.short(entry + 8).is_some()).then_some(entry + 8)
    }

    /// The tag with a list that has it too. All else stays at its place, as
    /// tags say where their content is by counting from the beginning.
    fn with(&self, number: u16) -> Option<Vec<u8>> {
        let mut out = self.bytes.to_vec();
        if let Some(at) = self.place() {
            out[at..at + 2].copy_from_slice(&self.write_short(number));
            return Some(out);
        }
        let (list, count) = self.list()?;
        let entries = self.bytes.get(list + 2..list + 2 + 12 * count)?;
        let next = self.bytes.get(list + 2 + 12 * count..)?.get(..4)?;
        let mut all: Vec<&[u8]> = entries.chunks_exact(12).collect();
        if all.iter().any(|one| one[..2] == self.write_short(TAG)) {
            return None;
        }
        let mut own = [0; 12];
        own[..2].copy_from_slice(&self.write_short(TAG));
        own[2..4].copy_from_slice(&self.write_short(SHORT));
        own[4..8].copy_from_slice(&self.write_long(1));
        own[8..10].copy_from_slice(&self.write_short(number));
        // They stand in the order of their numbers.
        let after = (0..count)
            .take_while(|n| self.short(list + 2 + 12 * n).is_some_and(|tag| tag < TAG))
            .count();
        all.insert(after, &own);
        if out.len() % 2 == 1 {
            out.push(0);
        }
        let new = u32::try_from(out.len()).ok()?;
        out[4..8].copy_from_slice(&self.write_long(new));
        out.extend(self.write_short(u16::try_from(all.len()).ok()?));
        out.extend(all.concat());
        out.extend(next);
        Some(out)
    }
}

/// What a JPEG says of how it is to be turned; 1, as it is, where it says
/// nothing.
pub fn read(jpeg: &[u8]) -> u8 {
    let found = parts(jpeg).into_iter().find_map(|(marker, at)| {
        let tiff = Tiff::of(jpeg[at].strip_prefix(EXIF).filter(|_| marker == 0xe1)?)?;
        tiff.short(tiff.place()?)
    });
    match found {
        Some(number @ 1..=8) => number as u8,
        _ => 1,
    }
}

/// The same JPEG, told to be shown a quarter further round. Not a pixel is
/// read or changed. None where it is no JPEG, or its tags are damaged.
pub fn turned(jpeg: &[u8], right: bool) -> Option<Vec<u8>> {
    // Each is what comes after the one before, turned right.
    let rounds = [[1, 6, 3, 8], [2, 7, 4, 5]];
    let now = read(jpeg);
    let next = rounds.iter().find_map(|round| {
        let at = round.iter().position(|one| *one == now)?;
        Some(round[(at + if right { 1 } else { 3 }) % 4])
    })?;
    let parts = parts(jpeg);
    let first = parts.first()?;
    let is_exif = |(marker, at): &&(u8, std::ops::Range<usize>)| {
        *marker == 0xe1 && jpeg[at.clone()].starts_with(EXIF)
    };
    let (tags, place) = match parts.iter().find(is_exif) {
        Some((_, at)) => {
            let old = &jpeg[at.start + EXIF.len()..at.end];
            (Tiff::of(old)?.with(next.into())?, at.start - 4..at.end)
        }
        None => {
            // An empty list, right after the part that every JPEG begins with.
            let none = Tiff::of(b"MM\0*\0\0\0\x08\0\0\0\0\0\0")?;
            let at = if first.0 == 0xe0 { first.1.end } else { 2 };
            (none.with(next.into())?, at..at)
        }
    };
    let length = u16::try_from(2 + EXIF.len() + tags.len()).ok()?;
    let mut out = Vec::with_capacity(jpeg.len() + tags.len() + 10);
    out.extend_from_slice(&jpeg[..place.start]);
    out.extend([0xff, 0xe1]);
    out.extend(length.to_be_bytes());
    out.extend_from_slice(EXIF);
    out.extend(tags);
    out.extend_from_slice(&jpeg[place.end..]);
    Some(out)
}

/// The size of a picture of `size` once it is turned as `number` says.
pub fn size(number: u8, size: (u32, u32)) -> (u32, u32) {
    match number {
        5..=8 => (size.1, size.0),
        _ => size,
    }
}

/// Which pixel of a picture of `(w, h)` is seen at `(x, y)` once it is
/// turned as `number` says.
pub fn from(number: u8, (w, h): (u32, u32), (x, y): (u32, u32)) -> (u32, u32) {
    match number {
        2 => (w - 1 - x, y),
        3 => (w - 1 - x, h - 1 - y),
        4 => (x, h - 1 - y),
        5 => (y, x),
        6 => (y, h - 1 - x),
        7 => (w - 1 - y, h - 1 - x),
        8 => (w - 1 - y, x),
        _ => (x, y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG's beginning, with these parts.
    fn jpeg(parts: &[(u8, &[u8])]) -> Vec<u8> {
        let mut out = START.to_vec();
        for (marker, content) in parts {
            out.extend([0xff, *marker]);
            out.extend((content.len() as u16 + 2).to_be_bytes());
            out.extend(*content);
        }
        out.extend(b"\xff\xda\0\x02pixels\xff\xd9");
        out
    }

    #[test]
    fn four_turns_come_back_to_the_same_bytes() {
        let plain = jpeg(&[(0xe0, b"JFIF\0"), (0xdb, b"table")]);
        assert_eq!(read(&plain), 1);
        let once = turned(&plain, true).unwrap();
        assert_eq!(read(&once), 6);
        assert_eq!(read(&turned(&plain, false).unwrap()), 8);
        let mut round = once.clone();
        for number in [3, 8, 1, 6] {
            round = turned(&round, true).unwrap();
            assert_eq!(read(&round), number);
        }
        assert_eq!(round, once);
        // Nothing but the tag came in.
        assert!(once.ends_with(&plain[plain.len() - 20..]));
        assert_eq!(parts(&once).len(), 3);
    }

    #[test]
    fn a_cameras_other_tags_stay_as_they_were() {
        for big in [true, false] {
            let empty: &[u8] = if big {
                b"MM\0*\0\0\0\x08"
            } else {
                b"II*\0\x08\0\0\0"
            };
            let own = Tiff::of(empty).unwrap();
            // The maker (0x010f), whose name lies past the list, and 0x0131.
            let mut tags = empty.to_vec();
            tags.extend(own.write_short(2));
            for (tag, at) in [(0x010f, 38), (0x0131, 43)] {
                tags.extend(own.write_short(tag));
                tags.extend(own.write_short(2));
                tags.extend(own.write_long(5));
                tags.extend(own.write_long(at));
            }
            tags.extend([0; 4]);
            tags.extend(b"Ann!\0Edel\0");
            let photo = jpeg(&[(0xe1, &[EXIF, &tags].concat())]);
            let photo = turned(&photo, false).unwrap();
            assert_eq!(read(&photo), 8);
            let (_, at) = parts(&photo).remove(0);
            let tiff = Tiff::of(&photo[at.start + 6..at.end]).unwrap();
            let (list, count) = tiff.list().unwrap();
            let entry = |n: usize| list + 2 + 12 * n;
            let all: Vec<_> = (0..count).filter_map(|n| tiff.short(entry(n))).collect();
            assert_eq!(all, [0x010f, TAG, 0x0131]);
            let maker = tiff.long(entry(0) + 8).unwrap();
            assert_eq!(&tiff.bytes[maker..maker + 4], b"Ann!");
        }
    }

    #[test]
    fn damaged_files_are_neither_read_nor_changed() {
        assert_eq!(turned(b"text", true), None);
        assert_eq!(turned(START, true), None);
        for tags in [
            &b"MM\0*"[..],
            b"XX\0*\0\0\0\x08",
            b"MM\0*\xff\xff\xff\xff\0",
        ] {
            let photo = jpeg(&[(0xe1, &[EXIF, tags].concat())]);
            assert_eq!(read(&photo), 1);
            assert_eq!(turned(&photo, true), None);
        }
        let whole = turned(&jpeg(&[]), true);
        assert_eq!(whole, None);
        let photo = turned(&jpeg(&[(0xdb, b"table")]), true).unwrap();
        for end in 0..photo.len() {
            read(&photo[..end]);
            turned(&photo[..end], true);
        }
    }

    #[test]
    fn every_way_to_turn_takes_each_pixel_once() {
        let of = (3, 2);
        for number in 1..=8 {
            let (w, h) = size(number, of);
            let mut seen: Vec<_> = (0..h)
                .flat_map(|y| (0..w).map(move |x| from(number, of, (x, y))))
                .collect();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), 6, "{number}");
        }
        // Turned right, the lower left corner comes to the upper left.
        assert_eq!(from(6, of, (0, 0)), (0, 1));
    }
}
