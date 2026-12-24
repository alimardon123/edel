//! The Edel OS compositor's parts that need no display (roadmap M4.2a):
//! design tokens, frame telemetry, outputs, the window policies (floating,
//! tiling, M4.5), window frames (M4.4), the settings from the system
//! file (M4.5), effect tiers (M5.11a) and window animations (M5.11b).
//! The binary (`main.rs`) adds the Wayland state and the backends.

pub mod animation;
pub mod blur;
pub mod corners;
pub mod cursor;
pub mod desks;
pub mod edid;
pub mod effects;
pub mod frame;
pub mod frame_times;
pub mod game;
pub mod gpu_health;
pub mod gpu_memory;
pub mod layout;
pub mod messages;
pub mod overview;
pub mod pixels;
pub mod room;
pub mod scroll;
pub mod settings;
pub mod snap;
pub mod split;
pub mod telemetry;
pub mod tiling;
/// The design tokens live in `edel::tokens`, which shell-ui reads too
/// (M5.1b).
pub use edel::tokens;
