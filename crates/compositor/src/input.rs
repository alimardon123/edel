//! Keyboard and pointer for both backends (M4.2b, M4.3, M4.4): keys go to
//! the focused window; the pointer moves, a click focuses and raises the
//! window under it. A window's title bar moves it when dragged and
//! maximizes it on a double click; its buttons act when released over
//! them; its edges resize it. Super with the left button moves any window,
//! with the right button resizes it from the nearest corner, and the
//! keyboard shortcuts of `[shortcuts]` act (`shortcuts.rs`, M5.13a: by
//! default Super+Q closes the focused window, Super+Y switches the
//! workspace between floating and tiling and Super+T opens a terminal).
//! Wheels and touchpads scroll the window
//! under the pointer, and pens reach windows through `zwp_tablet_v2`
//! (M4.6b). Ctrl+Alt+F1 to F12 ask for a virtual terminal,
//! which only a real seat can switch to, so a person can always reach a
//! text console.

use smithay::backend::input::{
    AbsolutePositionEvent, Axis, AxisSource, ButtonState, Device, DeviceCapability, Event,
    GestureBeginEvent, GestureEndEvent, GesturePinchUpdateEvent, GestureSwipeUpdateEvent,
    InputBackend, InputEvent, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    PointerMotionEvent, ProximityState, Switch, SwitchState, SwitchToggleEvent,
    TabletToolButtonEvent, TabletToolEvent, TabletToolProximityEvent, TabletToolTipEvent,
    TabletToolTipState,
};
use smithay::desktop::{LayerSurface, Window, WindowSurfaceType};
use smithay::input::keyboard::{FilterResult, xkb};
use smithay::input::pointer::{
    AxisFrame, ButtonEvent, Focus, GrabStartData, MotionEvent, RelativeMotionEvent,
};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Serial};
use smithay::wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat;
use smithay::wayland::tablet_manager::{TabletDescriptor, TabletSeatTrait};

use edel_compositor::frame::{self, Button, Hit};
use edel_compositor::layout::Direction;
use edel_compositor::room::same_glass;

use crate::grabs::{Kind, WindowGrab, nearest_corner};
use crate::shortcuts::Act;
use crate::state::Edel;
use crate::workspaces::Swipe;

/// Linux's codes for the left and right mouse buttons (`BTN_LEFT`,
/// `BTN_RIGHT`).
const BUTTON_LEFT: u32 = 0x110;
const BUTTON_RIGHT: u32 = 0x111;

/// Two clicks on a title bar this close together, in milliseconds, are a
/// double click.
const DOUBLE_CLICK: u32 = 400;

/// What a key the compositor keeps from the windows does.
enum Action {
    /// Ctrl+Alt+F1 to F12: that virtual terminal.
    Vt(i32),
    Shortcut(crate::shortcuts::Act),
    /// The switcher closes, switching or not (M5.3c).
    SwitcherDone(bool),
    /// A volume or brightness key, for shell-ui (M5.9c).
    Media(&'static str),
    /// A key typed into the overview's search (M5.2j-b3): its keysym and
    /// the character it types, if any.
    Search(u32, Option<char>),
    /// The menu key, or Shift+F10, with no surface holding the keyboard:
    /// the desktop's menu (M8.107).
    DesktopMenu,
    /// A shortcut that does nothing where a password is asked
    /// (`Edel::at_the_door`): kept, so it types no letter into it.
    Kept,
}

/// What is under the pointer.
pub enum Under {
    /// A window's surface, at the given place on screen.
    Surface(Window, WlSurface, Point<f64, Logical>),
    /// A panel's or background's surface (M5.1a).
    Layer(LayerSurface, WlSurface, Point<f64, Logical>),
    /// A part of the frame the compositor draws round a window.
    Frame(Window, Hit),
    Nothing,
}

impl Under {
    fn window(&self) -> Option<&Window> {
        match self {
            Under::Surface(window, ..) | Under::Frame(window, _) => Some(window),
            Under::Layer(..) | Under::Nothing => None,
        }
    }

    /// The surface that gets the pointer's events, if any.
    fn focus(self) -> Option<(WlSurface, Point<f64, Logical>)> {
        match self {
            Under::Surface(_, surface, at) | Under::Layer(_, surface, at) => Some((surface, at)),
            _ => None,
        }
    }
}

impl Edel {
    /// Handles one input event; returns the virtual terminal Ctrl+Alt+F1
    /// to F12 asked for.
    pub fn input<B: InputBackend>(&mut self, event: InputEvent<B>) -> Option<i32> {
        let serial = SERIAL_COUNTER.next_serial();
        // Any input is activity for the idle notifications (M7.8).
        self.idle_notifier.notify_activity(&self.seat);
        // Input turns the screens on again (M7.16b).
        self.screens_on();
        self.forget_ended_menu();
        match event {
            InputEvent::Keyboard { event } => {
                let pressed = event.state() == KeyState::Pressed;
                // Typed into, the focused window's app is asked whether
                // it answers (M8.53b).
                if pressed {
                    if let Some(window) = self.focused_window() {
                        self.ping(&window);
                    }
                }
                // Every key down on the seat, this one included.
                let down = event.count();
                let mut tapped = None;
                let mut ending = None;
                let keyboard = self.seat.get_keyboard()?;
                // With no surface holding the keyboard, the menu keys ask
                // for the desktop's menu (M8.107).
                let nothing_focused = keyboard.current_focus().is_none();
                // The focused surface may ask for its keys without ours
                // (M5.13b): then no shortcut acts, only the terminals and
                // the keys every keyboard has.
                let inhibited = keyboard.current_focus().is_some_and(|surface| {
                    self.seat
                        .keyboard_shortcuts_inhibitor_for_surface(&surface)
                        .is_some_and(|inhibitor| inhibitor.is_active())
                });
                let action = keyboard.input(
                    self,
                    event.key_code(),
                    event.state(),
                    serial,
                    event.time_msec(),
                    |state, modifiers, keysym| {
                        let sym = keysym.modified_sym().raw();
                        if state.log_keys {
                            eprintln!(
                                "edel-compositor: key {:#x} {} logo {} ctrl {} alt {} shift {}, {} down, overview {}",
                                sym,
                                if pressed { "pressed" } else { "released" },
                                modifiers.logo,
                                modifiers.ctrl,
                                modifiers.alt,
                                modifiers.shift,
                                down,
                                state.overview.is_some()
                            );
                        }
                        // A question (M8.114) gets every key: no shortcut,
                        // no other terminal.
                        if state.asking() {
                            return FilterResult::Forward;
                        }
                        let vts =
                            xkb::keysyms::KEY_XF86Switch_VT_1..=xkb::keysyms::KEY_XF86Switch_VT_12;
                        // Keys where a Latin layout has them, whatever the
                        // layout.
                        let latin = keysym.raw_latin_sym_or_raw_current_sym();
                        // At the lock screen (M5.10) and the login screen,
                        // the keys go to that screen and no shortcut acts;
                        // the volume and brightness keys, another terminal
                        // and the next keyboard layout still work.
                        if state.at_the_door() {
                            state.tap = None;
                            return if pressed && vts.contains(&sym) {
                                FilterResult::Intercept(Action::Vt(
                                    (sym - xkb::keysyms::KEY_XF86Switch_VT_1 + 1) as i32,
                                ))
                            } else if let Some(name) =
                                crate::shortcuts::media_key(sym).filter(|_| pressed)
                            {
                                FilterResult::Intercept(Action::Media(name))
                            } else if let Some(act) =
                                crate::shortcuts::find(&state.bindings, modifiers, latin)
                                    .filter(|_| pressed)
                                    // Locked, Super+L asks the lock screen
                                    // for its editor (M5.10c7h).
                                    .filter(|act| {
                                        !(state.is_locked() && act.heard_by_the_lock())
                                    })
                            {
                                FilterResult::Intercept(if act.at_the_door() {
                                    Action::Shortcut(act)
                                } else {
                                    Action::Kept
                                })
                            } else {
                                FilterResult::Forward
                            };
                        }
                        // Locking the screen stays a person's own key, so no
                        // app holding the keys can keep the screen unlocked.
                        let bound = crate::shortcuts::find(&state.bindings, modifiers, latin)
                            .filter(|act| !inhibited || matches!(act, Act::Lock));
                        // A modifier pressed alone and let go with nothing
                        // between is a tap (the launcher's Super); the app
                        // still hears both.
                        let modifier = keysym.modified_sym();
                        if pressed {
                            state.tap = (crate::shortcuts::is_tap_key(modifier) && down == 1)
                                .then_some(modifier);
                        } else if state.tap.take() == Some(modifier) {
                            tapped = Some(modifier);
                        }
                        // The switcher, while open: Escape leaves things as
                        // they were, and letting go of its modifiers
                        // switches; the app still hears that release.
                        if state.switcher.is_some() {
                            if pressed && sym == xkb::keysyms::KEY_Escape {
                                return FilterResult::Intercept(Action::SwitcherDone(false));
                            }
                            if !pressed
                                && !crate::shortcuts::holds_switcher(&state.bindings, modifiers)
                            {
                                ending = Some(true);
                            }
                        }
                        // The overview, while open, keeps the keys from the
                        // windows: Escape leaves it, shortcuts still work.
                        if pressed
                            && state.overview.is_some()
                            && bound.is_none()
                            && !vts.contains(&sym)
                            && crate::shortcuts::media_key(sym).is_none()
                        {
                            // Every other key goes to its search, Escape too,
                            // which first empties what was typed.
                            let typed =
                                keysym.modified_sym().key_char().filter(|c| !c.is_control());
                            return FilterResult::Intercept(Action::Search(sym, typed));
                        }
                        if !pressed {
                            FilterResult::Forward
                        } else if vts.contains(&sym) {
                            FilterResult::Intercept(Action::Vt(
                                (sym - xkb::keysyms::KEY_XF86Switch_VT_1 + 1) as i32,
                            ))
                        } else if let Some(name) = crate::shortcuts::media_key(sym) {
                            FilterResult::Intercept(Action::Media(name))
                        } else if let Some(act) = bound {
                            FilterResult::Intercept(Action::Shortcut(act))
                        } else if nothing_focused
                            && (sym == xkb::keysyms::KEY_Menu
                                || (sym == xkb::keysyms::KEY_F10
                                    && modifiers.shift
                                    && !modifiers.logo
                                    && !modifiers.ctrl
                                    && !modifiers.alt))
                        {
                            FilterResult::Intercept(Action::DesktopMenu)
                        } else {
                            FilterResult::Forward
                        }
                    },
                );
                if let Some(act) = tapped
                    .filter(|_| !inhibited)
                    .and_then(|sym| crate::shortcuts::tapped(&self.bindings, sym))
                {
                    self.shortcut(act);
                }
                if let Some(take) = ending {
                    self.switcher_done(take);
                }
                match action? {
                    Action::Vt(vt) => return Some(vt),
                    Action::Shortcut(act) => self.shortcut(act),
                    Action::SwitcherDone(take) => self.switcher_done(take),
                    Action::Media(name) => self.media_key(name),
                    Action::Search(sym, typed) => self.overview_key(sym, typed),
                    Action::DesktopMenu => self.desktop_menu_key(),
                    Action::Kept => {}
                }
            }
            InputEvent::PointerMotion { event } => {
                let pointer = self.seat.get_pointer()?;
                let from = pointer.current_location();
                let wanted = self.on_screens(from, from + event.delta())?;
                // A window that locks or confines the pointer holds it
                // (M5.23); the motion still reaches it below.
                let hold = pointer
                    .current_focus()
                    .and_then(|surface| self.hold_on(&surface, &pointer));
                let inside = hold.is_some()
                    && self.pointer_over(wanted).map(|(s, _)| s) == pointer.current_focus();
                let location = crate::everyday::constrained(from, wanted, hold, inside);
                let focus = self.pointer_over(location);
                pointer.motion(
                    self,
                    focus.clone(),
                    &MotionEvent {
                        location,
                        serial,
                        time: event.time_msec(),
                    },
                );
                pointer.relative_motion(
                    self,
                    focus,
                    &RelativeMotionEvent {
                        delta: event.delta(),
                        delta_unaccel: event.delta_unaccel(),
                        utime: event.time(),
                    },
                );
                pointer.frame(self);
                self.note_screen();
                self.dirty = true;
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let location = self.on_screen(&event)?;
                let focus = self.pointer_over(location);
                let pointer = self.seat.get_pointer()?;
                pointer.motion(
                    self,
                    focus,
                    &MotionEvent {
                        location,
                        serial,
                        time: event.time_msec(),
                    },
                );
                // A tablet places the pointer where it points, so it cannot
                // be held, but a window's lock takes effect once the
                // pointer is over it (M5.23).
                if let Some(surface) = pointer.current_focus() {
                    self.hold_on(&surface, &pointer);
                }
                pointer.frame(self);
                self.note_screen();
                self.dirty = true;
            }
            InputEvent::PointerButton { event } => {
                self.button(
                    event.button_code(),
                    event.state(),
                    serial,
                    event.time_msec(),
                )?;
            }
            // A touch screen (M9.5): its first finger is the pointer, a tap
            // a left click and a drag a drag, so every app, panel, title
            // bar and the lock screen take it as they take a mouse.
            InputEvent::TouchDown { event } => self.touch_down::<B>(&event, serial)?,
            InputEvent::TouchMotion { event } => self.touch_motion::<B>(&event, serial)?,
            InputEvent::TouchUp { event } => self.touch_up::<B>(&event, serial)?,
            InputEvent::TouchCancel { event } => self.touch_cancel::<B>(&event, serial)?,
            InputEvent::PointerAxis { event } => {
                self.tap = None;
                self.scroll::<B>(event)
            }
            // Three fingers across on a touchpad move the workspaces one to
            // one (M5.14), four up and down open and leave the overview
            // (M5.2j-b4); the swipe's end decides which it was.
            InputEvent::GestureSwipeBegin { event } => {
                self.tap = None;
                self.swipe = Some(Swipe {
                    fingers: event.fingers(),
                    dx: 0.0,
                    dy: 0.0,
                    held: None,
                });
            }
            InputEvent::GestureSwipeUpdate { event } => {
                self.swipe_moved(event.delta_x(), event.delta_y());
            }
            InputEvent::GestureSwipeEnd { event } => {
                self.swipe_ended(event.cancelled());
            }
            // Pinches and holds are the app's under the pointer, through
            // pointer-gestures (M8.60b): a map or a photo zooms with two
            // fingers. Swipes stay the desktop's, as above.
            InputEvent::GesturePinchBegin { event } => {
                self.tap = None;
                if let Some(pointer) = self.seat.get_pointer() {
                    let e = smithay::input::pointer::GesturePinchBeginEvent {
                        serial,
                        time: event.time_msec(),
                        fingers: event.fingers(),
                    };
                    pointer.gesture_pinch_begin(self, &e);
                }
            }
            InputEvent::GesturePinchUpdate { event } => {
                if let Some(pointer) = self.seat.get_pointer() {
                    let e = smithay::input::pointer::GesturePinchUpdateEvent {
                        time: event.time_msec(),
                        delta: event.delta(),
                        scale: event.scale(),
                        rotation: event.rotation(),
                    };
                    pointer.gesture_pinch_update(self, &e);
                }
            }
            InputEvent::GesturePinchEnd { event } => {
                if let Some(pointer) = self.seat.get_pointer() {
                    let e = smithay::input::pointer::GesturePinchEndEvent {
                        serial,
                        time: event.time_msec(),
                        cancelled: event.cancelled(),
                    };
                    pointer.gesture_pinch_end(self, &e);
                }
            }
            InputEvent::GestureHoldBegin { event } => {
                if let Some(pointer) = self.seat.get_pointer() {
                    let e = smithay::input::pointer::GestureHoldBeginEvent {
                        serial,
                        time: event.time_msec(),
                        fingers: event.fingers(),
                    };
                    pointer.gesture_hold_begin(self, &e);
                }
            }
            InputEvent::GestureHoldEnd { event } => {
                if let Some(pointer) = self.seat.get_pointer() {
                    let e = smithay::input::pointer::GestureHoldEndEvent {
                        serial,
                        time: event.time_msec(),
                        cancelled: event.cancelled(),
                    };
                    pointer.gesture_hold_end(self, &e);
                }
            }
            InputEvent::DeviceAdded { device } => {
                if device.has_capability(DeviceCapability::TabletTool) {
                    let tablets = self.seat.tablet_seat();
                    tablets.add_tablet::<Edel>(&self.display, &TabletDescriptor::from(&device));
                }
            }
            InputEvent::DeviceRemoved { device } => {
                if device.has_capability(DeviceCapability::TabletTool) {
                    let tablets = self.seat.tablet_seat();
                    tablets.remove_tablet(&TabletDescriptor::from(&device));
                    if tablets.count_tablets() == 0 {
                        tablets.clear_tools();
                    }
                }
            }
            InputEvent::TabletToolAxis { event } => {
                let at = self.on_screen(&event)?;
                let focus = self.pointer_over(at);
                let tablets = self.seat.tablet_seat();
                let tablet = tablets.get_tablet(&TabletDescriptor::from(&event.device()));
                let tool = tablets.get_tool(&event.tool());
                if let (Some(tablet), Some(tool)) = (tablet, tool) {
                    if event.pressure_has_changed() {
                        tool.pressure(event.pressure());
                    }
                    if event.distance_has_changed() {
                        tool.distance(event.distance());
                    }
                    if event.tilt_has_changed() {
                        tool.tilt(event.tilt());
                    }
                    if event.slider_has_changed() {
                        tool.slider_position(event.slider_position());
                    }
                    if event.rotation_has_changed() {
                        tool.rotation(event.rotation());
                    }
                    if event.wheel_has_changed() {
                        tool.wheel(event.wheel_delta(), event.wheel_delta_discrete());
                    }
                    tool.motion(at, focus, &tablet, serial, event.time_msec());
                }
                self.move_pointer(at, serial, event.time_msec());
            }
            InputEvent::TabletToolProximity { event } => {
                let at = self.on_screen(&event)?;
                let tablets = self.seat.tablet_seat();
                let display = self.display.clone();
                let tool = tablets.add_tool::<Edel>(self, &display, &event.tool());
                let tablet = tablets.get_tablet(&TabletDescriptor::from(&event.device()));
                match (event.state(), tablet) {
                    (ProximityState::In, Some(tablet)) => {
                        if let Some(focus) = self.pointer_over(at) {
                            tool.proximity_in(at, focus, &tablet, serial, event.time_msec());
                        }
                    }
                    (ProximityState::Out, _) => tool.proximity_out(event.time_msec()),
                    _ => {}
                }
                self.move_pointer(at, serial, event.time_msec());
            }
            InputEvent::TabletToolTip { event } => {
                let tool = self.seat.tablet_seat().get_tool(&event.tool())?;
                match event.tip_state() {
                    TabletToolTipState::Down => {
                        // A pen touching a window focuses it, as a click does.
                        let at = self.seat.get_pointer()?.current_location();
                        if let Some(window) = self.under(at).window().cloned() {
                            self.focus(&window);
                        }
                        tool.tip_down(serial, event.time_msec());
                    }
                    TabletToolTipState::Up => tool.tip_up(event.time_msec()),
                }
            }
            InputEvent::TabletToolButton { event } => {
                let tool = self.seat.tablet_seat().get_tool(&event.tool())?;
                tool.button(
                    event.button(),
                    event.button_state(),
                    serial,
                    event.time_msec(),
                );
            }
            // The lid (M7.8): shell-ui decides what closing it does. Other
            // switches, such as tablet mode, are not used yet.
            InputEvent::SwitchToggle { event } if event.switch() == Some(Switch::Lid) => {
                let closed = event.state() == SwitchState::On;
                eprintln!(
                    "edel-compositor: lid {}",
                    if closed { "closed" } else { "opened" }
                );
                self.tell_lid(closed);
            }
            InputEvent::SwitchToggle { event } if event.switch() == Some(Switch::TabletMode) => {
                let on = event.state() == SwitchState::On;
                eprintln!(
                    "edel-compositor: tablet mode {}",
                    if on { "on" } else { "off" }
                );
                self.tablet_mode = on;
                self.sync_shell();
            }
            _ => {}
        }
        None
    }

    /// A wheel turned or fingers slid on a touchpad: the window under the
    /// pointer scrolls, by wheel clicks where the device counts them.
    /// What a shortcut does.
    fn shortcut(&mut self, act: Act) {
        match act {
            Act::Close => {
                if let Some(window) = self.focused_window() {
                    self.close(&window);
                }
            }
            Act::Tiling => self.toggle_tiling(),
            Act::Focus(way) => self.focus_toward(way),
            Act::Swap(way) => self.swap_toward(way),
            Act::Arrange(way) => self.arrange_windows(way),
            Act::Widen => self.widen_focused(),
            Act::NextLayout => self.next_keyboard_layout(),
            Act::Fullscreen => {
                if let Some(window) = self.focused_window() {
                    self.toggle_fullscreen(&window);
                }
            }
            Act::Minimize => {
                if let Some(window) = self.focused_window() {
                    self.minimize(&window);
                }
            }
            Act::Maximize => {
                if let Some(window) = self.focused_window() {
                    self.toggle_maximized(&window);
                }
            }
            // The terminal falls back to foot when no app of its kind is
            // installed; the files app and the browser say what to set.
            Act::Terminal => self.open_terminal(),
            Act::Files => crate::program::open_default(self, "files", None),
            Act::Browser => crate::program::open_default(self, "browser", None),
            Act::TaskManager => crate::program::open(self, crate::program::TASK_MANAGER),
            Act::Workspace(n) => self.switch_workspace(n),
            Act::MoveTo(n) => {
                self.move_to_workspace(n);
            }
            Act::NextWorkspace => self.switch_neighbour(true),
            Act::PreviousWorkspace => self.switch_neighbour(false),
            Act::MoveToNext => self.move_to_neighbour(true),
            Act::MoveToPrevious => self.move_to_neighbour(false),
            Act::Launcher => self.show_launcher(),
            Act::Search => self.show_search(),
            Act::Tray => self.show_tray(),
            Act::Styles => self.show_styles(),
            Act::Lock => self.ask_lock(),
            Act::GameMode => self.toggle_game_mode(),
            Act::FrameRate => self.toggle_frame_rate(),
            Act::RestartShell => crate::shellui::restart(self),
            Act::ClipboardHistory => self.show_clipboard(),
            Act::UndoChange => self.undo_change(),
            Act::App(id) => crate::program::open_app(self, &id),
            Act::Switcher => self.switcher_step(false),
            Act::SwitcherBack => self.switcher_step(true),
            Act::Overview => self.toggle_overview(),
        }
    }

    fn scroll<B: InputBackend>(&mut self, event: B::PointerAxisEvent) {
        // The wheel over the overview's strip scrolls it (M5.2j-b2): a
        // click an item, or 30 px of a touchpad's scrolling.
        if self.overview.is_some() {
            // Down or right is onward, whichever the wheel turned.
            let along = |axis| {
                event
                    .amount_v120(axis)
                    .map(|v| v / 120.0)
                    .or_else(|| event.amount(axis).map(|a| a / 30.0))
                    .unwrap_or(0.0)
            };
            let down = along(Axis::Vertical);
            let steps = if down != 0.0 {
                down
            } else {
                along(Axis::Horizontal)
            };
            if let Some(pointer) = self.seat.get_pointer() {
                self.overview_scroll(pointer.current_location(), steps);
            }
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        // Super with the wheel moves along the scroll style's strip a
        // column a click (M5.16c), and the app under the pointer does not
        // scroll.
        let logo = self
            .seat
            .get_keyboard()
            .is_some_and(|k| k.modifier_state().logo);
        if logo
            && self.settings.tiling_style == edel_compositor::tiling::Style::Scroll
            && self.desks.layout().rearranges()
        {
            let clicks = event
                .amount_v120(Axis::Vertical)
                .or_else(|| event.amount_v120(Axis::Horizontal))
                .unwrap_or(0.0);
            if clicks != 0.0 {
                let way = if clicks > 0.0 {
                    Direction::Right
                } else {
                    Direction::Left
                };
                self.focus_toward(way);
            }
            return;
        }
        let source = event.source();
        let mut frame = AxisFrame::new(event.time_msec()).source(source);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let v120 = event.amount_v120(axis);
            // A wheel click is 15 units of scrolling where only clicks come.
            let amount = event
                .amount(axis)
                .or_else(|| v120.map(|v| v * 15.0 / 120.0))
                .unwrap_or(0.0);
            if amount != 0.0 {
                frame = frame
                    .relative_direction(axis, event.relative_direction(axis))
                    .value(axis, amount);
                if let Some(v120) = v120 {
                    frame = frame.v120(axis, v120 as i32);
                }
            } else if source == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                // Fingers lifted: kinetic scrolling may start now.
                frame = frame.stop(axis);
            }
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    /// After the screens changed: the pointer stays at its place on the
    /// glass (`room::same_glass`), so a new scale does not carry it into a
    /// corner; one whose screen went moves just enough to be on another, so
    /// its cursor never goes out of sight.
    pub fn keep_pointer_on_screen(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let at = pointer.current_location();
        let now: Vec<_> = self
            .space
            .outputs()
            .filter_map(|o| Some((o.name(), self.space.output_geometry(o)?)))
            .collect();
        let to = same_glass(at, &self.screens_lay, &now);
        self.screens_lay = now;
        let Some(kept) = self.on_screens(to, to) else {
            return;
        };
        if kept != at {
            self.move_pointer(kept, SERIAL_COUNTER.next_serial(), 0);
        }
    }

    /// What lies under the pointer changed, not the pointer: a workspace
    /// was shown or a window left it. The pointer's focus follows.
    pub fn repoint(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let at = pointer.current_location();
        self.move_pointer(at, SERIAL_COUNTER.next_serial(), 0);
    }

    /// A button pressed or released at the pointer: the mouse's, or the
    /// left one for a touch screen's finger (M9.5).
    pub(crate) fn button(
        &mut self,
        button: u32,
        state: ButtonState,
        serial: Serial,
        time: u32,
    ) -> Option<()> {
        // Super held for a drag is no tap.
        self.tap = None;
        let pointer = self.seat.get_pointer()?;
        let location = pointer.current_location();
        let pressed = state == ButtonState::Pressed;
        // A drag's selection ends on the release, before the lock and the
        // overview return below (M8.107).
        if !pressed && button == BUTTON_LEFT {
            self.end_selection();
        }
        // A click reaches the lock screen alone (M5.10), and the login
        // screen alone: no desktop's menu, no selection.
        if self.at_the_door() {
            pointer.button(
                self,
                &ButtonEvent {
                    button,
                    state,
                    serial,
                    time,
                },
            );
            pointer.frame(self);
            return Some(());
        }
        // The overview takes every click while it is open (M5.2j).
        if self.overview.is_some() {
            if button == BUTTON_LEFT && pressed {
                self.overview_press(location);
            } else if button == BUTTON_LEFT {
                self.overview_release(location);
            }
            return Some(());
        }
        if pressed && !pointer.is_grabbed() && self.press(button, location, serial, time) {
            // The window never sees a click it did not get.
            return Some(());
        }
        if !pressed && button == BUTTON_LEFT {
            self.release(location);
        }
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state,
                serial,
                time,
            },
        );
        pointer.frame(self);
        self.go_on_where_dropped();
        Some(())
    }

    /// Moves the pointer to `at`, as a pen does on its way.
    pub(crate) fn move_pointer(&mut self, at: Point<f64, Logical>, serial: Serial, time: u32) {
        let focus = self.pointer_over(at);
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.motion(
                self,
                focus,
                &MotionEvent {
                    location: at,
                    serial,
                    time,
                },
            );
            pointer.frame(self);
            self.note_screen();
        }
        self.dirty = true;
    }

    /// What is at `point`: panels over the windows, then the windows from
    /// the top, each window's own surfaces (its popups may lie over its
    /// bar) before its frame, then backgrounds.
    pub fn under(&self, point: Point<f64, Logical>) -> Under {
        if let Some((layer, surface, at)) = self.layer_under(self.layers_over_point(point), point) {
            return Under::Layer(layer, surface, at);
        }
        for window in self.space.elements().rev() {
            let Some(place) = self.space.element_geometry(window) else {
                continue;
            };
            let origin = place.loc - window.geometry().loc;
            if let Some((surface, offset)) =
                window.surface_under(point - origin.to_f64(), WindowSurfaceType::ALL)
            {
                return Under::Surface(window.clone(), surface, (offset + origin).to_f64());
            }
            let insets = self.insets(window);
            if insets != frame::Insets::default() {
                let outer = insets.frame(place);
                let resizable = !self.is_maximized(window);
                let at = point - outer.loc.to_f64();
                let side = self.settings.button_side();
                if let Some(hit) =
                    frame::hit(outer.size, insets, at, resizable, side, self.shown(window))
                {
                    return Under::Frame(window.clone(), hit);
                }
            }
        }
        if let Some((layer, surface, at)) = self.layer_under(&crate::layers::BELOW, point) {
            return Under::Layer(layer, surface, at);
        }
        Under::Nothing
    }

    /// The surface the pointer is over, after noting which title bar
    /// button it is over, if any.
    fn pointer_over(
        &mut self,
        point: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        // Locked, only the lock screen hears the pointer (M5.10).
        if self.is_locked() {
            self.resize_arrows(None);
            return self.lock_under(point);
        }
        // No window hears the pointer over the overview (M5.2j).
        if self.overview.is_some() {
            self.resize_arrows(None);
            self.overview_motion(point);
            return None;
        }
        // While a drag selects on the desktop, no dock shows itself, no
        // title bar button lights and no window hears the pointer (M8.107).
        if let Some(selection) = self.selection.as_mut() {
            selection.to(point);
            self.tell_selection(false);
            self.dirty = true;
            return None;
        }
        self.reveal_docks(point);
        let under = self.under(point);
        if !self.dragging {
            self.resize_arrows(match &under {
                Under::Frame(_, Hit::Edge(edge)) => Some(*edge),
                _ => None,
            });
        }
        let hover = match &under {
            Under::Frame(window, Hit::Button(button)) => Some((window.clone(), *button)),
            _ => None,
        };
        self.bar_tip_hover(hover.clone(), point);
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
        }
        // What is dragged over the empty desktop is over the desktop's files
        // (M8.51), which take it there too.
        if self.dropping
            && matches!(under, Under::Nothing)
            && let Some(files) = self.desktop_files_surface()
        {
            return Some(files);
        }
        under.focus()
    }

    /// The menu key or Shift+F10 asks for the desktop's menu: at the
    /// pointer when it is on the empty desktop, else in the middle of the
    /// usable area of the screen it is on (M8.107).
    fn desktop_menu_key(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let at = pointer.current_location();
        if matches!(self.under(at), Under::Nothing) {
            self.ask_desktop_menu(at.to_i32_round());
        } else if let Some((_, area)) = self.screen_at(at) {
            let middle = area.loc + Point::from((area.size.w / 2, area.size.h / 2));
            self.ask_desktop_menu(middle);
        }
    }

    /// Shows the arrows of `edge` as the pointer, or takes them away; each
    /// change is logged once, for CI.
    pub fn resize_arrows(&mut self, edge: Option<ResizeEdge>) {
        if self.cursors.resize == edge {
            return;
        }
        self.cursors.resize = edge;
        self.dirty = true;
        match edge.and_then(|_| self.cursors.named()) {
            Some(icon) => eprintln!("edel-compositor: pointer {}", icon.name()),
            None => eprintln!("edel-compositor: pointer back from the resize arrows"),
        }
    }

    /// A button went down where no grab is; returns true when the
    /// compositor took the click for itself.
    fn press(
        &mut self,
        button: u32,
        location: Point<f64, Logical>,
        serial: Serial,
        time: u32,
    ) -> bool {
        self.drop_bar_tip();
        let under = self.under(location);
        if let Under::Layer(layer, ..) = &under {
            self.focus_layer(layer);
            return false;
        }
        let Some(window) = under.window().cloned() else {
            // The desktop's files take the keyboard, so Delete and Ctrl+A act
            // on them (M8.51); without them it goes back to the windows.
            if !self.focus_desktop() {
                self.take_keyboard_back();
            }
            // On the empty desktop a right click asks for its menu, and a
            // left press starts a selection. The left press still reaches
            // the pointer, so its click grab holds the empty focus.
            if button == BUTTON_RIGHT {
                self.ask_desktop_menu(location.to_i32_round());
                return true;
            }
            if button == BUTTON_LEFT {
                self.begin_selection(location);
            }
            return false;
        };
        self.focus(&window);
        // Used, its app is asked whether it answers (M8.53b).
        self.ping(&window);
        let logo = self
            .seat
            .get_keyboard()
            .is_some_and(|k| k.modifier_state().logo);
        let Some(place) = self.space.element_geometry(&window) else {
            return false;
        };
        let kind = match (&under, button, logo) {
            (_, BUTTON_LEFT, true) => Kind::Move,
            (_, BUTTON_RIGHT, true) if !self.is_maximized(&window) => {
                Kind::Resize(nearest_corner(place, location))
            }
            // A right click on our bar opens the window menu there (M8.60).
            (Under::Frame(_, Hit::Title), BUTTON_RIGHT, false) => {
                self.open_window_menu(&window, location.to_i32_round());
                return true;
            }
            (Under::Frame(_, Hit::Title), BUTTON_LEFT, false) => {
                let double = self
                    .last_title_click
                    .take()
                    .is_some_and(|(w, t)| w == window && time.wrapping_sub(t) <= DOUBLE_CLICK);
                if double {
                    self.toggle_maximized(&window);
                    return true;
                }
                self.last_title_click = Some((window.clone(), time));
                Kind::Move
            }
            (Under::Frame(_, Hit::Edge(edges)), BUTTON_LEFT, false) => Kind::Resize(*edges),
            (Under::Frame(_, Hit::Button(b)), BUTTON_LEFT, false) => {
                self.pressed = Some((window, *b));
                return false;
            }
            _ => return false,
        };
        let Some(pointer) = self.seat.get_pointer() else {
            return false;
        };
        let grab = WindowGrab {
            start: GrabStartData {
                focus: None,
                button,
                location,
            },
            window,
            kind,
            initial: place,
            current: place,
            zone: None,
            partners: None,
        };
        self.resize_arrows(kind.edge());
        pointer.set_grab(self, grab, serial, Focus::Clear);
        self.dragging = true;
        true
    }

    /// The left button went up: a title bar button pressed and released
    /// over the same button acts.
    fn release(&mut self, location: Point<f64, Logical>) {
        let Some((window, button)) = self.pressed.take() else {
            return;
        };
        let still = matches!(
            self.under(location),
            Under::Frame(w, Hit::Button(b)) if w == window && b == button
        );
        if !still {
            return;
        }
        match button {
            Button::Close => self.close(&window),
            Button::Maximize => self.toggle_maximized(&window),
            Button::Minimize => self.minimize(&window),
        }
    }

    /// `to` if it is on a screen, else the nearest point to it on the
    /// screen `from` is on (else the first): the pointer crosses where
    /// screens touch and stops at the outer edges.
    fn on_screens(
        &self,
        from: Point<f64, Logical>,
        to: Point<f64, Logical>,
    ) -> Option<Point<f64, Logical>> {
        let screens: Vec<Rectangle<i32, Logical>> = self
            .space
            .outputs()
            .filter_map(|o| self.space.output_geometry(o))
            .collect();
        if screens.iter().any(|s| s.to_f64().contains(to)) {
            return Some(to);
        }
        let home = screens
            .iter()
            .find(|s| s.to_f64().contains(from))
            .or(screens.first())?;
        Some(clamp(to, *home))
    }

    /// The first output's area in the layout: what absolute pointers such
    /// as tablets map to.
    pub fn output_area(&self) -> Option<Rectangle<i32, Logical>> {
        let output = self.space.outputs().next()?;
        self.space.output_geometry(output)
    }

    /// Where an absolute device's event lands on the first screen, turned
    /// as the screen is (M9.8), as the device spans the glass.
    pub(crate) fn on_screen<B: InputBackend>(
        &self,
        event: &impl AbsolutePositionEvent<B>,
    ) -> Option<Point<f64, Logical>> {
        let area = self.output_area()?;
        let turn = crate::outputs::turn(self.space.outputs().next()?);
        let glass = edel_compositor::layout::glass(turn, area.size);
        let at = event.position_transformed(glass);
        Some(edel_compositor::layout::on_turned(turn, at, glass.to_f64()) + area.loc.to_f64())
    }

    /// Forgets `window` wherever input remembers it, once it is gone.
    pub fn forget(&mut self, window: &Window) {
        self.switcher_forget(window);
        if self.hover.as_ref().is_some_and(|(w, _)| w == window) {
            self.hover = None;
        }
        if self.pressed.as_ref().is_some_and(|(w, _)| w == window) {
            self.pressed = None;
        }
        if self
            .last_title_click
            .as_ref()
            .is_some_and(|(w, _)| w == window)
        {
            self.last_title_click = None;
        }
    }
}

/// `location` kept on the screen `area`.
fn clamp(mut location: Point<f64, Logical>, area: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    location.x = location.x.clamp(
        f64::from(area.loc.x),
        f64::from(area.loc.x + area.size.w - 1),
    );
    location.y = location.y.clamp(
        f64::from(area.loc.y),
        f64::from(area.loc.y + area.size.h - 1),
    );
    location
}
