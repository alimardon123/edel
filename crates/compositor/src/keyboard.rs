//! Keyboard layouts (roadmap M5.21): `region.keyboard` from the settings
//! file, handed to xkb at start and whenever the file changes, and
//! Super+Space (`next_keyboard_layout`) to go to the next one. A layout
//! xkb cannot load leaves the one before in place and says so. Shortcuts
//! match keys on the Latin layout, whatever the layout (`shortcuts.rs`).
//! Also the key repeat (`region.repeat_delay`, `region.repeat_rate`) and
//! Num Lock at login (`region.num_lock`, M8.64).

use smithay::input::keyboard::XkbConfig;

use edel_compositor::messages;

use crate::state::Edel;

impl Edel {
    /// Gives xkb the layouts `region.keyboard` names, or its default.
    pub fn apply_layout(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let written = self.settings.keyboard.clone().unwrap_or_default();
        let layouts = if written.is_empty() {
            Vec::new()
        } else {
            match edel::keyboard::parse(&written) {
                Ok(layouts) => layouts,
                Err(e) => {
                    eprintln!("edel-compositor: region.keyboard: {e}; keeping the layout in use");
                    return;
                }
            }
        };
        let (layout, variant) = edel::keyboard::xkb_names(&layouts);
        let config = XkbConfig {
            layout: &layout,
            variant: &variant,
            ..Default::default()
        };
        match keyboard.set_xkb_config(self, config) {
            Ok(()) if layouts.is_empty() => {
                eprintln!("edel-compositor: keyboard layout us, xkb's default");
            }
            Ok(()) => {
                let names: Vec<String> = layouts.iter().map(ToString::to_string).collect();
                let which = if names.len() == 1 {
                    "layout"
                } else {
                    "layouts"
                };
                eprintln!("edel-compositor: keyboard {which} {}", names.join(", "));
            }
            Err(e) => {
                eprintln!(
                    "edel-compositor: {}",
                    messages::keyboard_not_loaded(&written, format!("{e:?}"))
                );
                return;
            }
        }
        self.tell_keyboard();
    }

    /// Gives the seat the key repeat the settings name, or the defaults,
    /// when it differs from what the seat has (M8.64).
    pub fn apply_repeat(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let delay = self
            .settings
            .repeat_delay
            .unwrap_or(edel::keyboard::REPEAT_DELAY_MS);
        let rate = self
            .settings
            .repeat_rate
            .unwrap_or(edel::keyboard::REPEAT_RATE);
        if self.keyboard_repeat == Some((delay, rate)) {
            return;
        }
        keyboard.change_repeat_info(rate as i32, delay as i32);
        self.keyboard_repeat = Some((delay, rate));
        eprintln!("edel-compositor: keyboard repeats after {delay} ms, {rate} a second");
    }

    /// Turns Num Lock on or off at login: the file's `region.num_lock`, or
    /// the default for the screens. Once per login, and again when the file
    /// changes (`reload_settings` clears `num_lock_set` then). Waits while
    /// the file says nothing and no screen is known yet, as the backends
    /// make the screens after the first apply (`backend.rs`).
    pub fn apply_num_lock(&mut self) {
        if self.num_lock_set {
            return;
        }
        let connectors: Vec<String> = self.space.outputs().map(|o| o.name()).collect();
        if self.settings.num_lock.is_none() && connectors.is_empty() {
            return;
        }
        let names: Vec<&str> = connectors.iter().map(String::as_str).collect();
        let on = self
            .settings
            .num_lock
            .unwrap_or_else(|| edel::keyboard::num_lock_default(&names));
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let mut mods = keyboard.modifier_state();
        mods.num_lock = on;
        keyboard.set_modifier_state(mods);
        self.num_lock_set = true;
        eprintln!(
            "edel-compositor: num lock {}",
            if on { "on" } else { "off" }
        );
    }

    /// Goes to the next of the keyboard's layouts, and says which.
    pub fn next_keyboard_layout(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let name = keyboard.with_xkb_state(self, |mut context| {
            context.cycle_next_layout();
            let xkb = context.xkb().lock().ok()?;
            Some(xkb.layout_name(xkb.active_layout()).to_string())
        });
        if let Some(name) = name {
            eprintln!("edel-compositor: keyboard layout now {name}");
        }
        self.tell_keyboard();
    }
}
