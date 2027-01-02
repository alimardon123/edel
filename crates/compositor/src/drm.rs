//! The backend for real screens: the virtual GPU in CI and a laptop's GPU
//! (roadmap M4.2b, M4.6c). A libseat session (seatd, ADR-002) opens the
//! primary GPU and the input devices; GBM allocates the buffers, EGL and
//! GLES draw them (one renderer, no fallback), and smithay's DRM compositor
//! puts them on every connected screen, each with a CRTC of its own, at
//! `displays.NAME.resolution` and `refresh_rate` or its preferred mode, at `displays.NAME.position` or
//! right of the screens before it, unless `displays.NAME.enabled` is false.
//! Screens plugged in or out while running, and changes to those keys,
//! scan the connectors again.
//!
//! A screen draws a frame when something changed and its previous one has
//! been shown (its vblank), so an idle desktop draws nothing and a busy one
//! at most once per refresh. After a screen's first frame is shown the
//! compositor logs `edel-compositor: output NAME WxH ready`, and the first
//! one writes `/run/edel/session/ready`, the health file the boot guard
//! waits for (M4.8). Once the screen has been still for 2 s after drawing,
//! it logs its frame telemetry, which CI reads.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use edel_compositor::gpu_health::Health;
use smithay::backend::allocator::gbm::{GbmAllocator, GbmBuffer, GbmBufferFlags, GbmDevice};
use smithay::backend::allocator::{Allocator, Fourcc, Modifier};
use smithay::backend::drm::compositor::{DrmCompositor, FrameFlags, PrimaryPlaneElement};
use smithay::backend::drm::exporter::gbm::GbmFramebufferExporter;
use smithay::backend::drm::{
    DrmDevice, DrmDeviceFd, DrmEvent, DrmEventMetadata, DrmEventTime, DrmNode, NodeType, VrrSupport,
};
use smithay::backend::egl::{EGLContext, EGLDisplay};
use smithay::backend::input::InputEvent;
use smithay::backend::libinput::{LibinputInputBackend, LibinputSessionInterface};
use smithay::backend::renderer::ImportDma;
use smithay::backend::renderer::element::utils::select_dmabuf_feedback;
use smithay::backend::renderer::element::{
    RenderElementPresentationState, RenderingReason, default_primary_scanout_output_compare,
};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::session::libseat::LibSeatSession;
use smithay::backend::session::{Event as SessionEvent, Session};
use smithay::backend::udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu};
use smithay::desktop::utils::{
    OutputPresentationFeedback, surface_presentation_feedback_flags_from_states,
    surface_primary_scanout_output, update_surface_primary_scanout_output,
};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::drm::control::{Device as _, ModeTypeFlags, connector, crtc};
use smithay::reexports::input::Libinput;
use smithay::reexports::rustix::fs::OFlags;
use smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback;
use smithay::reexports::wayland_server::backend::GlobalId;
use smithay::utils::{Clock, DeviceFd, Monotonic, Point, Size};
use smithay::wayland::presentation::Refresh;

use edel_compositor::layout::{auto_scale, mode_ladder, parse_mode, pick_mode, place_screens};
use edel_compositor::messages;

use crate::backend::Backend;
use crate::state::Edel;

/// Where the session tells root it is up (M4.1, M4.8).
const READY: &str = edel::places::READY_FILE;

/// How long the screen stays still before the telemetry is logged.
const QUIET: Duration = Duration::from_secs(2);

/// The screens' buffers, the first one painted in one colour where the
/// driver cannot try a mode without showing it (nouveau, which NVIDIA's
/// cards run on): smithay tries each mode with that buffer before anything
/// is drawn, and the screen showed whatever the card's memory held, stripes
/// and noise, until the first frame (Alimardon's family PC, 2027-01-02).
struct Painted {
    inner: GbmAllocator<DrmDeviceFd>,
    paint: Option<edel::tokens::Colour>,
}

impl Allocator for Painted {
    type Buffer = GbmBuffer;
    type Error = std::io::Error;

    fn create_buffer(
        &mut self,
        width: u32,
        height: u32,
        fourcc: Fourcc,
        modifiers: &[Modifier],
    ) -> std::io::Result<GbmBuffer> {
        let mut buffer = self.inner.create_buffer(width, height, fourcc, modifiers)?;
        if let Some(colour) = self.paint.take() {
            // Both formats the screens use are blue, green, red, alpha.
            let pixel =
                [colour.b, colour.g, colour.r, 1.0].map(|part| (part * 255.0).round() as u8);
            let painted = buffer.map_mut(0, 0, width, height, |map| {
                for bytes in map.buffer_mut().chunks_exact_mut(4) {
                    bytes.copy_from_slice(&pixel);
                }
            });
            if let Err(e) = painted {
                eprintln!("edel-compositor: the screen may show stripes for a moment: {e}");
            }
        }
        Ok(buffer)
    }
}

type Compositor = DrmCompositor<
    Painted,
    GbmFramebufferExporter<DrmDeviceFd>,
    Option<OutputPresentationFeedback>,
    DrmDeviceFd,
>;

/// One lit screen.
struct Screen {
    output: Output,
    /// Its `wl_output` global, taken away when the screen goes dark, so
    /// apps (grim, a screen chooser) never list a screen nothing draws.
    global: GlobalId,
    connector: connector::Handle,
    compositor: Compositor,
    /// The mode it was asked to run at, the ladder's first, to notice a new
    /// `displays.NAME.resolution` and `refresh_rate`; a screen lit at a
    /// lower one (M8.57b) is not lit again until the ask changes.
    asked: smithay::reexports::drm::control::Mode,
    /// Something on screen changed since its last frame.
    dirty: bool,
    /// Its next frame sets its mode, which takes the card a while and says
    /// nothing of how fast it draws.
    fresh: bool,
    /// A frame was queued and its vblank has not come yet.
    pending: bool,
    /// The queued frame was drawn locked: its vblank confirms the lock
    /// (M7.8), so a suspend that waits for the lock never sleeps before the
    /// locked frame is on the screen.
    locked_frame: bool,
    /// Its first frame was shown and announced.
    ready: bool,
    /// Whether it changes its refresh with the frames (M7.7), as its
    /// connector says once lit; only `Supported`, which needs no mode
    /// change, is used.
    vrr: VrrSupport,
    /// What apps are told to draw in for it (M7.7), so a fullscreen window
    /// can go straight to the screen.
    feedbacks: Option<crate::dmabuf::Feedbacks>,
    /// What was last said of the fullscreen window on top (M7.7):
    /// `scanout=direct` or `scanout=unavailable`, and why.
    /// Kept as the window and the reason, so a frame compares them and
    /// formats the line only when it changes.
    direct: Option<(smithay::desktop::Window, Option<&'static str>)>,
    /// Turned off for nobody's use (M7.16b): its CRTC is cleared, no frame
    /// is drawn and no frame callback goes to its windows, until the
    /// next input.
    off: bool,
}

/// Opens the seat, trying for up to 10 s: at boot greetd may start a
/// session (the live stick's, M3.6) the moment seatd's service is marked
/// started, before seatd listens, and libseat then fails at once.
fn open_seat() -> Result<(
    LibSeatSession,
    smithay::backend::session::libseat::LibSeatSessionNotifier,
)> {
    let mut tries = 0;
    loop {
        match LibSeatSession::new() {
            Ok(opened) => return Ok(opened),
            Err(err) if tries < 20 => {
                if tries == 0 {
                    eprintln!("edel-compositor: waiting for the seat: {err}");
                }
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("could not open the seat: {}", seat_diagnosis()));
            }
        }
    }
}

/// The GPU to draw with: the primary one, else the first, once its
/// device file exists. At boot udev can name a card a moment before its
/// file under /dev/dri is made (the desktop stick's greeter failed five
/// times in 12 s on 2026-10-08, seatd saying it could not find
/// /dev/dri/card0, and greetd gave up); so wait for it as for the seat, up
/// to 10 s, saying so once. A card can also go while the firmware's
/// framebuffer hands the screen to the real driver, which may come back
/// as card1 while udev still names card0 (the stick's `live` session
/// waited 10 s for a card0 that never came, 2026-10-10), so the first card
/// whose file exists wins, udev's primary first, then the files under
/// /dev/dri themselves.
fn wait_for_gpu(seat: &str) -> Result<std::path::PathBuf> {
    let find = || -> Result<Option<std::path::PathBuf>> {
        let primary = primary_gpu(seat).context(messages::GPU_LIST)?;
        let all = all_gpus(seat).context(messages::GPU_LIST)?;
        Ok(pick_gpu(primary, all, &cards_in_dev(), |p| p.exists()))
    };
    let until = Instant::now() + Duration::from_secs(10);
    let mut said = false;
    loop {
        let found = find()?;
        match found {
            Some(path) if path.exists() => return Ok(path),
            _ if Instant::now() >= until => {
                return match found {
                    Some(path) => Err(anyhow::anyhow!(messages::gpu_missing(
                        &path,
                        &dri_seen(&path)
                    ))),
                    None => Err(anyhow::anyhow!(messages::NO_GPU)),
                };
            }
            _ => {
                if !said {
                    let what =
                        found.map_or("a graphics card".to_string(), |p| p.display().to_string());
                    eprintln!("edel-compositor: waiting for {what} to appear");
                    said = true;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

/// What this user finds of a card's file: the error reading it, and what
/// /dev/dri holds or the error listing it (for the log of a card that
/// never appeared).
fn dri_seen(path: &Path) -> String {
    let file = match std::fs::metadata(path) {
        Ok(_) => "there".to_string(),
        Err(e) => e.kind().to_string(),
    };
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    // What the kernel has registered beside what /dev shows, and what /dev
    // is: a card in sysfs with no file under a devtmpfs /dev was taken out
    // by a program, not by the kernel (the stick's `live` session,
    // 2026-10-10).
    format!(
        "{}: {file}; /dev/dri: {}; /sys/class/drm: {}; /dev is {}",
        path.display(),
        listing(Path::new("/dev/dri")),
        listing(Path::new("/sys/class/drm")),
        dev_mount(&mounts)
    )
}

/// The names in `dir`, sorted and joined by spaces, `empty` for none, or
/// why it could not be read.
fn listing(dir: &Path) -> String {
    match std::fs::read_dir(dir) {
        Ok(entries) => {
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            if names.is_empty() {
                "empty".to_string()
            } else {
                names.join(" ")
            }
        }
        Err(e) => e.kind().to_string(),
    }
}

/// The file system mounted on /dev, from the text of /proc/mounts: the
/// last mount there wins, as it is the one seen.
fn dev_mount(mounts: &str) -> String {
    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (_, at, kind) = (fields.next()?, fields.next()?, fields.next()?);
            (at == "/dev").then(|| kind.to_string())
        })
        .next_back()
        .unwrap_or_else(|| "not mounted".to_string())
}

/// The card files under /dev/dri, `card0` first.
fn cards_in_dev() -> Vec<std::path::PathBuf> {
    let mut cards: Vec<std::path::PathBuf> = std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("card"))
        })
        .collect();
    cards.sort();
    cards
}

/// Which card to draw with: udev's primary card if its file `exists`, else
/// the first of udev's cards whose file does, else the first card file
/// under /dev/dri; with none there, the card udev names, to wait for.
fn pick_gpu(
    primary: Option<std::path::PathBuf>,
    all: Vec<std::path::PathBuf>,
    in_dev: &[std::path::PathBuf],
    exists: impl Fn(&Path) -> bool,
) -> Option<std::path::PathBuf> {
    if let Some(path) = primary.as_ref().filter(|p| exists(p)) {
        return Some(path.clone());
    }
    if let Some(path) = all.iter().find(|p| exists(p)) {
        return Some(path.clone());
    }
    if let Some(path) = in_dev.iter().find(|p| exists(p)) {
        return Some(path.clone());
    }
    primary.or_else(|| all.into_iter().next())
}

/// Why the seat may not open, in words a person can act on: whether
/// seatd's socket takes a connection, and whether this user is in group
/// seat, as the socket wants.
fn seat_diagnosis() -> String {
    let socket = std::env::var("SEATD_SOCK").unwrap_or_else(|_| edel::places::SEATD_SOCKET.into());
    let connect = match std::os::unix::net::UnixStream::connect(&socket) {
        Ok(_) => format!("seatd's socket {socket} takes connections"),
        Err(e) => format!("seatd's socket {socket}: {e}"),
    };
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let groups: Vec<&str> = status
        .lines()
        .find_map(|l| l.strip_prefix("Groups:"))
        .map(|g| g.split_whitespace().collect())
        .unwrap_or_default();
    let group_file = std::fs::read_to_string("/etc/group").unwrap_or_default();
    let seat_gid = group_file
        .lines()
        .find_map(|l| l.strip_prefix("seat:"))
        .and_then(|rest| rest.split(':').nth(1).map(str::to_string));
    let membership = match seat_gid {
        Some(gid) if groups.contains(&gid.as_str()) => "this user is in group seat".to_string(),
        Some(gid) => format!(
            "this user is not in group seat (GID {gid}); its groups are {}",
            groups.join(" ")
        ),
        None => "there is no group seat".to_string(),
    };
    let vt = std::env::var("XDG_VTNR").unwrap_or_else(|_| "unset".into());
    format!("{connect}; {membership}; XDG_VTNR is {vt}")
}

struct Gpu {
    handle: LoopHandle<'static, Edel>,
    _session: LibSeatSession,
    libinput: Libinput,
    drm: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    renderer: GlesRenderer,
    /// By CRTC, the screens lit now.
    screens: HashMap<crtc::Handle, Screen>,
    clock: Clock<Monotonic>,
    /// The session has the seat (not switched away to another VT).
    active: bool,
    /// The health file was written.
    announced: bool,
    /// A question's (M8.114), which leaves the health file alone.
    asking: bool,
    started: Instant,
    /// Every frame is drawn whole: the screen's driver shows only the
    /// areas a frame says changed, onto one picture of its own
    /// (`draws_whole`).
    whole_frames: bool,
    /// The GPU buffers offered to apps (M5.19), for each screen's scanout
    /// feedback (M7.7), and the display device's number.
    offer: Option<(crate::dmabuf::Offer, u64)>,
    /// The frames in a row that failed (M8.62).
    failures: edel_compositor::gpu_health::Failures,
    /// The clocks' gap at the last frame, to tell a resume (M8.62).
    sleep: edel_compositor::gpu_health::Sleep,
}

/// Whether frames on a screen driven by `driver` must be drawn whole. The
/// firmware's framebuffer (simpledrm, efidrm, vesadrm) and the plain
/// virtual cards (bochs, cirrus) keep one picture and copy into it only
/// the areas a frame names; our frames name only what changed since that
/// buffer was last drawn, so the screen showed black where nothing had
/// changed and old pointers where one had (the live stick on -vga std,
/// M3.6). A GPU driver flips whole buffers and keeps the fast path.
fn draws_whole(driver: &str) -> bool {
    matches!(
        driver,
        "simpledrm" | "efidrm" | "vesadrm" | "bochs" | "bochs-drm" | "cirrus" | "cirrus-qemu"
    )
}

/// Whether `driver` is the firmware's framebuffer, which the card's own
/// driver takes over once it has started.
fn is_firmware(driver: &str) -> bool {
    matches!(driver, "simpledrm" | "efidrm" | "vesadrm")
}

/// Whether `path` is a card's own file (`/dev/dri/card1`), not a render
/// node or a connector.
fn is_card(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("card"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Opens the GPU and the seat's input devices (`backend::Open`).
pub fn open(
    handle: &LoopHandle<'static, Edel>,
    state: &mut Edel,
) -> Result<Rc<RefCell<dyn Backend>>> {
    let handle = handle.clone();
    let (mut session, session_events) = open_seat()?;
    let seat = session.seat();
    let path = wait_for_gpu(&seat)?;
    let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
    let fd = if state.asking() {
        crate::asking::when_given(|| session.open(&path, flags))
    } else {
        session.open(&path, flags)
    }
    .with_context(|| messages::gpu_open(&path))?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let driver = smithay::reexports::drm::Device::get_driver(&fd)
        .map(|d| d.name().to_string_lossy().into_owned())
        .unwrap_or_default();
    let whole_frames = draws_whole(&driver);
    if whole_frames {
        eprintln!(
            "edel-compositor: screen driver {driver}: drawing every frame whole, as it shows only the areas a frame names"
        );
    } else {
        eprintln!("edel-compositor: screen driver {driver}");
    }
    state.video_memory_mib = edel_compositor::gpu_memory::mib(&fd, &driver);
    // The screens stay as they are, showing the start screen's colour
    // (M8.97), while the renderer below gets ready.
    let (drm, drm_events) =
        DrmDevice::new(fd.clone(), false).context("opening the GPU for display")?;
    let gbm = GbmDevice::new(fd).context("opening the GPU for buffers")?;
    // SAFETY: the GBM device lives as long as the display and the renderer.
    let egl = unsafe { EGLDisplay::new(gbm.clone()) }.context(messages::NO_EGL)?;
    let context = EGLContext::new(&egl).context("creating the GL context")?;
    // SAFETY: the context is current only on this thread.
    let mut renderer =
        unsafe { GlesRenderer::new(context) }.context("starting the GLES renderer")?;
    state.start_effects(&crate::tiers::renderer_name(&mut renderer));
    state.start_animations(&renderer);
    state.start_rounded(&mut renderer);
    state.start_backdrop(&mut renderer);

    let mut libinput = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    if libinput.udev_assign_seat(&seat).is_err() {
        bail!("libinput could not take seat {seat}");
    }
    let mut switcher = session.clone();
    handle
        .insert_source(
            LibinputInputBackend::new(libinput.clone()),
            move |event, _, state: &mut Edel| {
                // A question hears only a real keyboard, mouse or screen
                // (M8.114).
                if state.asking() && !crate::asking::heard(&event) {
                    return;
                }
                if let InputEvent::DeviceAdded { device } = &event {
                    configure(device.clone());
                }
                if let Some(vt) = state.input(event) {
                    if let Err(e) = switcher.change_vt(vt) {
                        eprintln!("edel-compositor: {}", messages::terminal_switch(vt, e));
                    }
                }
            },
        )
        .map_err(|e| anyhow::anyhow!("watching the input devices: {e}"))?;

    let gpu = Rc::new(RefCell::new(Gpu {
        handle: handle.clone(),
        _session: session,
        libinput,
        drm,
        gbm,
        renderer,
        screens: HashMap::new(),
        clock: Clock::new(),
        active: true,
        announced: false,
        asking: state.asking(),
        started: Instant::now(),
        whole_frames,
        offer: None,
        failures: Default::default(),
        sleep: Default::default(),
    }));
    // Apps' GPU buffers (M5.19): the renderer's formats on the GPU's render
    // node, each buffer checked by importing it once.
    let device =
        DrmNode::from_path(&path)
            .ok()
            .map(|node| match node.node_with_type(NodeType::Render) {
                Some(Ok(render)) => render,
                _ => node,
            });
    if let Some(device) = device {
        let formats: Vec<_> = gpu.borrow().renderer.dmabuf_formats().into_iter().collect();
        if let Ok(display) = DrmNode::from_path(&path) {
            let offer = crate::dmabuf::Offer {
                device: device.dev_id(),
                formats: formats.clone(),
            };
            gpu.borrow_mut().offer = Some((offer, display.dev_id()));
        }
        let importer = Rc::clone(&gpu);
        state.offer_dmabuf(
            device.dev_id(),
            formats,
            Rc::new(move |dmabuf| {
                importer
                    .borrow_mut()
                    .renderer
                    .import_dmabuf(dmabuf, None)
                    .is_ok()
            }),
        );
    }
    // Everything is ready to draw: only now every screen is switched off,
    // so the first frame starts from a known state.
    gpu.borrow_mut().rehearse(state);
    gpu.borrow_mut()
        .drm
        .reset_state()
        .context("opening the GPU for display")?;
    // The rehearsal asked the connectors a moment ago.
    gpu.borrow_mut().scan(state, false);
    if gpu.borrow().screens.is_empty() {
        // Healthy all the same (M4.8): with the screen unplugged or off,
        // the desktop waits for one, as udev will say, rather than leave
        // the boot guard restarting the machine for want of a frame.
        let line = "no screen connected yet; waiting for one";
        eprintln!("edel-compositor: {line}");
        if !state.asking() {
            write_ready(line);
        }
    }

    let vblank = Rc::clone(&gpu);
    let later = handle.clone();
    let socket = state.socket.clone();
    handle
        .insert_source(
            drm_events,
            move |event, metadata, state: &mut Edel| match event {
                DrmEvent::VBlank(crtc) => {
                    let mut gpu = vblank.borrow_mut();
                    // A frame of the game, if it drew one (M7.7d).
                    if let Some(screen) = gpu.screens.get(&crtc) {
                        let at = match metadata.as_ref() {
                            Some(DrmEventMetadata {
                                time: DrmEventTime::Monotonic(time),
                                ..
                            }) => *time,
                            _ => Duration::from(gpu.clock.now()),
                        };
                        state.game.frame_shown(&screen.output.name(), at);
                    }
                    if let Some(name) = gpu.presented(crtc, metadata.as_ref()) {
                        state.lock_drawn(&name);
                    }
                    gpu.render(state);
                    // Once the desktop is on screen (M4.7b).
                    if gpu.announced {
                        crate::program::start(&later, state, &socket);
                        crate::shellui::start(&later, state, &socket);
                        crate::session::start(&later, state);
                    }
                }
                DrmEvent::Error(e) => eprintln!("edel-compositor: the GPU reported an error: {e}"),
            },
        )
        .map_err(|e| anyhow::anyhow!("watching the GPU: {e}"))?;
    // Screens plugged in or out.
    let device = gpu.borrow().drm.device_id();
    let plugged = Rc::clone(&gpu);
    let udev = UdevBackend::new(&seat).context("watching the GPU for screens")?;
    let firmware = is_firmware(&driver);
    handle
        .insert_source(udev, move |event, _, state: &mut Edel| match event {
            UdevEvent::Changed { device_id } if device_id == device => {
                plugged.borrow_mut().scan(state, true);
            }
            // The card drawn on went away, or the firmware's framebuffer
            // the session started on is taken over by the card's own driver
            // (the whole-system review of 2026-10-25): the session ends with
            // why, and greetd starts it again on the card that is there now.
            UdevEvent::Removed { device_id } if device_id == device => {
                eprintln!("edel-compositor: {}", messages::GPU_GONE);
                state.signal.stop();
            }
            UdevEvent::Added { path, .. } if firmware && is_card(&path) => {
                eprintln!("edel-compositor: {}", messages::gpu_taken_over(&path));
                state.signal.stop();
            }
            _ => {}
        })
        .map_err(|e| anyhow::anyhow!("watching the GPU for screens: {e}"))?;
    let switch = Rc::clone(&gpu);
    handle
        .insert_source(session_events, move |event, _, state: &mut Edel| {
            let mut gpu = switch.borrow_mut();
            match event {
                SessionEvent::PauseSession => {
                    // Another terminal took the screen: whoever sits there
                    // no longer sees the question, so it is over (M8.114).
                    if state.asking() {
                        eprintln!("edel-compositor: the question lost the screen, so it ends");
                        state.signal.stop();
                    }
                    gpu.libinput.suspend();
                    gpu.drm.pause();
                    gpu.active = false;
                }
                SessionEvent::ActivateSession => {
                    if gpu.libinput.resume().is_err() {
                        eprintln!("edel-compositor: {}", messages::INPUT_LOST);
                    }
                    if let Err(e) = gpu.drm.activate(false) {
                        eprintln!("edel-compositor: {}", messages::screens_lost(e));
                    }
                    gpu.reset_screens();
                    gpu.active = true;
                    state.dirty = true;
                    // Screens may have changed while another terminal had them.
                    gpu.scan(state, true);
                    gpu.render(state);
                }
            }
        })
        .map_err(|e| anyhow::anyhow!("watching the seat: {e}"))?;
    gpu.borrow_mut().render(state);
    Ok(gpu)
}

impl Backend for Gpu {
    fn scan(&mut self, state: &mut Edel) {
        Gpu::scan(self, state, false);
    }

    fn render(&mut self, state: &mut Edel) {
        Gpu::render(self, state);
    }
}

/// A connector's name as the settings file and the state file use it, such
/// as `eDP-1` or `HDMI-A-1`.
fn connector_name(info: &connector::Info) -> String {
    format!("{}-{}", info.interface().as_str(), info.interface_id())
}

impl Gpu {
    /// Draws the first frame out of sight while the screens still show the
    /// start picture (M8.97): on an old computer's stick what a first frame
    /// loads took seconds, with the screens already taken over and nothing
    /// on them yet (Alimardon's family PC, 2027-01-02). Asks the connectors
    /// what is plugged in, which the same PC's analog screen is slow to
    /// answer. A failure only makes the first frame slower.
    fn rehearse(&mut self, state: &mut Edel) {
        let started = Instant::now();
        let Ok(resources) = self.drm.resource_handles() else {
            return;
        };
        let connected: Vec<connector::Info> = resources
            .connectors()
            .iter()
            .filter_map(|&handle| self.drm.get_connector(handle, true).ok())
            .filter(|info| info.state() == connector::State::Connected)
            .collect();
        let asked = started.elapsed().as_millis();
        let Some((info, mode)) = connected
            .iter()
            .find_map(|info| Some((info, *mode_ladder_of(info, None, state).first()?)))
        else {
            return;
        };
        let output = Output::new(
            connector_name(info),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Unknown".into(),
                model: "Unknown".into(),
            },
        );
        output.change_current_state(Some(Mode::from(mode)), None, None, None);
        state.space.map_output(&output, (0, 0));
        let drawn = state.rehearse(&mut self.renderer, &output);
        state.space.unmap_output(&output);
        match drawn {
            Ok(()) => eprintln!(
                "edel-compositor: ready to draw in {} ms, {asked} of them looking for screens",
                started.elapsed().as_millis()
            ),
            Err(e) => eprintln!("edel-compositor: the first frame was not rehearsed: {e}"),
        }
    }

    /// Lights every connected screen the settings want, at its mode, darkens
    /// the ones gone or turned off, and places them all. With `probe` the
    /// connectors are asked anew what is plugged in, which on a real card
    /// can take from tens of milliseconds to seconds (an analog one asks its
    /// cable), all the while nothing is drawn: so only when something may
    /// have been plugged in or out, never for a change of the settings.
    fn scan(&mut self, state: &mut Edel, probe: bool) {
        if !self.active {
            return;
        }
        let started = Instant::now();
        let Ok(resources) = self.drm.resource_handles() else {
            eprintln!("edel-compositor: {}", messages::SCREEN_LIST);
            return;
        };
        // Every connected screen with its settings file name (M8.57c): two
        // alike that share one (the same model without a serial number)
        // are known by their connectors instead.
        let connected: Vec<connector::Info> = resources
            .connectors()
            .iter()
            // While the compositor holds the GPU, nothing else reads a newly
            // plugged screen's modes, so the kernel's kept answer is as old
            // as the last probe here.
            .filter_map(|&handle| self.drm.get_connector(handle, probe).ok())
            .filter(|info| info.state() == connector::State::Connected && !info.modes().is_empty())
            .collect();
        if probe {
            eprintln!(
                "edel-compositor: screens looked for in {} ms",
                started.elapsed().as_millis()
            );
        }
        let keys = edel_compositor::edid::unique_keys(
            connected
                .iter()
                .map(|info| self.identity(info).map(|i| i.key()))
                .collect(),
        );
        let mut wanted = Vec::new();
        // The first connected screen turned off, lit after all when the
        // settings turn every screen off, so the machine is never left dark.
        let mut turned_off = None;
        for (info, key) in connected.into_iter().zip(keys) {
            let on = state
                .settings
                .output(key.as_deref(), &connector_name(&info))
                .and_then(|o| o.enabled)
                .unwrap_or(true);
            if on {
                wanted.push((info, key));
            } else if turned_off.is_none() {
                turned_off = Some((info, key));
            }
        }
        if let (true, Some((info, key))) = (wanted.is_empty(), turned_off) {
            eprintln!(
                "edel-compositor: {}",
                messages::every_screen_off(&connector_name(&info))
            );
            wanted.push((info, key));
        }
        // A screen wanting another mode takes it as it is, so what is on it
        // stays: the panel, and apps that know the screen.
        for (info, key) in &wanted {
            self.change_mode(info, key.as_deref(), state);
        }
        // Screens gone, turned off, or refusing that go dark first, which
        // frees their CRTCs.
        let gone: Vec<crtc::Handle> = self
            .screens
            .iter()
            .filter(|(_, s)| {
                wanted
                    .iter()
                    .find(|(i, _)| i.handle() == s.connector)
                    .is_none_or(|(info, key)| {
                        mode_ladder_of(info, key.as_deref(), state).first() != Some(&s.asked)
                    })
            })
            .map(|(crtc, _)| *crtc)
            .collect();
        for crtc in gone {
            if let Some(screen) = self.screens.remove(&crtc) {
                eprintln!("edel-compositor: output {} off", screen.output.name());
                state.close_layers_of(&screen.output);
                state.space.unmap_output(&screen.output);
                state.display.remove_global::<Edel>(screen.global);
            }
        }
        for (info, key) in &wanted {
            if self.screens.values().any(|s| s.connector == info.handle()) {
                continue;
            }
            if let Err(e) = self.light(info, key.clone(), state) {
                eprintln!(
                    "edel-compositor: {}",
                    messages::screen_dark(&connector_name(info), format!("{e:#}"))
                );
            }
        }
        // A screen lit before a twin was plugged in loses its name now.
        for (info, key) in &wanted {
            if let Some(screen) = self.screens.values().find(|s| s.connector == info.handle()) {
                crate::outputs::set_key(&screen.output, key.clone());
            }
        }
        // Left to right in connector order, unless the file places them.
        let mut lit: Vec<&Screen> = self.screens.values().collect();
        lit.sort_by_key(|s| {
            resources
                .connectors()
                .iter()
                .position(|c| *c == s.connector)
        });
        state.apply_scales_and_turns();
        // A place remembered for this very set of screens (M8.57c) wins
        // over a screen's one position.
        let names: Vec<String> = lit
            .iter()
            .map(|s| crate::outputs::file_name(&s.output))
            .collect();
        let set = edel::settings::display_set(names.iter().map(String::as_str));
        let sizes: Vec<_> = lit
            .iter()
            .map(|s| {
                let mode = s.output.current_mode().map(|m| m.size).unwrap_or_default();
                // A turned screen is laid out at its turned size (M9.8).
                let mode = s.output.current_transform().transform_size(mode);
                let size = mode
                    .to_f64()
                    .to_logical(s.output.current_scale().fractional_scale())
                    .to_i32_round();
                let key = crate::outputs::key(&s.output);
                let position = state
                    .settings
                    .output(key.as_deref(), &s.output.name())
                    .and_then(|o| o.place_in(&set))
                    .map(Point::from);
                (size, position)
            })
            .collect();
        for (screen, at) in lit.iter().zip(place_screens(&sizes)) {
            state.space.map_output(&screen.output, at);
            screen
                .output
                .change_current_state(None, None, None, Some(at));
        }
        for screen in self.screens.values_mut() {
            screen.dirty = true;
        }
        state.outputs_changed();
    }

    /// Gives the lit screen on `info` the mode it is asked to run at now, if
    /// that is a new one. When the card refuses it the screen keeps the old
    /// one, so `scan` lights it afresh, down the ladder.
    fn change_mode(&mut self, info: &connector::Info, key: Option<&str>, state: &Edel) {
        let Some(screen) = self
            .screens
            .values_mut()
            .find(|s| s.connector == info.handle())
        else {
            return;
        };
        let Some(&mode) = mode_ladder_of(info, key, state).first() else {
            return;
        };
        if mode == screen.asked {
            return;
        }
        let name = screen.output.name();
        if let Err(e) = screen.compositor.use_mode(mode) {
            eprintln!(
                "edel-compositor: {}",
                messages::mode_refused(&name, &mode_text(&mode), &e.to_string())
            );
            return;
        }
        screen.asked = mode;
        screen.fresh = true;
        screen.dirty = true;
        screen
            .output
            .change_current_state(Some(Mode::from(mode)), None, None, None);
        follow_auto_scale(&screen.output, info, &mode);
        eprintln!("edel-compositor: output {name} now {}", mode_text(&mode));
    }

    /// The screen's surface and frames at `mode` on `crtc`; an error when
    /// the card refuses the mode, so `light` tries the next one down.
    fn surface_for(
        &mut self,
        crtc: crtc::Handle,
        mode: smithay::reexports::drm::control::Mode,
        info: &connector::Info,
        output: &Output,
        state: &Edel,
    ) -> Result<Compositor> {
        let surface = self
            .drm
            .create_surface(crtc, mode, &[info.handle()])
            .context("setting up the screen")?;
        DrmCompositor::new(
            output,
            surface,
            None,
            Painted {
                inner: GbmAllocator::new(
                    self.gbm.clone(),
                    GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
                ),
                paint: (!self.drm.is_atomic()).then(|| state.tokens.lock_backdrop_deep),
            },
            GbmFramebufferExporter::new(self.gbm.clone(), None),
            [Fourcc::Argb8888, Fourcc::Xrgb8888],
            self.renderer.egl_context().dmabuf_render_formats().clone(),
            self.drm.cursor_size(),
            Some(self.gbm.clone()),
        )
        .map_err(|e| anyhow::anyhow!("setting up frames for the screen: {e}"))
    }

    /// Who made the screen on `info` and which one it is, from the
    /// connector's EDID property (M8.57b); None when it has none.
    fn identity(&self, info: &connector::Info) -> Option<edel_compositor::edid::Identity> {
        let props = self.drm.get_properties(info.handle()).ok()?;
        let (handles, values) = props.as_props_and_values();
        handles.iter().zip(values).find_map(|(handle, value)| {
            let prop = self.drm.get_property(*handle).ok()?;
            if prop.name().to_bytes() != b"EDID" || *value == 0 {
                return None;
            }
            let blob = self.drm.get_property_blob(*value).ok()?;
            edel_compositor::edid::Identity::from_edid(&blob)
        })
    }

    /// Lights one screen: a free CRTC its encoders can drive, its mode, an
    /// output for clients and the layout, and frames for it.
    fn light(
        &mut self,
        info: &connector::Info,
        key: Option<String>,
        state: &mut Edel,
    ) -> Result<()> {
        let resources = self.drm.resource_handles()?;
        let used: Vec<crtc::Handle> = self.screens.keys().copied().collect();
        let crtc = info
            .encoders()
            .iter()
            .filter_map(|e| self.drm.get_encoder(*e).ok())
            .flat_map(|e| resources.filter_crtcs(e.possible_crtcs()))
            .find(|c| !used.contains(c))
            .context("no free CRTC drives it")?;
        // The maker and model apps are told come from the screen's EDID
        // (M8.57b); a screen without one is Unknown.
        let identity = self.identity(info);
        let ladder = mode_ladder_of(info, key.as_deref(), state);
        let asked = *ladder.first().context("the screen lists no mode")?;
        let name = connector_name(info);
        let (mm_w, mm_h) = info.size().unwrap_or((0, 0));
        let output = Output::new(
            name,
            PhysicalProperties {
                size: (mm_w as i32, mm_h as i32).into(),
                subpixel: Subpixel::Unknown,
                make: identity
                    .as_ref()
                    .map_or_else(|| "Unknown".into(), |i| i.make.clone()),
                model: identity
                    .as_ref()
                    .map_or_else(|| "Unknown".into(), |i| i.model.clone()),
            },
        );
        // Two alike screens share a name, so each keeps its connector
        // in the settings file; the line says which key it is either way.
        if let Some(id) = &identity {
            eprintln!(
                "edel-compositor: screen {} is {} {}{}, in the settings file {}",
                output.name(),
                id.make,
                id.model,
                if id.serial.is_empty() {
                    String::new()
                } else {
                    format!(" number {}", id.serial)
                },
                key.as_deref().unwrap_or(&output.name())
            );
        }
        crate::outputs::set_key(&output, key);
        // Every mode the screen has, so the state file can list them
        // for Settings (M5.7a).
        for other in info.modes() {
            output.add_mode(Mode::from(*other));
        }
        // The first mode of the ladder the card takes (M8.57b): a mode
        // the screen or the card refuses gives way to the next one down.
        let mut lit = None;
        let mut refused = Vec::new();
        // At most eight, so a card that refuses every mode for another
        // reason does not hold the start up.
        for mode in ladder.into_iter().take(8) {
            output.change_current_state(Some(Mode::from(mode)), None, None, None);
            match self.surface_for(crtc, mode, info, &output, state) {
                Ok(compositor) => {
                    lit = Some((mode, compositor));
                    break;
                }
                Err(e) => {
                    eprintln!(
                        "edel-compositor: {}",
                        messages::mode_refused(
                            &output.name(),
                            &mode_text(&mode),
                            &format!("{e:#}")
                        )
                    );
                    refused.push(e);
                }
            }
        }
        let Some((mode, compositor)) = lit else {
            return Err(refused
                .pop()
                .unwrap_or_else(|| anyhow::anyhow!("the screen lists no mode")));
        };
        let wl_mode = Mode::from(mode);
        output.change_current_state(Some(wl_mode), None, None, None);
        // The screen's own mode, whichever it runs at, for Settings.
        let own = info
            .modes()
            .iter()
            .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED));
        output.set_preferred(own.map_or(wl_mode, |m| Mode::from(*m)));
        let global = output.create_global::<Edel>(&state.display);
        crate::outputs::turnable(&output);
        follow_auto_scale(&output, info, &mode);
        let vrr = compositor
            .vrr_supported(info.handle())
            .unwrap_or(VrrSupport::NotSupported);
        eprintln!(
            "edel-compositor: {}",
            match vrr {
                VrrSupport::Supported => format!("screen {} has variable refresh", output.name()),
                VrrSupport::RequiresModeset => format!(
                    "screen {} has variable refresh only with a mode change, so it keeps its own",
                    output.name()
                ),
                VrrSupport::NotSupported =>
                    format!("screen {} has no variable refresh", output.name()),
            }
        );
        let feedbacks = self.offer.as_ref().and_then(|(offer, display)| {
            offer.feedbacks(*display, &compositor.surface().plane_info().formats)
        });
        state.space.map_output(&output, (0, 0));
        self.screens.insert(
            crtc,
            Screen {
                output,
                global,
                connector: info.handle(),
                compositor,
                asked,
                dirty: true,
                fresh: true,
                pending: false,
                locked_frame: false,
                ready: false,
                vrr,
                feedbacks,
                direct: None,
                off: false,
            },
        );
        Ok(())
    }

    /// Forgets what each screen showed, so the next frame sets it up and
    /// draws it whole, after another terminal had the screens.
    fn reset_screens(&mut self) {
        for screen in self.screens.values_mut() {
            if let Err(e) = screen.compositor.reset_state() {
                eprintln!("edel-compositor: resetting a screen failed: {e}");
            }
            screen.pending = false;
            screen.fresh = true;
        }
    }

    /// Draws a frame on every screen where something changed, the seat is
    /// ours and the last frame has been shown; then lets clients draw their
    /// next one.
    fn render(&mut self, state: &mut Edel) {
        // A new look waits for the screens' pictures (`relook.rs`).
        if state.relook.wants_pictures() {
            let outputs: Vec<Output> = if self.active {
                self.screens.values().map(|s| s.output.clone()).collect()
            } else {
                Vec::new()
            };
            state.take_pictures(&mut self.renderer, &outputs);
        }
        // The screens show what they are to show until it is ready.
        if state.look_rests(self.started) {
            return;
        }
        if std::mem::take(&mut state.dirty) {
            for screen in self.screens.values_mut() {
                screen.dirty = true;
            }
        }
        if std::mem::take(&mut state.repaint) || self.whole_frames {
            for screen in self.screens.values_mut() {
                screen.compositor.reset_buffer_ages();
            }
        }
        if !self.active {
            return;
        }
        // Back from sleep (M8.62): every screen's mode is set again, as some
        // drivers wake with a screen that shows nothing.
        if let Some(slept) =
            edel_compositor::gpu_health::clock_gap().and_then(|gap| self.sleep.woke(gap))
        {
            self.reset_screens();
            for screen in self.screens.values_mut() {
                screen.dirty = true;
            }
            eprintln!(
                "edel-compositor: woke after {} s asleep; modes set again after resume",
                slept.as_secs()
            );
        }
        let mut health = Health::Fine;
        let now = self.started.elapsed();
        let mut cleared = 0;
        for screen in self.screens.values_mut() {
            // A frame still on its way is shown first, then the screen is
            // cleared here (`clear` drops only what is not queued).
            if screen.pending {
                continue;
            }
            // Asked to be off (M7.16b): the screen is cleared once, then
            // nothing is drawn for it. A lock is confirmed here too, as a
            // screen off shows nothing to lock; the lock's frame comes
            // with the next input.
            if state.screens_off {
                if !screen.off {
                    screen.off = true;
                    match screen.compositor.clear() {
                        Ok(()) => cleared += 1,
                        Err(e) => eprintln!(
                            "edel-compositor: {}",
                            messages::screens_not_off(&screen.output.name(), e)
                        ),
                    }
                }
                if state.locked.is_some() {
                    state.lock_drawn(&screen.output.name());
                }
                continue;
            }
            if std::mem::take(&mut screen.off) {
                screen.dirty = true;
            }
            if !screen.dirty {
                continue;
            }
            screen.dirty = false;
            follow_vrr(screen, state);
            let started = Instant::now();
            let drawn = render_screen(screen, &mut self.renderer, state);
            if drawn != Drawn::Empty {
                health = health.max_with(self.failures.frame(drawn == Drawn::Queued));
            }
            // A failed frame is tried again at the next render.
            if drawn == Drawn::Failed {
                screen.dirty = true;
            }
            if drawn == Drawn::Queued {
                screen.pending = true;
                screen.locked_frame = state.locked.is_some();
                state.last_frame = Some(Instant::now());
                state.telemetry.frame(started.elapsed(), true);
                state
                    .game
                    .frame_rendered(&screen.output.name(), started.elapsed());
                state.game.frame_queued(&screen.output.name());
                if !std::mem::take(&mut screen.fresh) {
                    state.frame_drawn(
                        started.elapsed(),
                        crate::tiers::refresh_interval(&screen.output),
                    );
                }
                arm_report(&self.handle, state);
            }
            // A live overview shows pictures, not the windows' surfaces,
            // so the windows on this screen are told to draw by where they
            // are rather than by what the last frame showed (M5.2j-b4).
            let live = state.overview_is_live();
            // Under a held picture the callbacks are paced apart
            // (`relook.rs`).
            let held = state.relook.paces(self.started);
            // Under the lock nothing but the lock is shown, so no window
            // draws until the screen is unlocked: a game left running
            // would otherwise draw every frame for nobody, slowing the
            // lock's own drawing and its password field.
            let locked = state.is_locked();
            for window in state.space.elements() {
                // Behind a game, a window draws again once it is visible
                // (M7.7c).
                if held || locked || state.behind_game(window) {
                    continue;
                }
                if live {
                    if state
                        .space
                        .outputs_for_element(window)
                        .contains(&screen.output)
                    {
                        let output = screen.output.clone();
                        window.send_frame(&screen.output, now, Some(Duration::ZERO), |_, _| {
                            Some(output.clone())
                        });
                    }
                    continue;
                }
                window.send_frame(
                    &screen.output,
                    now,
                    Some(Duration::ZERO),
                    surface_primary_scanout_output,
                );
            }
            // A game plays alone on its screen: only the layers over it
            // get frames (M7.7c).
            let only = state
                .playing_on(&screen.output)
                .is_some()
                .then(|| state.layers_over(&screen.output));
            if !held {
                crate::layers::send_frames(&screen.output, now, only);
            }
            state.lock_frames(&screen.output, now);
            state.cursor_frame(&screen.output, now);
        }
        if cleared > 0 {
            eprintln!("edel-compositor: screens off, {cleared} cleared");
        }
        match health {
            Health::Fine => {}
            Health::Reset => {
                eprintln!(
                    "edel-compositor: {}",
                    messages::frames_failing(edel_compositor::gpu_health::RESET_AFTER)
                );
                self.reset_screens();
                for screen in self.screens.values_mut() {
                    screen.dirty = true;
                }
            }
            Health::GiveUp => {
                eprintln!(
                    "edel-compositor: {}",
                    messages::gpu_lost(edel_compositor::gpu_health::GIVE_UP_AFTER)
                );
                state.signal.stop();
                return;
            }
        }
        // While a window opens, closes or slides, the screens draw again
        // one refresh later (M5.11b): animations step with the display,
        // never faster, even where a frame is shown the moment it is
        // queued, as on a virtual GPU.
        if state.moving() {
            let interval = self
                .screens
                .values()
                .map(|s| crate::tiers::refresh_interval(&s.output))
                .min()
                .unwrap_or(Duration::from_micros(16_667));
            arm_animation(&self.handle, state, interval);
        }
    }

    /// The frame queued on `crtc` is shown: tell the clients when, and
    /// announce the screen's first one. Gives the screen's name when that
    /// frame was drawn locked, for the lock's confirmation.
    fn presented(
        &mut self,
        crtc: crtc::Handle,
        metadata: Option<&DrmEventMetadata>,
    ) -> Option<String> {
        let now = Duration::from(self.clock.now());
        let screen = self.screens.get_mut(&crtc)?;
        screen.pending = false;
        let locked = std::mem::take(&mut screen.locked_frame).then(|| screen.output.name());
        match screen.compositor.frame_submitted() {
            Ok(Some(Some(mut feedback))) => {
                let (time, sequence) = match metadata {
                    Some(DrmEventMetadata {
                        time: DrmEventTime::Monotonic(time),
                        sequence,
                    }) => (*time, u64::from(*sequence)),
                    _ => (now, 0),
                };
                let refresh = screen
                    .output
                    .current_mode()
                    .filter(|mode| mode.refresh > 0)
                    .map_or(Refresh::Unknown, |mode| {
                        let interval = Duration::from_secs_f64(1000.0 / f64::from(mode.refresh));
                        if screen.compositor.vrr_enabled() {
                            Refresh::Variable(interval)
                        } else {
                            Refresh::Fixed(interval)
                        }
                    });
                feedback.presented::<_, Monotonic>(
                    time,
                    refresh,
                    sequence,
                    wp_presentation_feedback::Kind::Vsync
                        | wp_presentation_feedback::Kind::HwClock
                        | wp_presentation_feedback::Kind::HwCompletion,
                );
            }
            Ok(_) => {}
            Err(e) => eprintln!("edel-compositor: {}", messages::frame_not_shown(e)),
        }
        if !screen.ready {
            screen.ready = true;
            let first = !self.announced && !self.asking;
            self.announced = true;
            announce(&screen.output, first);
        }
        locked
    }
}

/// Works out the scale `output` has when the settings name none, from its
/// size at `mode`.
fn follow_auto_scale(
    output: &Output,
    info: &connector::Info,
    mode: &smithay::reexports::drm::control::Mode,
) {
    // Built-in panels are seen from closer than monitors (M4.6a).
    let built_in = matches!(
        info.interface(),
        connector::Interface::EmbeddedDisplayPort
            | connector::Interface::LVDS
            | connector::Interface::DSI
    );
    let (w, h) = mode.size();
    let (mm_w, mm_h) = info.size().unwrap_or((0, 0));
    crate::outputs::set_auto_scale(
        output,
        auto_scale(
            (i32::from(w), i32::from(h)).into(),
            (mm_w as i32, mm_h as i32).into(),
            built_in,
        ),
    );
}

/// The modes to try, in order (M8.57b): the one `displays.NAME.resolution` and `refresh_rate`
/// name, if the screen has it, else the screen's preferred mode, else its first; then every
/// other mode from the largest down (`mode_ladder`).
fn mode_ladder_of(
    info: &connector::Info,
    key: Option<&str>,
    state: &Edel,
) -> Vec<smithay::reexports::drm::control::Mode> {
    let modes = info.modes();
    let wanted = state
        .settings
        .output(key, &connector_name(info))
        .and_then(|o| o.mode)
        .as_deref()
        .and_then(parse_mode);
    let listed: Vec<(i32, i32, i32)> = modes
        .iter()
        .map(|m| {
            let (w, h) = m.size();
            // vrefresh is in Hz; pick_mode wants mHz.
            (i32::from(w), i32::from(h), m.vrefresh() as i32 * 1000)
        })
        .collect();
    let first = wanted
        .and_then(|w| pick_mode(&listed, w))
        .or_else(|| {
            modes
                .iter()
                .position(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
        })
        .unwrap_or(0);
    mode_ladder(&listed, first)
        .into_iter()
        .map(|i| modes[i])
        .collect()
}

/// A mode as people read it: `1920x1080 at 60 Hz`.
fn mode_text(mode: &smithay::reexports::drm::control::Mode) -> String {
    let (w, h) = mode.size();
    format!("{w}x{h} at {} Hz", mode.vrefresh())
}

/// Turns variable refresh on for a screen whose fullscreen window runs in
/// game mode, and off again when that ends (M7.7); a screen that refuses
/// is not asked again.
fn follow_vrr(screen: &mut Screen, state: &Edel) {
    let want = screen.vrr == VrrSupport::Supported && state.wants_vrr(&screen.output);
    if want == screen.compositor.vrr_enabled() {
        return;
    }
    let name = screen.output.name();
    match screen.compositor.use_vrr(want) {
        Ok(()) => eprintln!(
            "edel-compositor: variable refresh {} on {name}",
            if want { "on" } else { "off" }
        ),
        Err(e) => {
            eprintln!("edel-compositor: {}", messages::vrr_refused(&name, e));
            screen.vrr = VrrSupport::NotSupported;
        }
    }
}

/// Tells the windows on a screen the buffers to draw in (M7.7): the
/// screen's own formats for a window that goes, or could go, straight to
/// it, else the renderer's; and says, when it changes, whether the
/// fullscreen window on top goes straight to the screen (`scanout=direct`)
/// or is drawn by the compositor, and why (`scanout=unavailable`).
fn send_feedbacks(
    output: &Output,
    feedbacks: Option<&crate::dmabuf::Feedbacks>,
    was: &mut Option<(smithay::desktop::Window, Option<&'static str>)>,
    state: &Edel,
    states: &smithay::backend::renderer::element::RenderElementStates,
) {
    if let Some(feedbacks) = feedbacks {
        for window in state.space.elements() {
            window.send_dmabuf_feedback(output, surface_primary_scanout_output, |surface, _| {
                select_dmabuf_feedback(surface, states, &feedbacks.render, &feedbacks.scanout)
            });
        }
    }
    let now = state.fullscreen_top(output).map(|window| {
        let shown = window
            .toplevel()
            .and_then(|toplevel| states.element_render_state(toplevel.wl_surface()));
        let why = match shown.map(|shown| shown.presentation_state) {
            Some(RenderElementPresentationState::ZeroCopy) => None,
            _ if feedbacks.is_none() => Some("the screen offers apps none of its formats"),
            Some(RenderElementPresentationState::Rendering {
                reason: Some(RenderingReason::FormatUnsupported),
            }) => Some("its buffer is in a format the screen cannot show"),
            Some(RenderElementPresentationState::Rendering {
                reason: Some(RenderingReason::ScanoutFailed),
            }) => Some("the screen refused its buffer"),
            _ => Some("its buffer is not a GPU buffer the screen can show"),
        };
        (window.clone(), why)
    });
    if now != *was {
        if let Some((window, why)) = &now {
            let title = crate::decoration::title(window);
            match why {
                None => eprintln!(
                    "edel-compositor: scanout=direct for window {title} on {}",
                    output.name()
                ),
                Some(why) => eprintln!(
                    "edel-compositor: scanout=unavailable for window {title} on {} ({why})",
                    output.name()
                ),
            }
        }
        *was = now;
    }
}

/// What drawing one screen came to.
#[derive(PartialEq)]
enum Drawn {
    /// A frame was queued.
    Queued,
    /// Nothing changed, so nothing was queued.
    Empty,
    /// The frame could not be drawn or queued (M8.62 counts these).
    Failed,
}

/// Draws one screen; says whether a frame was queued.
fn render_screen(screen: &mut Screen, renderer: &mut GlesRenderer, state: &mut Edel) -> Drawn {
    let Screen {
        compositor,
        output,
        feedbacks,
        direct,
        ..
    } = screen;
    let elements = state.elements(renderer, output);
    let frame = match compositor.render_frame(
        renderer,
        &elements,
        state.tokens.background.rgba(),
        FrameFlags::DEFAULT,
    ) {
        Ok(frame) => frame,
        Err(e) => {
            eprintln!("edel-compositor: {}", messages::frame_not_drawn(e));
            return Drawn::Failed;
        }
    };
    // Screen copies asked for this output are filled from what it drew
    // (M6.3); before the empty-frame return, so a copy is never left out.
    state.fill_copies(renderer, output, &elements);
    for window in state.space.elements() {
        window.with_surfaces(|surface, data| {
            update_surface_primary_scanout_output(
                surface,
                output,
                data,
                &frame.states,
                default_primary_scanout_output_compare,
            );
        });
    }
    send_feedbacks(output, feedbacks.as_ref(), direct, state, &frame.states);
    if frame.is_empty {
        return Drawn::Empty;
    }
    // A driver without fences (bochs-drm and simpledrm, the ones
    // `draws_whole` lists) leaves the wait to us: without it, llvmpipe's
    // threads were still drawing when the frame went to the screen, and
    // a live stick's panel stayed partly black.
    if frame.needs_sync() {
        if let PrimaryPlaneElement::Swapchain(element) = &frame.primary_element {
            let _ = element.sync.wait();
        }
    }
    let mut feedback = OutputPresentationFeedback::new(output);
    for window in state.space.elements() {
        window.take_presentation_feedback(
            &mut feedback,
            surface_primary_scanout_output,
            |surface, _| surface_presentation_feedback_flags_from_states(surface, &frame.states),
        );
    }
    match compositor.queue_frame(Some(feedback)) {
        Ok(()) => Drawn::Queued,
        Err(e) => {
            eprintln!("edel-compositor: {}", messages::frame_not_shown(e));
            Drawn::Failed
        }
    }
}

/// A new input device's options (M4.6b): tapping a touchpad clicks and
/// typing pauses it, as most laptops' owners expect; presets change them
/// from M5.4.
fn configure(mut device: smithay::reexports::input::Device) {
    if device.config_tap_finger_count() > 0 {
        let _ = device.config_tap_set_enabled(true);
    }
    if device.config_dwt_is_available() {
        let _ = device.config_dwt_set_enabled(true);
    }
}

/// Logs a screen's first frame; the first screen's also writes the health
/// file. Outside an Edel OS session (no `/run/edel/session`) only the log
/// line appears.
fn announce(output: &Output, first: bool) {
    let size: Size<i32, _> = output.current_mode().map(|m| m.size).unwrap_or_default();
    let line = format!("output {} {}x{} ready", output.name(), size.w, size.h);
    eprintln!("edel-compositor: {line}");
    if first {
        write_ready(&line);
    }
}

/// Writes the health file, in an Edel OS session.
fn write_ready(line: &str) {
    let path = std::path::Path::new(READY);
    if path.parent().is_some_and(|dir| dir.is_dir()) {
        if let Err(e) = edel::files::replace(path, format!("{line}\n").as_bytes()) {
            eprintln!("edel-compositor: {}", messages::ready_not_written(READY, e));
        }
    }
}

/// Once frames are being drawn, a timer logs the telemetry when the screen
/// has been still for [`QUIET`]; nothing wakes the compositor while idle.
/// Marks the screens dirty for the next step of an animation once a
/// refresh `interval` has passed without a frame; the event loop then
/// draws them. While clients' frames come anyway, each of them steps the
/// animation, so it adds no frame of its own: on a virtual GPU, which
/// shows a frame the moment it is queued, an extra frame would make the
/// next client frame wait for it.
fn arm_animation(handle: &LoopHandle<'static, Edel>, state: &mut Edel, interval: Duration) {
    if state.animation_armed {
        return;
    }
    state.animation_armed = true;
    let result = handle.insert_source(
        Timer::from_duration(interval),
        move |_, _, state: &mut Edel| {
            let since = state.last_frame.map_or(interval, |at| at.elapsed());
            if since < interval && state.moving() {
                return TimeoutAction::ToDuration(interval - since);
            }
            state.animation_armed = false;
            state.dirty = true;
            TimeoutAction::Drop
        },
    );
    if let Err(e) = result {
        eprintln!("edel-compositor: the animation timer did not start: {e}");
        state.animation_armed = false;
        state.dirty = true;
    }
}

fn arm_report(handle: &LoopHandle<'static, Edel>, state: &mut Edel) {
    if state.report_armed {
        return;
    }
    state.report_armed = true;
    let result =
        handle.insert_source(
            Timer::from_duration(QUIET),
            |_, _, state: &mut Edel| match state.telemetry.still_for(QUIET) {
                Some(wait) => TimeoutAction::ToDuration(wait),
                None => {
                    eprintln!("edel-compositor: {}", state.telemetry.summary());
                    state.report_armed = false;
                    TimeoutAction::Drop
                }
            },
        );
    if let Err(e) = result {
        eprintln!("edel-compositor: the telemetry timer did not start: {e}");
        state.report_armed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_card_ends_only_a_session_on_the_firmwares_picture() {
        use std::path::Path;
        assert!(is_card(Path::new("/dev/dri/card1")));
        assert!(!is_card(Path::new("/dev/dri/renderD128")));
        assert!(!is_card(Path::new("/dev/dri/card")));
        assert!(!is_card(Path::new("/sys/class/drm/card1-DP-1")));
        assert!(is_firmware("simpledrm") && is_firmware("efidrm"));
        assert!(!is_firmware("i915") && !is_firmware("bochs-drm"));
    }

    #[test]
    fn framebuffer_drivers_draw_whole_frames_and_gpus_do_not() {
        assert!(draws_whole("simpledrm"));
        assert!(draws_whole("bochs-drm"));
        assert!(!draws_whole("i915"));
        assert!(!draws_whole("virtio_gpu"));
        assert!(!draws_whole(""));
    }

    #[test]
    fn the_first_card_whose_file_exists_wins() {
        let p = |s: &str| std::path::PathBuf::from(s);
        let only = |live: &'static [&'static str]| {
            move |path: &Path| live.iter().any(|l| path == Path::new(l))
        };
        // The primary card, when its file is there.
        assert_eq!(
            pick_gpu(
                Some(p("/dev/dri/card0")),
                vec![p("/dev/dri/card0")],
                &[],
                only(&["/dev/dri/card0"])
            ),
            Some(p("/dev/dri/card0"))
        );
        // The framebuffer's card0 went and the driver's card came back as
        // card1, which udev lists while still calling card0 primary.
        assert_eq!(
            pick_gpu(
                Some(p("/dev/dri/card0")),
                vec![p("/dev/dri/card0"), p("/dev/dri/card1")],
                &[p("/dev/dri/card1")],
                only(&["/dev/dri/card1"])
            ),
            Some(p("/dev/dri/card1"))
        );
        // udev has not heard of card1 yet, but its file is there.
        assert_eq!(
            pick_gpu(
                Some(p("/dev/dri/card0")),
                vec![p("/dev/dri/card0")],
                &[p("/dev/dri/card1")],
                only(&["/dev/dri/card1"])
            ),
            Some(p("/dev/dri/card1"))
        );
        // Nothing there yet: wait for the card udev names.
        assert_eq!(
            pick_gpu(Some(p("/dev/dri/card0")), vec![], &[], only(&[])),
            Some(p("/dev/dri/card0"))
        );
        assert_eq!(pick_gpu(None, vec![], &[], only(&[])), None);
    }

    #[test]
    fn the_file_system_on_dev_is_the_last_mounted_there() {
        let mounts =
            "proc /proc proc rw 0 0\ndevtmpfs /dev devtmpfs rw 0 0\ntmpfs /dev tmpfs rw 0 0\n";
        assert_eq!(dev_mount(mounts), "tmpfs");
        assert_eq!(dev_mount("proc /proc proc rw 0 0\n"), "not mounted");
    }

    #[test]
    fn a_listing_is_sorted_and_says_empty_or_why() {
        let dir = std::env::temp_dir().join(format!("edel-listing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(listing(&dir), "empty");
        std::fs::write(dir.join("renderD128"), "").unwrap();
        std::fs::write(dir.join("card0"), "").unwrap();
        assert_eq!(listing(&dir), "card0 renderD128");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(listing(&dir), "entity not found");
    }
}
