//! How much memory the graphics card has, for About's hardware details,
//! where its driver tells: nouveau answers one question on the opened card,
//! which needs no GL, and amdgpu writes it in sysfs, which Settings reads by
//! itself. A card built into the processor has none of its own.

use std::os::fd::AsFd;

use rustix::ioctl::{Updater, ioctl, opcode};

/// `struct drm_nouveau_getparam` of the kernel's `nouveau_drm.h`.
#[repr(C)]
struct GetParam {
    param: u64,
    value: u64,
}

/// `DRM_IOCTL_NOUVEAU_GETPARAM`: DRM's group `d`, its driver commands from
/// 0x40 on, nouveau's first.
const GETPARAM: rustix::ioctl::Opcode = opcode::read_write::<GetParam>(b'd', 0x40);
/// `NOUVEAU_GETPARAM_FB_SIZE`: the card's memory in bytes.
const FB_SIZE: u64 = 8;

/// The memory in MiB of the card `fd` that `driver` drives, or none.
pub fn mib(fd: impl AsFd, driver: &str) -> Option<i64> {
    if driver != "nouveau" {
        return None;
    }
    let mut asked = GetParam {
        param: FB_SIZE,
        value: 0,
    };
    // SAFETY: the opcode is nouveau's for this struct, which the driver
    // fills in and keeps no pointer to; `driver` says it is nouveau's fd.
    unsafe { ioctl(fd, Updater::<GETPARAM, GetParam>::new(&mut asked)) }.ok()?;
    whole(asked.value)
}

/// The size on the card's box, in MiB: the driver keeps a little back for
/// itself, so the next multiple of 256 MiB.
fn whole(bytes: u64) -> Option<i64> {
    let mib = i64::try_from(bytes >> 20).ok().filter(|mib| *mib > 0)?;
    Some(if mib < 256 {
        i64::from(u32::try_from(mib).ok()?.next_power_of_two())
    } else {
        (mib + 255) / 256 * 256
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_reads_as_on_the_box() {
        assert_eq!(whole(2_113_929_216), Some(2048));
        assert_eq!(whole(1 << 30), Some(1024));
        assert_eq!(whole(120 << 20), Some(128));
        assert_eq!(whole(0), None);
    }

    #[test]
    fn the_question_is_the_kernels() {
        assert_eq!(GETPARAM, 0xc010_6440);
    }

    #[test]
    fn only_nouveau_is_asked() {
        let file = std::fs::File::open("/dev/null").unwrap();
        assert_eq!(mib(&file, "i915"), None);
        assert_eq!(mib(&file, "nouveau"), None, "/dev/null answers nothing");
    }
}
