//! Requests smithay would crash on, refused first (M8.97): a client may
//! send anything, and no client may end everyone's session. Each guard
//! answers one request the way the protocol asks, with an error for that
//! client alone, and hands every other request to smithay unchanged. A
//! guard is taken out once smithay checks the request itself.

use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_popup::XdgPopup;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_positioner::XdgPositioner;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_surface::{self, XdgSurface};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::{self, XdgToplevel};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_wm_base::XdgWmBase;
use smithay::reexports::wayland_server::backend::ClientId;
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_callback::WlCallback;
use smithay::reexports::wayland_server::protocol::wl_compositor::WlCompositor;
use smithay::reexports::wayland_server::protocol::wl_region::WlRegion;
use smithay::reexports::wayland_server::protocol::wl_shm::{Error as ShmError, WlShm};
use smithay::reexports::wayland_server::protocol::wl_shm_pool::{self, WlShmPool};
use smithay::reexports::wayland_server::protocol::wl_subcompositor::WlSubcompositor;
use smithay::reexports::wayland_server::protocol::wl_subsurface::{
    self, Error as SubsurfaceError, WlSubsurface,
};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, delegate_dispatch,
    delegate_global_dispatch,
};
use smithay::wayland::compositor::{
    CompositorState, RegionUserData, SubsurfaceUserData, SurfaceUserData,
};
use smithay::wayland::shell::xdg::{
    XdgPositionerUserData, XdgShellState, XdgShellSurfaceUserData, XdgSurfaceUserData,
    XdgWmBaseUserData,
};
use smithay::wayland::shm::{ShmBufferUserData, ShmPoolUserData, ShmState};

use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_wm_base;
use smithay::wayland::compositor::{get_role, with_states};
use smithay::wayland::shell::xdg::{PopupSurface, XDG_POPUP_ROLE, XdgPopupSurfaceData};

use smithay::reexports::wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use smithay::reexports::wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_v1::{
    self, ZwpVirtualKeyboardV1,
};
use smithay::wayland::virtual_keyboard::{
    VirtualKeyboardManagerGlobalData, VirtualKeyboardManagerState, VirtualKeyboardUserData,
};
use std::os::fd::OwnedFd;

use crate::state::Edel;

delegate_global_dispatch!(Edel: [ZwpVirtualKeyboardManagerV1: VirtualKeyboardManagerGlobalData] => VirtualKeyboardManagerState);
delegate_dispatch!(Edel: [ZwpVirtualKeyboardManagerV1: ()] => VirtualKeyboardManagerState);

/// The largest keymap a virtual keyboard may send: a full keymap is
/// about 60 KiB.
pub const KEYMAP_MOST: usize = 1 << 20;

/// A sealed copy of the first `size` bytes of a client's keymap file, or
/// `None` when the file holds fewer or `size` is past `KEYMAP_MOST`.
/// smithay 0.7 maps the client's own file `size` bytes long, and reading
/// past its end, or past where the client cut it afterwards, is a SIGBUS
/// that ended the compositor (found by the random protocol test of
/// 2026-12-21); a copy only we hold cannot shrink.
pub fn sealed_copy(fd: &OwnedFd, size: usize) -> Option<OwnedFd> {
    use rustix::fs::{MemfdFlags, SealFlags};
    if size == 0 || size > KEYMAP_MOST {
        return None;
    }
    let mut bytes = vec![0; size];
    let mut done = 0;
    while done < size {
        match rustix::io::pread(fd, &mut bytes[done..], done as u64) {
            Ok(0) => return None,
            Ok(n) => done += n,
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return None,
        }
    }
    let copy = rustix::fs::memfd_create(
        "edel-keymap",
        MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
    )
    .ok()?;
    let mut written = 0;
    while written < size {
        match rustix::io::write(&copy, &bytes[written..]) {
            Ok(n) => written += n,
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return None,
        }
    }
    rustix::fs::fcntl_add_seals(
        &copy,
        SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE | SealFlags::SEAL,
    )
    .ok()?;
    Some(copy)
}

impl Dispatch<ZwpVirtualKeyboardV1, VirtualKeyboardUserData<Edel>> for Edel {
    fn request(
        state: &mut Self,
        client: &Client,
        keyboard: &ZwpVirtualKeyboardV1,
        request: zwp_virtual_keyboard_v1::Request,
        data: &VirtualKeyboardUserData<Edel>,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let request = match request {
            zwp_virtual_keyboard_v1::Request::Keymap { format, fd, size } => {
                // A keymap that cannot be copied is left out, as smithay
                // leaves out one it cannot read.
                let Some(fd) = sealed_copy(&fd, size as usize) else {
                    return;
                };
                zwp_virtual_keyboard_v1::Request::Keymap { format, fd, size }
            }
            other => other,
        };
        <VirtualKeyboardManagerState as Dispatch<
            ZwpVirtualKeyboardV1,
            VirtualKeyboardUserData<Edel>,
            Edel,
        >>::request(state, client, keyboard, request, data, dh, init);
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        keyboard: &ZwpVirtualKeyboardV1,
        data: &VirtualKeyboardUserData<Edel>,
    ) {
        <VirtualKeyboardManagerState as Dispatch<
            ZwpVirtualKeyboardV1,
            VirtualKeyboardUserData<Edel>,
            Edel,
        >>::destroyed(state, client, keyboard, data);
    }
}

/// How deep a chain of popups may go before it counts as a loop: menus in
/// menus never go near it.
pub const POPUP_DEPTH: usize = 64;

/// Whether following `parent_of` up from `start` comes back to `own` or
/// runs past `POPUP_DEPTH`, either of which smithay 0.7's
/// `find_popup_root_surface` would follow for ever, freezing the whole
/// desktop (found by the random protocol test of 2026-12-21: a popup made
/// the parent of itself).
pub fn chain_loops<T: PartialEq>(
    start: Option<T>,
    own: &T,
    parent_of: impl Fn(&T) -> Option<T>,
) -> bool {
    let mut cur = start;
    for _ in 0..=POPUP_DEPTH {
        match cur {
            None => return false,
            Some(ref surface) if surface == own => return true,
            Some(ref surface) => cur = parent_of(surface),
        }
    }
    true
}

/// Whether `popup`'s parents loop back to it (M8.97); a popup that does
/// loses its parent, so nothing walks the loop again, and is refused with
/// xdg-shell's `invalid_popup_parent`, which ends only that client.
pub fn refuse_looping_popup(popup: &PopupSurface) -> bool {
    let own = popup.wl_surface().clone();
    let loops = chain_loops(popup.get_parent_surface(), &own, |surface| {
        if get_role(surface) != Some(XDG_POPUP_ROLE) {
            return None;
        }
        with_states(surface, |states| {
            states
                .data_map
                .get::<XdgPopupSurfaceData>()
                .and_then(|data| data.lock().ok()?.parent.clone())
        })
    });
    if loops {
        // Cut the loop first: the popup's end still walks its parents
        // (`popup_destroyed`, smithay's own trees), and must stop.
        with_states(&own, |states| {
            if let Some(mut data) = states
                .data_map
                .get::<XdgPopupSurfaceData>()
                .and_then(|data| data.lock().ok())
            {
                data.parent = None;
            }
        });
        // The error is xdg_wm_base's, but smithay keeps the popup's
        // xdg_wm_base to itself, so it goes on the popup: the client is
        // cut off all the same.
        popup.xdg_popup().post_error(
            xdg_wm_base::Error::InvalidPopupParent,
            "a popup's parents may not lead back to it",
        );
    }
    loops
}

// smithay's delegate_compositor! and delegate_shm!, but for wl_subsurface
// and wl_shm_pool, which the guards below take first.
delegate_global_dispatch!(Edel: [WlCompositor: ()] => CompositorState);
delegate_global_dispatch!(Edel: [WlSubcompositor: ()] => CompositorState);
delegate_dispatch!(Edel: [WlCompositor: ()] => CompositorState);
delegate_dispatch!(Edel: [WlSurface: SurfaceUserData] => CompositorState);
delegate_dispatch!(Edel: [WlRegion: RegionUserData] => CompositorState);
delegate_dispatch!(Edel: [WlCallback: ()] => CompositorState);
delegate_dispatch!(Edel: [WlSubcompositor: ()] => CompositorState);
delegate_global_dispatch!(Edel: [WlShm: ()] => ShmState);
delegate_dispatch!(Edel: [WlShm: ()] => ShmState);
delegate_dispatch!(Edel: [WlBuffer: ShmBufferUserData] => ShmState);
// And delegate_xdg_shell!, but for xdg_surface and xdg_toplevel.
delegate_global_dispatch!(Edel: [XdgWmBase: ()] => XdgShellState);
delegate_dispatch!(Edel: [XdgWmBase: XdgWmBaseUserData] => XdgShellState);
delegate_dispatch!(Edel: [XdgPositioner: XdgPositionerUserData] => XdgShellState);
delegate_dispatch!(Edel: [XdgPopup: XdgShellSurfaceUserData] => XdgShellState);

/// Whether a window geometry is allowed: xdg-shell calls a size of zero
/// or less an `invalid_size` error, which smithay 0.7 does not raise, so
/// a negative size reached our layout (found by the random protocol test
/// of 2026-12-21).
pub fn geometry_allowed(width: i32, height: i32) -> bool {
    width > 0 && height > 0
}

/// Whether a minimum or maximum size is allowed: zero means no limit, and
/// a negative one is xdg-shell's `invalid_size` error.
pub fn limit_allowed(width: i32, height: i32) -> bool {
    width >= 0 && height >= 0
}

impl Dispatch<XdgSurface, XdgSurfaceUserData> for Edel {
    fn request(
        state: &mut Self,
        client: &Client,
        surface: &XdgSurface,
        request: xdg_surface::Request,
        data: &XdgSurfaceUserData,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let xdg_surface::Request::SetWindowGeometry { width, height, .. } = request {
            if !geometry_allowed(width, height) {
                surface.post_error(
                    xdg_surface::Error::InvalidSize,
                    "the window geometry must be at least 1x1",
                );
                return;
            }
        }
        <XdgShellState as Dispatch<XdgSurface, XdgSurfaceUserData, Edel>>::request(
            state, client, surface, request, data, dh, init,
        );
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        surface: &XdgSurface,
        data: &XdgSurfaceUserData,
    ) {
        <XdgShellState as Dispatch<XdgSurface, XdgSurfaceUserData, Edel>>::destroyed(
            state, client, surface, data,
        );
    }
}

impl Dispatch<XdgToplevel, XdgShellSurfaceUserData> for Edel {
    fn request(
        state: &mut Self,
        client: &Client,
        toplevel: &XdgToplevel,
        request: xdg_toplevel::Request,
        data: &XdgShellSurfaceUserData,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let xdg_toplevel::Request::SetMinSize { width, height }
        | xdg_toplevel::Request::SetMaxSize { width, height } = request
        {
            if !limit_allowed(width, height) {
                toplevel.post_error(
                    xdg_toplevel::Error::InvalidSize,
                    "a minimum or maximum size cannot be negative",
                );
                return;
            }
        }
        <XdgShellState as Dispatch<XdgToplevel, XdgShellSurfaceUserData, Edel>>::request(
            state, client, toplevel, request, data, dh, init,
        );
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        toplevel: &XdgToplevel,
        data: &XdgShellSurfaceUserData,
    ) {
        <XdgShellState as Dispatch<XdgToplevel, XdgShellSurfaceUserData, Edel>>::destroyed(
            state, client, toplevel, data,
        );
    }
}

/// Whether `wl_subsurface.place_above` or `place_below` names a surface
/// other than the subsurface's own: smithay 0.7 reorders a surface placed
/// against itself past the end of its parent's list and panics.
pub fn sibling_allowed(own: &WlSurface, sibling: &WlSurface) -> bool {
    own != sibling
}

impl Dispatch<WlSubsurface, SubsurfaceUserData> for Edel {
    fn request(
        state: &mut Self,
        client: &Client,
        subsurface: &WlSubsurface,
        request: wl_subsurface::Request,
        data: &SubsurfaceUserData,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wl_subsurface::Request::PlaceAbove { sibling }
        | wl_subsurface::Request::PlaceBelow { sibling } = &request
        {
            if !sibling_allowed(data.surface(), sibling) {
                subsurface.post_error(
                    SubsurfaceError::BadSurface,
                    "Provided surface is not a sibling or parent.",
                );
                return;
            }
        }
        <CompositorState as Dispatch<WlSubsurface, SubsurfaceUserData, Edel>>::request(
            state, client, subsurface, request, data, dh, init,
        );
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        subsurface: &WlSubsurface,
        data: &SubsurfaceUserData,
    ) {
        <CompositorState as Dispatch<WlSubsurface, SubsurfaceUserData, Edel>>::destroyed(
            state, client, subsurface, data,
        );
    }
}

/// Whether `wl_shm_pool.resize` asks for a size smithay 0.7 can take:
/// it unwraps the size as non-zero after posting its own error, so 0 or
/// less ended the compositor.
pub fn pool_size_allowed(size: i32) -> bool {
    size > 0
}

impl Dispatch<WlShmPool, ShmPoolUserData> for Edel {
    fn request(
        state: &mut Self,
        client: &Client,
        pool: &WlShmPool,
        request: wl_shm_pool::Request,
        data: &ShmPoolUserData,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm_pool::Request::Resize { size } = request {
            if !pool_size_allowed(size) {
                pool.post_error(ShmError::InvalidFd, "invalid wl_shm_pool size");
                return;
            }
        }
        <ShmState as Dispatch<WlShmPool, ShmPoolUserData, Edel>>::request(
            state, client, pool, request, data, dh, init,
        );
    }

    fn destroyed(state: &mut Self, client: ClientId, pool: &WlShmPool, data: &ShmPoolUserData) {
        <ShmState as Dispatch<WlShmPool, ShmPoolUserData, Edel>>::destroyed(
            state, client, pool, data,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keymap_is_copied_only_when_the_file_holds_it() {
        let file = rustix::fs::memfd_create("test", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
        rustix::io::write(&file, b"xkb_keymap {};").unwrap();
        assert!(sealed_copy(&file, 14).is_some());
        assert!(sealed_copy(&file, 15).is_none(), "past the file's end");
        assert!(sealed_copy(&file, 0).is_none());
        assert!(sealed_copy(&file, KEYMAP_MOST + 1).is_none());
        let copy = sealed_copy(&file, 14).unwrap();
        assert!(
            rustix::fs::ftruncate(&copy, 1).is_err(),
            "the copy cannot shrink"
        );
    }

    #[test]
    fn a_popup_chain_that_comes_back_or_never_ends_loops() {
        // Surfaces as numbers, each one's parent from a table.
        let parents = [None, Some(0), Some(1), Some(3), Some(5), Some(4)];
        let up = |s: &usize| parents[*s];
        assert!(!chain_loops(Some(1), &2, up), "2 under 1 under 0 ends at 0");
        assert!(chain_loops(Some(3), &3, up), "a popup its own parent");
        assert!(chain_loops(Some(4), &5, up), "5 and 4 each other's parent");
        assert!(
            chain_loops(Some(0usize), &99, |s| Some(s + 1)),
            "past the depth"
        );
        assert!(!chain_loops(None, &1usize, up), "no parent");
    }

    #[test]
    fn window_sizes_below_xdg_shells_floor_are_refused() {
        assert!(!geometry_allowed(0, 10));
        assert!(!geometry_allowed(-2, 1));
        assert!(geometry_allowed(1, 1));
        assert!(limit_allowed(0, 0));
        assert!(!limit_allowed(1, -76));
        assert!(!limit_allowed(i32::MIN, 5));
    }

    #[test]
    fn a_pool_of_no_bytes_or_less_is_refused() {
        assert!(!pool_size_allowed(0));
        assert!(!pool_size_allowed(-1));
        assert!(!pool_size_allowed(i32::MIN));
        assert!(pool_size_allowed(1));
        assert!(pool_size_allowed(i32::MAX));
    }
}
