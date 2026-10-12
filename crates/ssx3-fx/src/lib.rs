//! SSX 3's screen and world effects as plain Rust, for the Bevy app to draw:
//! which sky a race shows, the depth fog's setting and CLUT, the board
//! trails and the ground colour they take, the snow's sparkles, the
//! riders' light sets and shadows, the falling snow, the boards' snow spray,
//! the riders' ribbons (the board's wake, the boost ribbons, the air ribbon),
//! sparks and dust, the fist's glow, which riders are in view, and the
//! world's streaming that decides which locations and pages are drawn
//! (`docs/code/loading.md`). No Bevy dependency,
//! so `cargo test` covers it. Spec: `docs/code/render.md` and `docs/code/effects.md`.

pub mod air_ribbon;
pub mod anger;
pub mod beam;
pub mod attached;
pub mod boost;
pub mod ee;
pub mod fog;
pub mod ghost;
pub mod glow;
pub mod instance_light;
pub mod lens;
pub mod lightning;
pub mod occluder;
pub mod octree;
pub mod patch_lists;
pub mod points;
pub mod ground;
pub mod light;
pub mod punch;
pub mod ribbon;
pub mod shadow;
pub mod sky;
pub mod snow;
pub mod splash;
pub mod sparkle;
pub mod sparks;
pub mod stream;
pub mod spray;
pub mod tint;
pub mod trail;
pub mod view;
pub mod wake;
