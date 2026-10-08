//! SSX 3's screen and world effects as plain Rust, for the Bevy app to draw:
//! which sky a race shows, the depth fog's setting and CLUT. No Bevy
//! dependency, so `cargo test` covers it. Spec: `docs/code/render.md` and
//! `docs/code/effects.md`.

pub mod fog;
pub mod sky;
