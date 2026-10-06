//! SSX 3's world scripts: the Luno virtual machine that runs the bytecode in
//! the world file, and the world objects its natives make. No Bevy
//! dependency, so `cargo test` covers it. Spec: `docs/code/scripts.md`.

pub mod crowd;
pub mod flag;
pub mod particle;
pub mod rand;
pub mod roller;
pub mod slide;
pub mod vm;
pub mod world;
