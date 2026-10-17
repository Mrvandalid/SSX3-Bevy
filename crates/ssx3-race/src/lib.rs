//! SSX 3's race around the riders (`ssx3-rider`): the course and its lines,
//! the AI, the events, the camera, the NIS, the scripts and objects, the
//! sound, replays and save states, and the fixed step that runs them. No
//! Bevy dependency, so `cargo test` covers it; the game crate steps it on a
//! fixed schedule. Game space throughout: centimetres, seconds, Z up.
//! PLAN.md §4, Phase 4.

pub mod ai;
pub mod camera;
pub mod checksum;
pub mod event;
pub mod game_replay;
pub mod line;
pub mod multiplayer;
pub mod nis;
pub mod pad;
pub mod race;
/// The game's random numbers, shared with the scripts (`native_random`).
pub use ssx3_script::rand;
pub mod replay;
pub mod save_state;
pub mod scripted;
pub mod sim;
pub mod sound;
pub mod sound_clock;
pub mod track;
pub mod wire;
