//! `edel-testclient --bad-requests` (roadmap M8.97): sends, each on a
//! connection of its own, a request smithay 0.7 ended the compositor on,
//! as the random protocol test of 2026-12-21 found, and prints how the
//! compositor answered:
//!
//!     bad request shm-resize-0: refused
//!     bad request subsurface-above-itself: refused
//!     bad request screencopy-negative: failed
//!     bad request popup-parent-itself: refused
//!     bad request keymap-past-its-file: survived
//!
//! A protocol error for that client alone is `refused`; a screencopy
//! frame the compositor turns down is `failed`; a request it quietly left
//! out is `survived`. A connection lost with no error means the
//! compositor died, and the run fails.

use std::os::fd::AsFd;

use anyhow::{Context, Result, bail};
use smithay_client_toolkit::reexports::client::backend::WaylandError;
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::globals::{GlobalListContents, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::{
    wl_compositor, wl_output, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_subcompositor,
    wl_subsurface, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, DispatchError, QueueHandle};
use smithay_client_toolkit::reexports::protocols::xdg::shell::client::{
    xdg_popup, xdg_positioner, xdg_surface, xdg_wm_base,
};
use smithay_client_toolkit::reexports::protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1, zwp_virtual_keyboard_v1,
};
use smithay_client_toolkit::reexports::protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1, zwlr_screencopy_manager_v1,
};

#[derive(Default)]
struct Bad {
    failed: bool,
}

pub fn run() -> Result<()> {
    for (name, case) in [
        (
            "shm-resize-0",
            shm_resize_0 as fn(&Connection, &mut Ctx) -> Result<()>,
        ),
        ("subsurface-above-itself", subsurface_above_itself),
        ("screencopy-negative", screencopy_negative),
        ("popup-parent-itself", popup_parent_itself),
        ("keymap-past-its-file", keymap_past_its_file),
    ] {
        let connection = Connection::connect_to_env().context("connecting to the compositor")?;
        let (globals, mut queue) =
            registry_queue_init::<Bad>(&connection).context("reading the globals")?;
        let mut ctx = Ctx {
            globals,
            qh: queue.handle(),
        };
        case(&connection, &mut ctx)?;
        let mut bad = Bad::default();
        let answer = match queue.roundtrip(&mut bad) {
            Err(DispatchError::Backend(WaylandError::Protocol(_))) => "refused",
            Err(e) => bail!(
                "bad request {name}: the connection ended with no protocol error ({e}); did the compositor die?"
            ),
            Ok(_) if bad.failed => "failed",
            Ok(_) => "survived",
        };
        println!("bad request {name}: {answer}");
    }
    Ok(())
}

struct Ctx {
    globals: GlobalList,
    qh: QueueHandle<Bad>,
}

fn shm_resize_0(_: &Connection, ctx: &mut Ctx) -> Result<()> {
    let shm: wl_shm::WlShm = ctx.globals.bind(&ctx.qh, 1..=1, ()).context("no wl_shm")?;
    let file = memfd()?;
    let pool = shm.create_pool(file.as_fd(), 4096, &ctx.qh, ());
    pool.resize(0);
    Ok(())
}

fn subsurface_above_itself(_: &Connection, ctx: &mut Ctx) -> Result<()> {
    let compositor: wl_compositor::WlCompositor = ctx
        .globals
        .bind(&ctx.qh, 1..=4, ())
        .context("no wl_compositor")?;
    let subcompositor: wl_subcompositor::WlSubcompositor = ctx
        .globals
        .bind(&ctx.qh, 1..=1, ())
        .context("no wl_subcompositor")?;
    let parent = compositor.create_surface(&ctx.qh, ());
    let child = compositor.create_surface(&ctx.qh, ());
    let subsurface = subcompositor.get_subsurface(&child, &parent, &ctx.qh, ());
    subsurface.place_above(&child);
    Ok(())
}

fn screencopy_negative(_: &Connection, ctx: &mut Ctx) -> Result<()> {
    let manager: zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1 = ctx
        .globals
        .bind(&ctx.qh, 1..=3, ())
        .context("no zwlr_screencopy_manager_v1")?;
    let output: wl_output::WlOutput = ctx
        .globals
        .bind(&ctx.qh, 1..=4, ())
        .context("no wl_output")?;
    manager.capture_output_region(0, &output, -20, 0, -20, 1, &ctx.qh, ());
    Ok(())
}

fn popup_parent_itself(_: &Connection, ctx: &mut Ctx) -> Result<()> {
    let compositor: wl_compositor::WlCompositor = ctx
        .globals
        .bind(&ctx.qh, 1..=4, ())
        .context("no wl_compositor")?;
    let wm: xdg_wm_base::XdgWmBase = ctx
        .globals
        .bind(&ctx.qh, 1..=6, ())
        .context("no xdg_wm_base")?;
    let positioner = wm.create_positioner(&ctx.qh, ());
    positioner.set_size(10, 10);
    positioner.set_anchor_rect(0, 0, 1, 1);
    let surface = compositor.create_surface(&ctx.qh, ());
    let xdg = wm.get_xdg_surface(&surface, &ctx.qh, ());
    xdg.get_popup(Some(&xdg), &positioner, &ctx.qh, ());
    Ok(())
}

fn keymap_past_its_file(_: &Connection, ctx: &mut Ctx) -> Result<()> {
    let seat: wl_seat::WlSeat = ctx.globals.bind(&ctx.qh, 1..=7, ()).context("no wl_seat")?;
    let manager: zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 = ctx
        .globals
        .bind(&ctx.qh, 1..=1, ())
        .context("no zwp_virtual_keyboard_manager_v1")?;
    let keyboard = manager.create_virtual_keyboard(&seat, &ctx.qh, ());
    // A file of 4096 bytes said to be 65536: reading past its end was a
    // SIGBUS.
    let file = memfd()?;
    keyboard.keymap(1, file.as_fd(), 65536);
    Ok(())
}

/// Four kilobytes of shared memory for the pool.
fn memfd() -> Result<std::fs::File> {
    let fd = unsafe { libc::memfd_create(c"edel-bad".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        bail!("memfd_create: {}", std::io::Error::last_os_error());
    }
    // SAFETY: memfd_create returned a new file descriptor we own.
    let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(fd) };
    file.set_len(4096).context("sizing the pool")?;
    Ok(file)
}

impl Dispatch<zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1, ()> for Bad {
    fn event(
        state: &mut Self,
        _: &zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_screencopy_frame_v1::Event::Failed = event {
            state.failed = true;
        }
    }
}

macro_rules! ignore {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for Bad {
            fn event(_: &mut Self, _: &$t, _: <$t as smithay_client_toolkit::reexports::client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_compositor::WlCompositor,
    wl_subcompositor::WlSubcompositor,
    wl_surface::WlSurface,
    wl_subsurface::WlSubsurface,
    wl_output::WlOutput,
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
    xdg_wm_base::XdgWmBase,
    xdg_positioner::XdgPositioner,
    xdg_surface::XdgSurface,
    xdg_popup::XdgPopup,
    wl_seat::WlSeat,
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1
);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Bad {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
