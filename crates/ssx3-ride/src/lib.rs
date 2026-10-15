//! Riding SSX 3's mountain: collision queries over the world's geometry and
//! the board's movement. No Bevy dependency, so `cargo test` covers it; the
//! game crate steps it on a fixed schedule. Game space throughout: centimetres,
//! seconds, Z up. PLAN.md §4, Phase 4.

pub mod ai;
pub mod air;
pub mod anim;
pub mod board;
pub mod button_code;
pub mod camera;
pub mod collide;
pub mod crash;
pub mod event;
pub mod game_replay;
pub mod fpu;
pub mod glance;
pub mod lean;
pub mod line;
pub mod model;
pub mod multiplayer;
pub mod nis;
pub mod object;
pub mod pad;
pub mod pad_word;
pub mod pose;
pub mod press;
pub mod race;
/// The game's random numbers, shared with the scripts (`native_random`).
pub use ssx3_script::rand;
pub mod rail;
pub mod reaction;
pub mod replay;
pub mod rivals;
pub mod rules;
pub mod save_state;
pub mod scripted;
pub mod spheretree;
pub mod stall;
pub mod stats;
pub mod surface;
pub mod sim;
pub mod sound;
pub mod track;
pub mod trick;
pub mod trick_name;
