//! The libraries a program or library asks the loader for (its ELF
//! `DT_NEEDED` names), so the image builder can tell that a library a
//! feature's `drop` takes out is one nothing that stays links. Pure: it
//! reads bytes; `image.rs` walks the root.

/// The names `elf` needs, in order; none for a file that is no 64-bit
/// little-endian ELF file or is cut short, as every program of ours and
/// Alpine's x86_64 and aarch64 is one.
pub fn needed(elf: &[u8]) -> Vec<String> {
    names(elf).unwrap_or_default()
}

fn names(elf: &[u8]) -> Option<Vec<String>> {
    const LOAD: u32 = 1;
    const DYNAMIC: u32 = 2;
    const NEEDED: u64 = 1;
    const STRTAB: u64 = 5;
    // 0x7f ELF, 64 bits, little endian.
    if !elf.starts_with(b"\x7fELF\x02\x01") {
        return None;
    }
    let table = usize::try_from(u64_at(elf, 32)?).ok()?;
    let size = usize::from(u16_at(elf, 54)?);
    let count = usize::from(u16_at(elf, 56)?);
    // Each program header: its kind, where it is in the file and in memory,
    // and its size in the file.
    let mut headers = Vec::new();
    for i in 0..count {
        let at = table.checked_add(i.checked_mul(size)?)?;
        headers.push((
            u32_at(elf, at)?,
            u64_at(elf, at + 8)?,
            u64_at(elf, at + 16)?,
            u64_at(elf, at + 32)?,
        ));
    }
    let Some(&(_, dynamic, _, length)) = headers.iter().find(|h| h.0 == DYNAMIC) else {
        return Some(Vec::new());
    };
    let start = usize::try_from(dynamic).ok()?;
    let end = start.checked_add(usize::try_from(length).ok()?)?;
    let entries: Vec<(u64, u64)> = elf
        .get(start..end)?
        .chunks_exact(16)
        .filter_map(|e| Some((u64_at(e, 0)?, u64_at(e, 8)?)))
        .take_while(|(tag, _)| *tag != 0)
        .collect();
    let strings = entries.iter().find(|(tag, _)| *tag == STRTAB)?.1;
    // The strings' address in memory, found in the file through its segment.
    let strings = headers
        .iter()
        .find(|h| h.0 == LOAD && strings >= h.2 && strings - h.2 < h.3)
        .and_then(|h| usize::try_from(strings - h.2 + h.1).ok())?;
    entries
        .iter()
        .filter(|(tag, _)| *tag == NEEDED)
        .map(|(_, offset)| {
            let from = strings.checked_add(usize::try_from(*offset).ok()?)?;
            let name = elf.get(from..)?.split(|b| *b == 0).next()?;
            Some(String::from_utf8_lossy(name).into_owned())
        })
        .collect()
}

fn bytes<const N: usize>(from: &[u8], at: usize) -> Option<[u8; N]> {
    from.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn u16_at(from: &[u8], at: usize) -> Option<u16> {
    bytes(from, at).map(u16::from_le_bytes)
}

fn u32_at(from: &[u8], at: usize) -> Option<u32> {
    bytes(from, at).map(u32::from_le_bytes)
}

fn u64_at(from: &[u8], at: usize) -> Option<u64> {
    bytes(from, at).map(u64::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ELF file with one segment that holds everything and `names` in
    /// its dynamic section, loaded at 0x1000 above its place in the file.
    fn elf(names: &[&str]) -> Vec<u8> {
        let mut strings = vec![0u8];
        let mut dynamic: Vec<(u64, u64)> = Vec::new();
        for name in names {
            dynamic.push((1, strings.len() as u64));
            strings.extend(name.as_bytes());
            strings.push(0);
        }
        let at = 64 + 2 * 56;
        let strings_at = at + (dynamic.len() + 2) * 16;
        dynamic.push((5, 0x1000 + strings_at as u64));
        dynamic.push((0, 0));
        let mut out = b"\x7fELF\x02\x01".to_vec();
        out.resize(64, 0);
        out[32..40].copy_from_slice(&64u64.to_le_bytes());
        out[54..56].copy_from_slice(&56u16.to_le_bytes());
        out[56..58].copy_from_slice(&2u16.to_le_bytes());
        let whole = (strings_at + strings.len()) as u64;
        for (kind, from, size) in [
            (1u32, 0u64, whole),
            (2, at as u64, dynamic.len() as u64 * 16),
        ] {
            let mut header = vec![0u8; 56];
            header[0..4].copy_from_slice(&kind.to_le_bytes());
            header[8..16].copy_from_slice(&from.to_le_bytes());
            header[16..24].copy_from_slice(&(from + 0x1000).to_le_bytes());
            header[32..40].copy_from_slice(&size.to_le_bytes());
            out.extend(header);
        }
        for (tag, value) in dynamic {
            out.extend(tag.to_le_bytes());
            out.extend(value.to_le_bytes());
        }
        out.extend(strings);
        out
    }

    #[test]
    fn the_libraries_a_program_needs_are_read() {
        let file = elf(&["libaom.so.3", "libc.musl-x86_64.so.1"]);
        assert_eq!(needed(&file), ["libaom.so.3", "libc.musl-x86_64.so.1"]);
        assert!(needed(&elf(&[])).is_empty());
    }

    #[test]
    fn a_file_that_is_no_program_or_is_cut_short_needs_nothing() {
        assert!(needed(b"#!/bin/sh\n").is_empty());
        let file = elf(&["libaom.so.3"]);
        for end in 0..file.len() - 1 {
            // Never a panic, whatever is missing.
            let _ = needed(&file[..end]);
        }
        assert!(needed(&file[..100]).is_empty());
    }

    #[test]
    fn the_program_that_runs_this_test_needs_the_c_library() {
        let me = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        assert!(needed(&me).iter().any(|n| n.starts_with("libc.")));
    }
}
