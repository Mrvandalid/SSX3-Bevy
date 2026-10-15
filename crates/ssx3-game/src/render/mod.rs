//! Drawing the game's picture: the world's surfaces with the GS's arithmetic
//! (`gs*`, their shaders), what is drawn and in what order (`cull`, `in_view`,
//! `gs_sort`, `gs_layers`), the sky, the shadows, the cables, the full-screen
//! passes (`fog`, `glow`, `lens`, `tint`), the camera's projection and how the
//! frame reaches the window (`present`, `screen`; `docs/code/render.md`).

pub mod cable;
pub mod cull;
pub mod dynamic;
pub mod encoding;
pub mod fog;
pub mod glow;
pub mod gs;
pub mod gs_frame;
pub mod gs_layer7;
pub mod gs_layers;
pub mod gs_sort;
pub mod in_view;
pub mod lens;
pub mod mesh_changes;
pub mod pass_buffers;
pub mod passes;
pub mod present;
pub mod projection;
pub mod rider_light;
pub mod screen;
pub mod shadow;
pub mod sky;
pub mod tess;
pub mod tint;
