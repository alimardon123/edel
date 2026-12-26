//! `--ask`: one question on a screen of its own (M8.114). `edel` starts it
//! on a free terminal, as the login screen's user, when a program could
//! otherwise answer for the person: it shows one program until that exits,
//! hears only devices a hand is on, has no shortcuts, writes no session
//! files and ends as soon as another terminal takes the screen.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use smithay::backend::input::{Event, InputEvent};
use smithay::backend::libinput::LibinputInputBackend;
use smithay::reexports::input::Device;

/// How long the desktop may take to let go of the screen: seatd gives the
/// devices only once the one that had them says it is done.
const LET_GO: Duration = Duration::from_secs(5);

/// Where the kernel puts the devices programs make (uinput). A Bluetooth
/// keyboard is under `misc/uhid`, which only root can open.
const MADE_BY_PROGRAMS: &str = "/sys/devices/virtual/input/";

/// Tries `open` until the seat gives the device, for [`LET_GO`].
pub fn when_given<T, E>(mut open: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    let until = Instant::now() + LET_GO;
    loop {
        match open() {
            Err(_) if Instant::now() < until => thread::sleep(Duration::from_millis(50)),
            result => return result,
        }
    }
}

/// Whether the question hears `event`: keys, the pointer and fingers, of a
/// device a hand is on. Pens, switches and gestures answer nothing here.
pub fn heard(event: &InputEvent<LibinputInputBackend>) -> bool {
    let device = match event {
        InputEvent::DeviceAdded { device } | InputEvent::DeviceRemoved { device } => device.clone(),
        InputEvent::Keyboard { event } => event.device(),
        InputEvent::PointerMotion { event } => event.device(),
        InputEvent::PointerMotionAbsolute { event } => event.device(),
        InputEvent::PointerButton { event } => event.device(),
        InputEvent::TouchDown { event } => event.device(),
        InputEvent::TouchMotion { event } => event.device(),
        InputEvent::TouchUp { event } => event.device(),
        InputEvent::TouchCancel { event } => event.device(),
        InputEvent::TouchFrame { event } => event.device(),
        _ => return false,
    };
    real(&device)
}

fn real(device: &Device) -> bool {
    let name = device.sysname();
    let at = fs::canonicalize(Path::new("/sys/class/input").join(name));
    let node = fs::metadata(Path::new("/dev/input").join(name));
    match (at, node) {
        (Ok(at), Ok(node)) => by_hand(&at.to_string_lossy(), node.uid(), node.mode()),
        _ => false,
    }
}

/// Whether a device at `at` in /sys, whose file belongs to `owner` with
/// `mode`, is one only a hand can press: no program made it, and no person
/// may write keys into it, as they may into a game controller's.
fn by_hand(at: &str, owner: u32, mode: u32) -> bool {
    !at.starts_with(MADE_BY_PROGRAMS) && owner == 0 && mode & 0o002 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_devices_a_hand_is_on_are_heard() {
        let usb = "/sys/devices/pci0000:00/0000:00:14.0/usb1/1-2/input/input7/event5";
        let bluetooth = "/sys/devices/virtual/misc/uhid/0005:046D:B342.0004/input/input9/event8";
        let made = "/sys/devices/virtual/input/input11/event10";
        assert!(by_hand(usb, 0, 0o20660));
        assert!(by_hand(bluetooth, 0, 0o20660));
        assert!(!by_hand(made, 0, 0o20660));
        assert!(!by_hand(usb, 1000, 0o20660));
        assert!(!by_hand(usb, 0, 0o20666));
    }

    #[test]
    fn a_device_given_late_is_waited_for() {
        let mut left = 3;
        let given = when_given(|| {
            left -= 1;
            if left > 0 { Err("not yet") } else { Ok(7) }
        });
        assert_eq!(given, Ok(7));
    }
}
