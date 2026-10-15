//! SSX 3's rider: collision queries over the world's geometry, the board's
//! movement and its states (air, crash, rail, stall, tricks, fights,
//! objects), the pose and animation, and the EE/VU0 arithmetic they share.
//! No Bevy dependency, so `cargo test` covers it; `ssx3-race` steps the
//! riders in a race and the game crate on a fixed schedule. Game space
//! throughout: centimetres, seconds, Z up. PLAN.md §4, Phase 4.

pub mod air;
pub mod anim;
pub mod board;
pub mod button_code;
pub mod collide;
pub mod crash;
pub mod fpu;
pub mod glance;
pub mod lean;
pub mod model;
pub mod object;
pub mod pad_word;
pub mod pose;
pub mod press;
/// The game's random numbers, shared with the scripts (`native_random`).
pub use ssx3_script::rand;
pub mod rail;
pub mod reaction;
pub mod rivals;
pub mod rules;
pub mod spheretree;
pub mod stall;
pub mod stats;
pub mod surface;
pub mod trick;
pub mod trick_name;
