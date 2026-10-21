//! What `hud_draw` (`0x1EC440`) draws for one player, as quads in the
//! 640 × 480 space (`docs/code/ui.md`, *The draw*), in the order the game
//! submits them; each carries the render layer the game had set (bits 5–9
//! of the render state), which sorts them on screen.

use crate::feed::{Slot, id};
use crate::font::Metrics;
use crate::place::{self, rgba};
use crate::{Assets, BIG_GO, BIG_MISSION, BIG_NONE, Hud, Player, Race, flags, song};
use ssx3_formats::hud_layout::Record;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FontId {
    /// `fefont` (`hud+0x428`).
    Fe,
    /// `hudfont` (`hud+0x42C`).
    Hud,
}

/// The renderer's texture table's entries the 2D draws: `part` (0, the
/// table's `+0xF50`) and `LOADICON` (70, `+0x1068`, `effects.ssh`'s `load`).
pub const PART: u8 = 0;
pub const LOADICON: u8 = 70;

/// Where a quad's texels come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Source {
    /// An image of `OV_1.SSH`, by its index.
    Overlay(u8),
    /// A font's atlas.
    Font(FontId),
    /// An entry of the renderer's texture table (the graphics manager's
    /// `+0xF50` + 4 × n, `particle.ssh`'s and `effects.ssh`'s textures in
    /// the order the name list at `0x486F78` gives): [`PART`], which the panels stretch, or
    /// [`LOADICON`], the loading text's square.
    Particle(u8),
    /// A texture the front end's async loader uploaded
    /// ([`crate::fe_async::AsyncTextures`]), by the id it gave it.
    Loaded(u16),
    /// No texture (page 0xFFFF): the colour alone.
    Solid,
    /// One of the port's own button glyphs, [`PORT_BUTTONS`]' entry: made
    /// only with the `crisp-ui` mod's glyphs on ([`crate::Assets::port_glyphs`]),
    /// which draws them; nothing draws it otherwise.
    Glyph(u8),
}

/// The 2D through the renderer's screen window (`gfx+0x6B98` the top,
/// `+0x6B9C` the height, fractions of the screen; 0 and 1 outside a
/// cinematic, 0.125 and 0.75 in the letterbox). The GameModule's draw sets
/// the viewport to the whole screen (`0x22BCAC`: `render_set_viewport`,
/// `0x3765B0`, at (0, 0, the frame's width, its height)), which the window
/// clips to the top raised to at least top × the height and the height held
/// to at most height × it; then the orthographic view (`render_set_ortho`,
/// `0x376F98`) maps 640 × 480 onto that viewport, and `ui_engine_draw`
/// (`0x397948`) draws the whole UI stack through it, the HUD (a resident)
/// and the overlays alike. So y → top × 480 + height × y, heights × height;
/// x untouched.
pub fn window_quad(top: f32, height: f32, q: &mut Quad) {
    if (top, height) != (0.0, 1.0) {
        q.pos[1] = top * 480.0 + height * q.pos[1];
        q.size[1] *= height;
    }
}

/// [`window_quad`] for a primitive's vertices.
pub fn window_prim(top: f32, height: f32, p: &mut Prim) {
    if (top, height) != (0.0, 1.0) {
        for v in &mut p.verts {
            v.pos[1] = top * 480.0 + height * v.pos[1];
        }
    }
}

/// A textured quad.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Quad {
    pub source: Source,
    /// Left, top, right, bottom, as fractions of the source image (top below
    /// bottom: drawn upside down).
    pub uv: [f32; 4],
    /// Top-left and size in the 640 × 480 space.
    pub pos: [f32; 2],
    pub size: [f32; 2],
    /// What the texture is multiplied by, red, green, blue, alpha; 1 leaves
    /// it as it is (the GS's 0x80). Alpha can exceed 1 (GO's first 0.6 s).
    pub rgba: [f32; 4],
    /// The render layer: higher draws over lower, ties in order.
    pub layer: i32,
    /// The x of the point its element is placed from in the 640 × 480
    /// space (a layout record's, mirrored for the second view), which the
    /// game's own drawing doesn't use: the `fill-window` mod keeps each HUD
    /// element at the side of the screen it belongs to by it. [`CENTRE`]
    /// for what isn't the HUD's (the overlays, the loading text).
    pub anchor: f32,
}

/// The centre of the 640 × 480 space's width: [`Quad::anchor`] for what
/// stays centred.
pub const CENTRE: f32 = 320.0;

/// A vertex of a [`Prim`].
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Vertex {
    pub pos: [f32; 2],
    /// Fractions of the source image.
    pub uv: [f32; 2],
    /// What the texture is multiplied by (red, green, blue, alpha), or the
    /// colour itself when untextured.
    pub rgba: [f32; 4],
}

/// Triangles of any shape (the UI's icons, turned in 3D, and vectors), each
/// three vertices, at a render layer.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prim {
    pub source: Source,
    pub verts: Vec<Vertex>,
    pub layer: i32,
}

/// The meter's piece sets (`hud+0x4FC`, three textures each: top, the
/// stacking middle, bottom), by the names `hud_setup` (`0x1E9B18`) finds.
const PIECES: [&str; 5] = ["Empty Coil", "Empty Stem BG", "White Coil", "White Stem BG", "White Stem Fill"];
/// The meter's pieces' heights (`hud_draw_stack_meter`): bottom and middle
/// 23, top 31.
const PIECE: f32 = 23.0;
const TOP_PIECE: f32 = 31.0;
/// The place textures (`hud+0x444`…) and their suffixes (`+0x45C`…).
const SUFFIXES: [&str; 4] = ["st_w", "nd_w", "rd_w", "th_w"];
/// The lit letters' frame: the HUD's texture record 0 (`hud+0x494`), the
/// name `ui_module_statics` hashes first into the table at `0x4C82D8`
/// (`0x21B61C`, the string at `0x476218`) and `hud_setup` resolves with the
/// other 25 (`0x1EA1E4`–`0x1EA20C`, records 0–25).
const PIP_FRAME: &str = "ubercharbkgd";
/// How `hud_draw_pip` draws a letter (its argument 8): 0 the frame's loop's
/// unlit letters; 1 message 10's, the Ubers' still to land (a dim letter
/// and its frame); 2 message 8's, the level's (lit, its frame, the panel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Pip {
    Dim,
    Uber,
    Lit,
}
/// The trick level's letters (`0x46E690`), one a pip.
const LETTERS: &[u8; 9] = b"UBERSUPER";
/// The letters' records in a view other than the first (`hud_draw_pip`,
/// `0x21ED90`: the bytes at `0x46E980` + 4 × the letter): each word's from
/// its other end, so the mirrored places spell it forwards.
const MIRRORED_PIPS: [u8; 9] = [36, 34, 32, 30, 46, 44, 42, 40, 38];

/// The meter's colours (`0x4C7EA8` while the trick level runs, else the coil
/// by its fill: `0x4C7EC8`, `0x4C7EE8`, `0x4C7F08`), ARGB.
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const COIL_COLOURS: [[f32; 4]; 3] = [[1.0, 1.0, 0.798826, 0.0], [0.988671, 0.92305, 0.343117, 0.0], [1.0, 0.782812, 0.061719, 0.039844]];
/// The coil's colour steps by its fill (`0x49D378`…`0x49D39C`).
const COIL_STEPS: [f32; 8] = [0.35004237, 0.45003298, 0.40003768, 0.049995296, 0.74995935, 0.84994996, 0.79995465, 10.000941];
/// The low-time colour (`0x4C8088`) and the finish time's (`0x4C8208`).
const LOW_TIME: [f32; 4] = [1.0, 1.0, 0.0, 0.0];
const FINISH_TIME: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// The mail icon's second colour (`0x4C81A8`, a copy of the UI unit's
/// colour 32, `0x4C6488`), ARGB; its first (`0x4C8188`, colour 33) white.
const MAIL_ORANGE: [f32; 4] = [1.0, 0.861_329, 0.381_248, 0.0];
/// Glyphs take the colour × 204 where quads take × 128 (`0x378348`): text
/// is drawn at 204/255 of its colour.
const TEXT_RGB: f32 = 204.0 / 255.0;
/// The fonts' drop shadow while the HUD draws (`+0x28`, set each draw).
const SHADOW: [f32; 2] = [2.0, 2.0];
const BLACK: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

/// The big message's and countdown's shape (`0x49D4C8`…): size 0.4 + 0.6 p,
/// alpha 1 − (p − 0.6) × 1.6666666.
const GROW: [f32; 2] = [0.6, 0.4];
const FADE: f32 = 1.6666666;
const COUNT_FADE_IN: f32 = 0.1;

/// The coil section's numbers (`0x49D490`…): the sphere's panel margin,
/// the panels' sizes and alphas.
const SPHERE_MARGIN: [f32; 2] = [17.000978, 34.001957];
const PANEL_ALPHA: [f32; 2] = [0.26035488, 0.49998537];
const COIL_PANEL: [f32; 2] = [1.5807327, 1.0296714];
const STEM_PANEL: [f32; 2] = [3.895826, 1.1872449];

/// The race position's (`0x21E1F8`, `0x49D708`…): first place's pop, its
/// panels' size.
const POP: [f32; 3] = [12.566371, 81.48733, 0.19963631];
const PLACE_PANEL: f32 = 1.8101751;

/// The pips' (`0x21ED90`, `0x49D718`…): an unlit letter's alpha, a letter's
/// scale per pixel of its box, a lit pip's panel's alpha and size; and
/// message 8's pop (`0x49D3B4`, `0x49D3B8`).
const DIM: f32 = 0.4;
const PER_PIXEL: f32 = 0.055555556;
const PIP_PANEL_ALPHA: [f32; 2] = [0.26035488, 0.23963049];
const PIP_PANEL: f32 = 2.4;
const PIP_SHARE: f32 = 0.11111111;
const PIP_POP: f32 = 1.8001313;

/// The trick messages' pops (`hud_draw`'s handlers): 1 + sin(4πx) × a ×
/// (1 − x²), the sine from the game's table (`0x5049B8`, 512 steps a turn)
/// at (int)(x × 12.566371 × 81.48733); a = 0.2 for most, 0.15 for the
/// multiplier.
const SPIN: [f32; 2] = [12.566371, 81.48733];
const WOBBLE: f32 = 0.2;
const WOBBLE_MULTIPLIER: f32 = 0.15;
/// The colours the messages pop in (set by the module's static constructor
/// `0x212830`), ARGB: the score and a landing (`0x4C7F28`), a repeat's
/// landing (`0x4C7F48`), the combo, the bonus and the combo's end
/// (`0x4C8128`, `0x4C8148`, `0x4C8168`), the multiplier (`0x4C8008`).
const POP_GREEN: [f32; 4] = [1.0, 0.327342, 1.0, 0.353905];
/// The collectibles count's pop (`hud_draw_collectibles`, gp−0x533C,
/// −0x5338, −0x532C): its end, the progress's factor, the amplitude; and
/// its text's colour while it pops (`0x4C8048`, a copy of `0x4C6458`),
/// ARGB.
const COUNT_POP: [f32; 3] = [0.43995428, 2.2729635, 0.19996199];
const COUNT_GREEN: [f32; 4] = [1.0, 0.328126, 1.0, 0.353906];
/// Its layout record and its icon.
const COUNT_RECORD: usize = 57;
const COUNT_ICON: &str = "collectibles_icon";
const POP_RED: [f32; 4] = [1.0, 1.0, 0.061, 0.039];
const POP_PALE: [f32; 4] = [1.0, 0.5, 1.0, 0.5];
const POP_MULTIPLIER: [f32; 4] = [1.0, 0.0, 1.0, 0.0];
/// "GOAL: %d" once met (`0x4C8108`, from `0x4C6518`), and a split's
/// colours: over it (`0x4C82C8`, from `0x4C64E8`: orange) and under it
/// (`0x4C8288`, from `0x4C64F8`: green), ARGB, as the module's static
/// constructor stores them.
const GOAL_MET: [f32; 4] = [1.0, 0.493749, 1.0, 0.491797];
const SPLIT_OVER: [f32; 4] = [1.0, 0.782853, 0.061406, 0.041463];
const SPLIT_UNDER: [f32; 4] = [1.0, 0.324876, 1.0, 0.352801];
/// MISSION SUCCESS (`0x46E858`).
const MISSION_SUCCESS: &[u8] = b"MISSION SUCCESS";
/// The height's metres from its centimetres (gp−0x55AC).
const HEIGHT_METRES: f32 = 0.01;
/// The challenge icon's (`0x21FD80`): its circle's offset into the icon
/// (6, 6), its size (34, 34), the number's height share (gp−0x5328) and
/// its scale on the font's (gp−0x5324); the circle green when the
/// challenge is done (`0x4C8228`, from `0x4C64A8`), else yellow
/// (`0x4C8248`, from `0x4C64C8`), the number white (`0x4C8268`).
const ICON_CIRCLE_AT: f32 = 6.0;
const ICON_CIRCLE: f32 = 34.0;
const ICON_NUMBER_RISE: f32 = 0.38805678;
const ICON_NUMBER_SCALE: f32 = 0.77611357;
const ICON_DONE: [f32; 4] = [1.0, 0.324438, 1.0, 0.0];
const ICON_OPEN: [f32; 4] = [1.0, 1.0, 1.0, 0.0];

/// `0x21FD80`: the challenge's icon at layout 69: `bigc` (the icon's own
/// size, scale 1, the record's colour and layer); over it, a layer up,
/// `bigcCIRC` 34 × 34 at (6, 6) into it, green once done, else yellow;
/// then, three layers up, the challenge's number centred on the circle,
/// raised by the font's line × its scale × 0.388, in `hudfont` at its
/// scale × 0.776, white.
/// `hud_draw_collectibles` (`0x21F9F8`): the icon at record 57, its size
/// the record's × the pop (while message 0x31's progress `p` is under
/// 0.44: [`wobble`] of p × 2.27 by 0.2), placed at scale 1 in the view and
/// drawn white at the record's layer; at its right edge, centred on its
/// height by `hudfont`'s line × the scale, "found/total" in `hudfont` at
/// the record's scale × the pop, green while it pops, else the record's
/// colour.
fn draw_collectibles(d: &mut Painter, p: f32, (found, total): (i32, i32)) {
    let rc = *d.rec(COUNT_RECORD);
    let pop = if p < COUNT_POP[0] { wobble(p * COUNT_POP[1], COUNT_POP[2]) } else { 1.0 };
    let own = place::size(&rc, Some([1.0, 1.0]));
    let size = [own[0] * pop, own[1] * pop];
    let scale = [rc.scale[0] * pop, rc.scale[1] * pop];
    let at = d.at(place::pos(&rc), size, [1.0, 1.0], rc.align, d.view);
    d.set_layer(i32::from(rc.layer));
    d.quad(COUNT_ICON, at, size, [1.0, 1.0], [1.0; 4]);
    let line = d.a.hudfont.line as f32;
    let x = at[0] + size[0];
    let y = at[1] + (size[1] - line * scale[1]) * 0.5;
    let colour = if COUNT_POP[0] < p { rc.argb } else { COUNT_GREEN };
    d.string(FontId::Hud, x, y, format!("{found}/{total}").as_bytes(), scale, colour);
}

fn draw_challenge_icon(d: &mut Painter, c: &crate::Challenge) {
    let rc = *d.rec(69);
    let size = place::size(&rc, Some([1.0, 1.0]));
    let at = d.at(place::pos(&rc), size, [1.0, 1.0], rc.align, 0);
    let layer = i32::from(rc.layer);
    d.set_layer(layer);
    d.quad("bigc", at, size, [1.0, 1.0], rc.argb);
    d.set_layer(layer + 1);
    let circle = [at[0] + ICON_CIRCLE_AT, at[1] + ICON_CIRCLE_AT];
    d.quad("bigcCIRC", circle, [ICON_CIRCLE; 2], [1.0, 1.0], if c.done { ICON_DONE } else { ICON_OPEN });
    let line = d.a.hudfont.line as f32;
    let rise = line * ICON_NUMBER_RISE;
    let scale = [ICON_NUMBER_SCALE; 2];
    let text = c.number.to_string();
    let width = d.measure(FontId::Hud, text.as_bytes(), scale)[2];
    d.set_layer(layer + 3);
    let middle = ICON_CIRCLE_AT + ICON_CIRCLE * 0.5;
    d.string(FontId::Hud, at[0] + middle - width * 0.5, at[1] + middle - rise, text.as_bytes(), scale, WHITE);
}

/// The splits' pop (gp−0x56AC) and their text's scale on the icon's
/// (gp−0x56A8).
const SPLIT_WOBBLE: f32 = 0.1;
const SPLIT_TEXT_SCALE: f32 = 1.0001246;
/// The stars by their count (`0x21F380`'s table, `0x4C7F68` + 0x20 each).
const STARS: [[f32; 4]; 5] = [
    [1.0, 1.0, 0.799998, 0.0],
    [1.0, 0.958984, 0.614379, 0.0],
    [1.0, 0.928515, 0.339984, 0.0],
    [1.0, 0.873825, 0.249317, 0.017578],
    [1.0, 0.784374, 0.061328, 0.039453],
];
/// A landing's pop lasts to 0.20715196 of its time (its x = p × 4.827374,
/// `0x49D3DC`, `0x49D3E0`); the combo's end's to 0.3 (x = p × 3.3333333),
/// its "%dX Combo" fading from 0.3 to 0.6.
const LANDED_POP: [f32; 2] = [0.20715196, 4.827374];
const COMBO_END_POP: [f32; 3] = [0.3, 3.3333333, 0.6];
/// The combo's "%dX" scale (`0x4A1C24`, `0x4A1C28`), its clock's place
/// (`0x4A1C3C`, `0x4A1C50`) and size (`0x49D434`).
const COMBO_COUNT_SCALE: [f32; 2] = [2.0, 2.4];
const COMBO_CLOCK_GAP: [f32; 2] = [-4.0, -16.0];
const COMBO_CLOCK_SIZE: f32 = 2.4;
/// The combo timer's quarters' textures (message 3's `+0x10`): 0 to 3.
const QUARTERS: [&str; 4] = ["cc_100", "cc_75", "cc_50", "cc_25"];
/// The milestones' words (0x1C–0x20: `0x4A1C60`, `0x46E7C0`…).
const MILESTONES: [&str; 5] = ["BIG AIR", "LONG RAIL", "LONG PRESS", "LONG PLANT", "LONG GRAB"];
/// The recover bar (`0x49D470`…): its pop to 0.30002192 of RECOVERED!'s
/// time (x = p × 3.3330898, a = 0.15003453), its fade from 0.29996312 by
/// × 4.9981575, gone past 0.50003684; its pieces (`0x21D9E8`): the
/// button 20 px and a 3 px gap, the caps 9 px, the fill 3 px in.
const BAR_POP: [f32; 3] = [0.30002192, 3.3330898, 0.15003453];
const BAR_FADE: [f32; 3] = [0.29996312, 4.9981575, 0.50003684];
const BAR_BUTTON: f32 = 20.0;
const BAR_GAP: f32 = 3.0;
const BAR_CAP: f32 = 9.0;
const BAR_MID: f32 = 18.0;
/// The fill's colour (`0x4C8068`, R, G, B, A): untextured, its colour at
/// full (× 255).
const BAR_FILL: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// The speedometer's (`0x220108`, `0x49D750`…): cm/s to km/h, to mph, the
/// number's scale for up to two digits and for more, its lift.
const KMH: f32 = 0.036;
const MPH: f32 = 0.621;
const SPEED_SCALE: [f32; 2] = [1.3623675, 1.121412];
const SPEED_LIFT: f32 = 14.003287;

/// The finish time's scale (`0x49D730`).
const FINISH_SCALE: f32 = 1.9075785;
/// The records board (`hud_draw`, `0x1ED14C`, layout 23): the scores'
/// column right-aligned 66.997185 × the record's x scale from its left
/// (`0x49D3A0`); the places' suffixes ("ST", "ND", "RD", `0x46E780`) at half
/// scale, 1 px past the digit and 1.5995806 down (`0x49D3A4`); the player's
/// row on a box in (1, 1, 0, 0) ARGB (`0x4C8028`, from `0x4C6558`, set by
/// the module's static constructor), a layer under the text.
const BOARD_COLUMN: f32 = 66.997185;
const BOARD_SUFFIX_DOWN: f32 = 1.5995806;
const BOARD_SUFFIXES: [&[u8]; 3] = [b"ST", b"ND", b"RD"];
const BOARD_BOX: [f32; 4] = [1.0, 1.0, 0.0, 0.0];
/// The switch icon's alpha when riding the natural stance (`0x49D4C0`).
const SWITCH_DIM: f32 = 0.2;

/// The progress bar's pieces (`0x4C8658`, 16 bytes each: the name's hash,
/// width, height, the texture; set by the module's static constructor
/// `0x212830`, the textures found by `0x20EB98`): the line; the markers for
/// the view's rider, a CPU rider and another player; the arrow for a rider
/// out of the window; by checkpoint kind (entries 5–10).
const LINE: &str = "radarline";
const MARKERS: [(&str, [f32; 2]); 3] = [("radar1P ply", [43.0, 23.0]), ("radar1P encpu", [30.0, 18.0]), ("radar1P enply", [24.0, 15.0])];
const OFF: (&str, [f32; 2]) = ("offup", [20.0, 12.0]);
const CHECKPOINTS: [(&str, [f32; 2]); 6] = [("chkstart", [40.0, 8.0]), ("chkpt", [40.0, 8.0]), ("chkstart", [40.0, 8.0]), ("radar2P ply", [17.0, 24.0]), ("radar2P encpu", [14.0, 19.0]), ("radar2P enply", [14.0, 19.0])];
/// The window the bar shows: from 50 m behind the view's rider, 100 m
/// long (`0x49D58C`, `0x49D590`), 20 px more each end for the markers.
const BEHIND: f32 = 5000.0;
const SPAN: f32 = 10000.0;
const MARGIN: f32 = 20.0;
/// Half the line's width and the fill's (`0x49D59C`, `0x49D5A0`); pixels a
/// centimetre of a rider's side (`0x49D598`, `0x49D5A4`).
const LINE_HALF: f32 = 5.499532;
const FILL_HALF: f32 = 2.749766;
const SIDE_PX: f32 = 0.0050000004;
/// The fill's colour (R, G, B, A: 0x80, 0, 0, 0x80) and the rest's.
const FILL: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
/// The two-view bar (`0x20FB88`): the line's half width (`0x49D5B0`), the
/// fade a pixel near its ends (`0x49D5BC`), the widget's pixels a
/// centimetre a pixel of its height (`0x20EC60`'s `+0x30`).
const SPLIT_LINE_HALF: f32 = 2.749_766;
const SPLIT_FADE: f32 = 0.016666668;
const SPLIT_PER_CM: f32 = 0.0001;
const OPAQUE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// What a player's options say that the HUD reads: the speed's unit (bit
/// 19 of `0x535010`, set for km/h).
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub kmh: bool,
    /// The widescreen option (bits 20–21) at 2, anamorphic.
    pub anamorphic: bool,
}

impl Options {
    /// From the options word (`0x535010`).
    pub fn from_word(word: u32) -> Options {
        Options { kmh: word & (1 << 19) != 0, anamorphic: word & 0x30_0000 == 0x20_0000 }
    }
}

/// The options word's first value (`0x14F4F8`, from the console's
/// settings): bits 19 (km/h), 25 and 28 set, `0x12080000`; the screen mode
/// (bits 20–21) and the language (bits 22–24) from the console's screen and
/// language, here 4:3 and American English (0).
pub const OPTIONS_START: u32 = 0x1208_0000;

/// [`OPTIONS_START`] of the release played: NTSC-U's `0x14F4F8` clears bit
/// 19 (miles an hour) and takes no language (`docs/releases.md`).
pub fn options_start() -> u32 {
    crate::optscreens::game_defaults(OPTIONS_START)
}

/// The screen mode's bits (20–21) `0x14F4F8` takes from the console's
/// screen setting (its system configuration's `+0x24`: 0 4:3, 1 full, 2
/// 16:9): full gives 2 (anamorphic), 16:9 gives 1, any other 0 (4:3).
pub fn console_screen_bits(setting: u32) -> u32 {
    match setting {
        1 => 0x20_0000,
        2 => 0x10_0000,
        _ => 0,
    }
}

pub(crate) struct Painter<'a> {
    a: &'a Assets,
    /// The layout table's first record ([`Painter::rec`]): 0, or
    /// `hud_layout::SPLIT` with two views.
    base: usize,
    /// The view drawn, as `hud_place` takes it (`hud_align_x`, `0x21E798`:
    /// bit 0 mirrors the place across the screen): 0, or 1 for the second
    /// view's elements.
    view: u32,
    pub(crate) out: Vec<Quad>,
    /// The render state's layer as last set.
    pub(crate) layer: i32,
    /// The anchor of the element last placed ([`Painter::at`]), which its
    /// quads take ([`Quad::anchor`]).
    pub(crate) anchor: f32,
    /// The fonts' shadow offset (`+0x28`) and colour (`+0x50`), ARGB.
    pub(crate) shadow: [[f32; 2]; 2],
    pub(crate) shadow_colour: [[f32; 4]; 2],
    /// The clock's metrics (`hud+0x16C`…, `hud_setup`): the separator's,
    /// a digit pair's and the sign's widths, a narrow 1's shift.
    clock: [f32; 4],
    /// `hudfont`'s scale as the last draw left it (`+0x38`): the texts put
    /// it back to 1, a banked caption leaves its own, which the next
    /// caption's measure takes.
    hud_scale: [f32; 2],
}

/// What the trick messages' handlers leave for each other and for after the
/// slots (`hud_draw`'s registers and stack): the points' pop (its scale,
/// and whether it runs), the letters lit so far, a milestone's word, the
/// recover bar's time (RECOVERED!'s progress, 0 while down, −1 none) and
/// fill, and whether RECOVERED! showed (`+0x34C`, which hides the bar's
/// hint).
struct Messages {
    pop: f32,
    popping: bool,
    lit: usize,
    milestone: Option<&'static str>,
    recover: f32,
    fill: f32,
    recovered: bool,
}

/// The glyph texts' buttons (`0x4C8380`, filled by the HUD module's static
/// constructor `0x212830`, each texture's rectangle by `hud_setup` from the
/// overlay atlas): the name after an '@', the texture, its size (px);
/// "skip" is the cross's picture at the cross's size (`0x21BF48`). (Of the
/// others, cross, circle, tri, l2, r2 and offup, no race text names any.)
const BUTTONS: [(&str, &str, [f32; 2]); 7] = [
    ("square", "square NML", [21.0, 20.0]),
    ("l1", "bsl1", [28.0, 16.0]),
    ("r1", "bsr1", [28.0, 16.0]),
    ("skip", "x NML", [21.0, 20.0]),
    // The others the table holds (no race text names them; the `online`
    // mod's prompts do, `crate::online_ui`).
    ("x", "x NML", [21.0, 20.0]),
    ("circle", "circle NML", [20.0, 20.0]),
    ("tri", "triangle NML", [21.0, 20.0]),
];

/// The buttons the glyph texts know beyond the game's ([`BUTTONS`]), the
/// port's own drawings, read only while [`crate::Assets::port_glyphs`] is
/// set (the `crisp-ui` mod): the name after an '@', the glyph's name in
/// `ssx3_mods::crisp_ui::GLYPHS`, its size (px; the game's shoulder
/// buttons' and face buttons' sizes). `pl1` and `pr1` are L1 and R1 as
/// their names say (the game's `l1` shows the L2 picture).
pub const PORT_BUTTONS: [(&str, &str, [f32; 2]); 12] = [
    ("pl1", "l1", [28.0, 16.0]),
    ("pr1", "r1", [28.0, 16.0]),
    ("pl2", "l2", [28.0, 16.0]),
    ("pr2", "r2", [28.0, 16.0]),
    ("pl3", "l3", [28.0, 16.0]),
    ("pr3", "r3", [28.0, 16.0]),
    ("start", "start", [28.0, 16.0]),
    ("select", "select", [28.0, 16.0]),
    ("up", "up", [20.0, 20.0]),
    ("down", "down", [20.0, 20.0]),
    ("left", "left", [20.0, 20.0]),
    ("right", "right", [20.0, 20.0]),
];

/// The song box's pieces (texture records 20–22, `hud+0x4E4`…), the end
/// pieces' widths and what the middle leaves of the width; its text's top
/// (`0x49D768`); its colours (ARGB): the radio's, artist's and album's, and
/// the title's.
const CHYRON: [&str; 3] = ["chyronleft", "chyron", "chyronright"];
const CHYRON_ENDS: [f32; 2] = [42.0, 14.0];
const CHYRON_MIDDLE: f32 = 56.0;
const SONG_TEXT_TOP: f32 = 14.002357;
const SONG_BLACK: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
const SONG_WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// "Press X to skip"'s record (layout + 0xAD4).
const SKIP_RECORD: usize = 77;

/// The glyph texts' scale (`gp+0x1EE0`, 0.7 from the static constructor);
/// their font is `fefont` (`hud+0x428`).
const GLYPH_SCALE: f32 = 0.7;

/// The Uber hints (`gp−0xF20`, which by [`Hud::uber_hint`]) and the
/// recover bar's (`gp−0xF18`), as the executable holds them.
const UBER_HINTS: [&str; 2] = ["UBER TRICK = @l1 + @square", "UBER TRICK = @r1 + @square"];
const RECOVER_HINT: &str = "RECOVER = @square";

/// A glyph text's piece: a run of text and its width, or a button.
pub(crate) enum Run<'t> {
    Text(&'t str, f32),
    Button(&'static str, [f32; 2]),
    /// A [`PORT_BUTTONS`] entry by index, and its size.
    Glyph(u8, [f32; 2]),
}

/// 1 + sin(4πx) × `amp` × (1 − x²), the sine from the game's table.
fn wobble(x: f32, amp: f32) -> f32 {
    let k = (x * SPIN[0] * SPIN[1]) as i32 & 0x1FF;
    sine_table(k as usize) * amp * (1.0 - x * x) + 1.0
}

/// The game's sine table (`0x5049B8`, filled by `sine_table_fill`
/// `0x392940`): entry k is the game's sine of k × 2π/512 (gp−0x269C).
fn sine_table(k: usize) -> f32 {
    game_sin(k as f32 * 0.012271846)
}

/// The game's sine (`0x31BA28`): x brought to within π/4 of a multiple n of
/// π/2 (n = x × 2/π ± 0.5, truncated), then on even n the odd polynomial
/// and on odd n the even one (the cosine's), negated when n has bit 1
/// (the constants at gp−0x2EB0 to gp−0x2E90).
pub fn game_sin(x: f32) -> f32 {
    let half = if x < 0.0 { -0.5 } else { 0.5 };
    let n = (x * 0.636_619_75 + half) as i32;
    let r = x - n as f32 * 1.570_796_4;
    let r2 = r * r;
    let v = if n & 1 == 0 {
        (((r2 * 2.755_732_3e-6 + -1.984_127_3e-4) * r2 + 8.333_334e-3) * r2 + -0.166_666_67) * r2 * r + r
    } else {
        (((r2 * 2.480_159_1e-5 + -1.388_889e-3) * r2 + 4.166_666_8e-2) * r2 + -0.5) * r2 + 1.0
    };
    if n & 2 != 0 { -v } else { v }
}

#[cfg(test)]
fn rec(a: &Assets, i: usize) -> &Record {
    &a.layout[i]
}

impl<'a> Painter<'a> {
    pub(crate) fn new(a: &'a Assets) -> Painter<'a> {
        // `hud_setup`: measured at scale 1 with the font as loaded (no shadow).
        let m = |s: &[u8]| a.hudfont.measure(s, [1.0, 1.0], [0.0, 0.0], false)[2];
        let pair = m(b"00");
        Painter { a, base: 0, view: 0, out: Vec::new(), layer: 0, anchor: CENTRE, shadow: [SHADOW; 2], shadow_colour: [BLACK; 2], clock: [m(b":"), pair, m(b"-"), (pair - m(b"11")) * 0.25], hud_scale: [1.0, 1.0] }
    }

    /// Layout record `i` of the table the draw picked: the one-player
    /// layout (`0x4764F0`) with one view, the split screen's (`0x477030`,
    /// records 80–159) with two; the position's pieces (160–168) are both's.
    fn rec(&self, i: usize) -> &'a Record {
        let a: &'a Assets = self.a;
        if i < ssx3_formats::hud_layout::SPLIT { &a.layout[self.base + i] } else { &a.layout[i] }
    }

    pub(crate) fn font(&self, f: FontId) -> &'a Metrics {
        match f {
            FontId::Fe => &self.a.fefont,
            FontId::Hud => &self.a.hudfont,
        }
    }

    /// `hud_place` ([`place::place`]), its anchor noted for the quads
    /// drawn from it.
    fn at(&mut self, pos: [f32; 2], size: [f32; 2], scale: [f32; 2], align: [i8; 2], view: u32) -> [f32; 2] {
        self.anchor_on(pos[0], view);
        place::place(pos, size, scale, align, view)
    }

    /// The anchor of an element placed from `x` some other way than by
    /// [`Painter::at`] (in `view`, mirrored as `hud_align_x` mirrors).
    fn anchor_on(&mut self, x: f32, view: u32) {
        self.anchor = if view & place::MIRROR != 0 { 640.0 - x } else { x };
    }

    pub(crate) fn set_layer(&mut self, layer: i32) {
        self.layer = layer & 0x1F;
    }

    /// `hud_draw_quad` (`0x1F11D8`): an overlay texture by name, nothing if
    /// it isn't there.
    fn quad(&mut self, name: &str, pos: [f32; 2], size: [f32; 2], scale: [f32; 2], argb: [f32; 4]) {
        let Some(t) = self.a.textures.texture(name) else { return };
        self.out.push(Quad { source: Source::Overlay(t.image), uv: t.uv, pos, size: [size[0] * scale[0], size[1] * scale[1]], rgba: rgba(argb), layer: self.layer, anchor: self.anchor });
    }

    /// An overlay texture by name over a box, its texture rectangle given by
    /// `uv` from the texture's, at the layer set.
    pub(crate) fn sprite(&mut self, name: &str, pos: [f32; 2], size: [f32; 2], uv: impl FnOnce([f32; 4]) -> [f32; 4], rgba: [f32; 4]) {
        let Some(t) = self.a.textures.texture(name) else { return };
        self.out.push(Quad { source: Source::Overlay(t.image), uv: uv(t.uv), pos, size, rgba, layer: self.layer, anchor: self.anchor });
    }

    /// An untextured box.
    pub(crate) fn solid(&mut self, pos: [f32; 2], size: [f32; 2], rgba: [f32; 4]) {
        self.out.push(Quad { source: Source::Solid, uv: [0.0, 0.0, 1.0, 1.0], pos, size, rgba, layer: self.layer, anchor: self.anchor });
    }

    /// `0x391800`: a string with its pen at (x, y): the shadow first, a
    /// layer down, then the text.
    pub(crate) fn string(&mut self, f: FontId, x: f32, y: f32, text: &[u8], scale: [f32; 2], argb: [f32; 4]) {
        let m = self.font(f);
        let (x, y) = (x + f32::from(m.origin[0]) * scale[0], y + f32::from(m.origin[1]) * scale[1]);
        let k = f as usize;
        let sh = self.shadow[k];
        if sh != [0.0, 0.0] {
            let layer = (self.layer - 1).max(0);
            self.glyphs(f, [x + sh[0], y + sh[1]], text, scale, self.shadow_colour[k], layer);
        }
        self.glyphs(f, [x, y], text, scale, argb, self.layer);
    }

    fn glyphs(&mut self, f: FontId, [x, y]: [f32; 2], text: &[u8], scale: [f32; 2], argb: [f32; 4], layer: i32) {
        let m = self.font(f);
        let [aw, ah] = [m.atlas[0] as f32, m.atlas[1] as f32];
        let colour = [argb[1] * TEXT_RGB, argb[2] * TEXT_RGB, argb[3] * TEXT_RGB, argb[0]];
        for (pos, size, g) in m.layout(text, x, y, scale) {
            let uv = [f32::from(g.x) / aw, f32::from(g.y) / ah, (f32::from(g.x) + f32::from(g.width)) / aw, (f32::from(g.y) + f32::from(g.height)) / ah];
            self.out.push(Quad { source: Source::Font(f), uv, pos, size, rgba: colour, layer, anchor: self.anchor });
        }
    }

    fn measure(&self, f: FontId, text: &[u8], scale: [f32; 2]) -> [f32; 4] {
        self.font(f).measure(text, scale, self.shadow[f as usize], false)
    }

    /// `hud_draw_text` (`0x1F1B78`): a string at a layout record, measured
    /// and aligned, in the record's colour (or `colour`) and layer, its
    /// shadow in black at the text's alpha.
    fn text(&mut self, f: FontId, r: usize, text: &[u8], colour: Option<[f32; 4]>) {
        self.text_ex(f, r, text, [1.0, 1.0], [0.0, 0.0], colour, None);
    }

    /// `hud_draw_text` with all it takes: the record's scale × `scale`, the
    /// place moved by `offset`, the alignment `align` in place of the
    /// record's; the box drawn (left, top, width, height).
    #[allow(clippy::too_many_arguments)]
    fn text_ex(&mut self, f: FontId, r: usize, text: &[u8], scale: [f32; 2], offset: [f32; 2], colour: Option<[f32; 4]>, align: Option<[i8; 2]>) -> [f32; 4] {
        let rc = *self.rec(r);
        let scale = [rc.scale[0] * scale[0], rc.scale[1] * scale[1]];
        let box_ = self.measure(f, text, scale);
        let mut p = self.at(place::pos(&rc), [box_[2], box_[3]], [1.0, 1.0], align.unwrap_or(rc.align), self.view);
        p = [p[0] + offset[0], p[1] + offset[1]];
        let argb = colour.unwrap_or(rc.argb);
        self.set_layer(i32::from(rc.layer));
        let k = f as usize;
        self.shadow_colour[k] = [argb[0], 0.0, 0.0, 0.0];
        self.string(f, p[0], p[1], text, scale, argb);
        self.shadow_colour[k] = BLACK;
        if f == FontId::Hud {
            self.hud_scale = [1.0, 1.0];
        }
        [p[0], p[1], box_[2], box_[3]]
    }

    /// `0x1F1E70`: a string `t` of the way from record `ra` to record `rb`:
    /// measured at the font's own scale, placed at each record by its
    /// scale × `scale` and its alignment, the place and the scale taken
    /// between; in `colour` with its alpha × (1 − t), or the records'
    /// colours taken between; at record 26's layer. The box drawn.
    #[allow(clippy::too_many_arguments)]
    fn text_between(&mut self, t: f32, f: FontId, ra: usize, rb: usize, text: &[u8], scale: [f32; 2], colour: Option<[f32; 4]>) -> [f32; 4] {
        let (a, b) = (*self.rec(ra), *self.rec(rb));
        let m = self.measure(f, text, [1.0, 1.0]);
        let sa = [a.scale[0] * scale[0], a.scale[1] * scale[1]];
        let sb = [b.scale[0] * scale[0], b.scale[1] * scale[1]];
        let pa = self.at(place::pos(&a), [m[2] * sa[0], m[3] * sa[1]], [1.0, 1.0], a.align, self.view);
        let pb = self.at(place::pos(&b), [m[2] * sb[0], m[3] * sb[1]], [1.0, 1.0], b.align, self.view);
        let between = |x: f32, y: f32| (y - x) * t + x;
        let p = [between(pa[0], pb[0]), between(pa[1], pb[1])];
        let s = [between(sa[0], sb[0]), between(sa[1], sb[1])];
        let argb = match colour {
            Some(c) => [c[0] * (1.0 - t), c[1], c[2], c[3]],
            None => std::array::from_fn(|i| between(a.argb[i], b.argb[i])),
        };
        self.set_layer(i32::from(self.rec(26).layer));
        self.string(f, p[0], p[1], text, s, argb);
        if f == FontId::Hud {
            self.hud_scale = [1.0, 1.0];
        }
        [p[0], p[1], m[2] * s[0], m[3] * s[1]]
    }

    /// `0x1F14F8`: a string coming apart as `p` rises: each character drawn
    /// moved by p × an offset of its own (by its distance from the middle
    /// and its code), the pen moving by its glyph's right edge.
    fn scatter(&mut self, p: f32, f: FontId, pos: [f32; 2], text: &[u8], scale: [f32; 2], argb: [f32; 4]) {
        let n = text.len() as i32;
        let mut x = pos[0];
        for (i, &c) in text.iter().enumerate() {
            let mut k = i as i32 - (n >> 1);
            let back = k < 0;
            if k == 0 {
                k = 1;
            } else if back {
                k = -k;
            }
            let dx = ((k * i32::from(c & 0xF)) << 2) & 0x7F;
            let dx = if back { -dx } else { dx };
            let dy = -((2 * k * i32::from((c & 0x7F) >> 1) * 5) & 0x7F);
            self.string(f, x + p * dx as f32, pos[1] + p * dy as f32, &[c], scale, argb);
            if let Some(g) = self.font(f).lookup(c) {
                x += (i32::from(g.left) + i32::from(g.width)) as f32 * scale[0];
            }
        }
    }

    /// `0x21F380`: `count` stars (`ptstar`, record 16) in a row, two pixels
    /// apart, at the record or centred on `centre`, each `scale` × the
    /// record's, in the count's colour with its alpha × `alpha`.
    fn stars(&mut self, alpha: f32, count: i32, centre: Option<[f32; 2]>, scale: [f32; 2]) {
        if count <= 0 {
            return;
        }
        let rc = *self.rec(16);
        let size = place::size(&rc, Some([1.0, 1.0]));
        let s = [rc.scale[0] * scale[0], rc.scale[1] * scale[1]];
        let row = size[0] * count as f32 + (count - 1) as f32 * 2.0;
        let mut p = match centre {
            None => self.at(place::pos(&rc), [row, size[1]], s, rc.align, 0),
            Some(c) => [c[0] - row * s[0] * 0.5, c[1] - size[1] * s[1] * 0.5],
        };
        self.set_layer(i32::from(rc.layer));
        let mut colour = STARS[(count as usize - 1).min(4)];
        colour[0] *= alpha;
        for _ in 0..count {
            self.quad("ptstar", p, size, s, colour);
            p[0] += (size[0] + 2.0) * s[0];
        }
    }

    /// A trick message's icon (`hud_draw_quad` at its record, its given size).
    fn icon(&mut self, name: &str, r: usize) {
        let rc = *self.rec(r);
        let size = place::size(&rc, Some([1.0, 1.0]));
        let p = self.at(place::pos(&rc), size, rc.scale, rc.align, self.view);
        self.set_layer(i32::from(rc.layer));
        self.quad(name, p, size, rc.scale, rc.argb);
    }

    /// `hud_glyph_text_layout` (`0x1E92F0`): `text` in pieces, each '@'
    /// and the name after it (to a space or the end) a button, the runs
    /// between measured in `fefont` at the glyph texts' scale (to their
    /// advance before a button: `0x391D40`'s flag), the buttons at their
    /// own size; the width their sum, the height the larger of the font's
    /// line and the tallest button, the runs a half of the difference down.
    pub(crate) fn glyph_layout<'t>(&self, text: &'t str) -> (Vec<Run<'t>>, [f32; 2], f32) {
        let s = [GLYPH_SCALE, GLYPH_SCALE];
        let sh = self.shadow[FontId::Fe as usize];
        let fe = self.font(FontId::Fe);
        let mut runs = Vec::new();
        let mut rest = text;
        while let Some(at) = rest.find('@') {
            let run = &rest[..at];
            if !run.is_empty() {
                runs.push(Run::Text(run, fe.measure(run.as_bytes(), s, sh, true)[2]));
            }
            let name_end = rest[at + 1..].find(' ').map_or(rest.len(), |k| at + 1 + k);
            let name = &rest[at + 1..name_end];
            if let Some(&(_, texture, size)) = BUTTONS.iter().find(|(n, ..)| *n == name) {
                runs.push(Run::Button(texture, size));
            } else if self.a.port_glyphs
                && let Some(k) = PORT_BUTTONS.iter().position(|(n, ..)| *n == name)
            {
                runs.push(Run::Glyph(k as u8, PORT_BUTTONS[k].2));
            }
            rest = &rest[name_end..];
        }
        if !rest.is_empty() {
            runs.push(Run::Text(rest, fe.measure(rest.as_bytes(), s, sh, false)[2]));
        }
        let width = runs.iter().map(|r| match r { Run::Text(_, w) => *w, Run::Button(_, size) | Run::Glyph(_, size) => size[0] }).sum();
        let line = fe.line as f32 * GLYPH_SCALE;
        let tallest = runs.iter().map(|r| if let Run::Button(_, size) | Run::Glyph(_, size) = r { size[1] } else { 0.0 }).fold(0.0, f32::max);
        let height = tallest.max(line);
        (runs, [width, height], (height - line) * 0.5)
    }

    /// Drawing a glyph text (`0x1E95E8`) at record `r`'s place, scale,
    /// colour and alignment (centred at 0, from the right or bottom above
    /// it): the runs in `fefont` at the glyph scale × the record's, each
    /// button a quad of its size × the record's scale centred on the line,
    /// at the layer the last draw left.
    fn glyph_text(&mut self, r: usize, text: &str) {
        let rc = *self.rec(r);
        self.glyph_text_at(text, place::pos(&rc), rc.scale, rc.argb, rc.align);
    }

    /// `0x1E95E8` with its arguments: the place, the scale, the colour and
    /// the alignment given.
    pub(crate) fn glyph_text_at(&mut self, text: &str, pos: [f32; 2], scale: [f32; 2], argb: [f32; 4], align: [i8; 2]) {
        self.anchor_on(pos[0], 0);
        let (runs, [w, h], down) = self.glyph_layout(text);
        let [sx, sy] = scale;
        let [mut x, mut y] = pos;
        match align[0] {
            0 => x -= w * sx * 0.5,
            a if a > 0 => x -= w * sx,
            _ => {}
        }
        match align[1] {
            0 => y -= h * sy * 0.5,
            a if a > 0 => y -= h * sy,
            _ => {}
        }
        let middle = y + h * sy * 0.5;
        for run in runs {
            match run {
                Run::Button(texture, size) => {
                    self.sprite(texture, [x, middle - size[1] * sy * 0.5], [size[0] * sx, size[1] * sy], |uv| uv, rgba(argb));
                    x += size[0] * sx;
                }
                Run::Glyph(k, size) => {
                    let (pos, size) = ([x, middle - size[1] * sy * 0.5], [size[0] * sx, size[1] * sy]);
                    self.out.push(Quad { source: Source::Glyph(k), uv: [0.0, 0.0, 1.0, 1.0], pos, size, rgba: rgba(argb), layer: self.layer, anchor: self.anchor });
                    x += size[0];
                }
                Run::Text(t, width) => {
                    self.string(FontId::Fe, x, y + down * sy, t.as_bytes(), [GLYPH_SCALE * sx, GLYPH_SCALE * sy], argb);
                    x += width * sx;
                }
            }
        }
    }

    /// The crash's recover bar (`0x21D9E8`, record 54): the recover button
    /// at its left, then the bar of two caps and a middle, filled red to
    /// `fill` a layer up; `scale` × the record's, everything × `alpha`. Its
    /// hint, "RECOVER = @square" at record 55, follows it ([`Self::glyph_text`]).
    fn recover_bar(&mut self, fill: f32, alpha: f32, scale: [f32; 2]) {
        let rc = *self.rec(54);
        let s = [rc.scale[0] * scale[0], rc.scale[1] * scale[1]];
        let size = place::size(&rc, None);
        let (mut w, h) = (size[0] * s[0], size[1] * s[1]);
        let [mut x, y] = self.at(place::pos(&rc), [w, h], [1.0, 1.0], rc.align, self.view);
        self.set_layer(i32::from(rc.layer));
        let colour = [1.0, 1.0, 1.0, alpha];
        let button = [BAR_BUTTON * s[0], BAR_BUTTON * s[1]];
        self.sprite("square NML", [x, y + (h - button[1]) * 0.5], button, |uv| uv, colour);
        x += (BAR_BUTTON + BAR_GAP) * s[0];
        w -= (BAR_BUTTON + BAR_GAP) * s[0];
        let (bar_x, bar_w) = (x, w);
        // `hud_setup`'s piece scale and count for the record (`0x476C88`):
        // the room after the button and the caps.
        let room = size[0] - (BAR_BUTTON + BAR_GAP);
        let (piece, middle) = if room - BAR_MID < 0.0 { (room * 0.055555556, false) } else { (1.0, true) };
        let cap = s[0] * piece * BAR_CAP;
        self.sprite("Wipeout Bar Cap", [x, y], [cap, h], |uv| uv, colour);
        x += cap;
        if middle {
            let mid = w - (cap + cap);
            self.sprite("Wipeout Bar Mid", [x, y], [mid, h], |uv| uv, colour);
            x += mid;
        }
        self.sprite("Wipeout Bar Cap", [x, y], [cap, h], |uv| [uv[2], uv[1], uv[0], uv[3]], colour);
        if fill > 0.0 {
            let (mx, my) = (BAR_GAP * s[0], BAR_GAP * s[1]);
            self.set_layer(i32::from(rc.layer) + 1);
            let mut c = BAR_FILL;
            c[3] *= alpha;
            self.solid([bar_x + mx, y + my], [(bar_w - (mx + mx)) * fill, h - (my + my)], c);
        }
    }

    /// `hud_draw_text_wrapped` (`0x1F2AE8`): a string wrapped to the
    /// record's width (lines of up to 49 bytes), the lines stacked by its
    /// vertical alignment, each aligned on its own.
    fn wrapped(&mut self, r: usize, text: &[u8]) {
        self.wrapped_in(FontId::Fe, r, text);
    }

    /// [`Painter::wrapped`] in a font.
    fn wrapped_in(&mut self, fe: FontId, r: usize, text: &[u8]) {
        let rc = *self.rec(r);
        self.anchor_on(f32::from(rc.x), 0);
        let size = place::size(&rc, None);
        let scale = rc.scale;
        let mut lines = Vec::new();
        let mut rest = Some(text);
        while let Some(t) = rest {
            let (line, next) = self.font(fe).wrap(t, scale[0], size[0], self.shadow[fe as usize][0], 0x32);
            lines.push(line);
            rest = next;
        }
        self.set_layer(i32::from(rc.layer));
        let line_h = self.font(fe).line as f32 * scale[1];
        let total = line_h * lines.len() as f32;
        let mut y = f32::from(rc.y);
        match rc.align[1] {
            0 => y -= total * 0.5,
            a if a > 0 => y -= total,
            _ => {}
        }
        for line in lines {
            let w = self.measure(fe, &line, scale)[2];
            let mut x = f32::from(rc.x);
            match rc.align[0] {
                0 => x -= w * 0.5,
                a if a > 0 => x -= w,
                _ => {}
            }
            self.string(fe, x, y, &line, scale, rc.argb);
            y += line_h;
        }
    }

    /// `hud_draw_stack_meter` (`0x21D1E8`): a vertical meter of a piece set
    /// at a record, filled `p` from the bottom (the cut piece's texture cut
    /// with it); its filled box.
    fn stack_meter(&mut self, p: f32, mul: [f32; 2], r: usize, set: usize, counts: (f32, i32), argb: [f32; 4]) -> [f32; 4] {
        let rc = *self.rec(r);
        let size = place::size(&rc, None);
        let (sx, sy) = (rc.scale[0] * mul[0], rc.scale[1] * mul[1]);
        let (w, h, piece_scale) = (size[0] * sx, size[1] * sy, sy * counts.0);
        let [x, y] = self.at(place::pos(&rc), [w, h], [1.0, 1.0], rc.align, self.view);
        self.set_layer(i32::from(rc.layer));
        let names = ["Top", "Mid Stacker", "Bottom"].map(|part| format!("{} {part}", PIECES[set]));
        let tex = names.each_ref().map(|n| self.a.textures.texture(n).copied());
        let (colour, layer, anchor) = (rgba(argb), self.layer, self.anchor);
        let push = |t: Option<ssx3_formats::lui::Texture>, top: f32, bottom: f32, v0: f32, out: &mut Vec<Quad>| {
            if let Some(t) = t {
                out.push(Quad { source: Source::Overlay(t.image), uv: [t.uv[0], v0, t.uv[2], t.uv[3]], pos: [x, top], size: [w, bottom - top], rgba: colour, layer, anchor });
            }
        };
        let v0 = |t: Option<ssx3_formats::lui::Texture>| t.map_or(0.0, |t| t.uv[1]);
        let bottom = y + h;
        if p == 1.0 {
            let mut at = bottom;
            push(tex[2], at - piece_scale * PIECE, at, v0(tex[2]), &mut self.out);
            at -= piece_scale * PIECE;
            for _ in 0..counts.1.max(0) {
                push(tex[1], at - piece_scale * PIECE, at, v0(tex[1]), &mut self.out);
                at -= piece_scale * PIECE;
            }
            push(tex[0], at - piece_scale * TOP_PIECE, at, v0(tex[0]), &mut self.out);
            return [x, y, w, h];
        }
        let fill = y + h * (1.0 - p);
        // Each piece up from the bottom, the one the fill's edge crosses cut.
        let cut = |t: Option<ssx3_formats::lui::Texture>, top: f32, tall: f32| -> (f32, f32, bool) {
            let v = v0(t);
            if top <= fill {
                let v1 = t.map_or(0.0, |t| t.uv[3]);
                (fill, v + (v1 - v) * (fill - top) / tall, true)
            } else {
                (top, v, false)
            }
        };
        let (top, v, done) = cut(tex[2], bottom - piece_scale * PIECE, piece_scale * PIECE);
        push(tex[2], top, bottom, v, &mut self.out);
        if !done {
            let mut at = top;
            for _ in 0..counts.1.max(0) {
                let (top, v, done) = cut(tex[1], at - piece_scale * PIECE, piece_scale * PIECE);
                push(tex[1], top, at, v, &mut self.out);
                if done {
                    return [x, fill, w, bottom - fill];
                }
                at = top;
            }
            let (top, v, _) = cut(tex[0], at - piece_scale * TOP_PIECE, piece_scale * TOP_PIECE);
            push(tex[0], top, at, v, &mut self.out);
        }
        [x, fill, w, bottom - fill]
    }

    /// `hud_draw_panel` (`0x21E828`): a glow box of `part` round a box, scaled
    /// about its centre, its alpha pulsing between `alpha` with `p` (0 to 2).
    fn panel(&mut self, p: f32, scale: [f32; 2], alpha: [f32; 2], argb: [f32; 4], pos: [f32; 2], size: [f32; 2]) {
        let p = if p > 1.0 { 2.0 - p } else { p };
        let mut colour = argb;
        colour[0] *= alpha[0] + (alpha[1] - alpha[0]) * p;
        let (dw, dh) = (size[0] * (scale[0] - 1.0), size[1] * (scale[1] - 1.0));
        self.panel_pieces([pos[0] - dw * 0.5, pos[1] - dh * 0.5], [size[0] + dw, size[1] + dh], colour);
    }

    /// The panel's three columns: 36-pixel caps on the texture's halves when
    /// wider than 72 (`hud_draw_panel`, as the pips' panel too).
    fn panel_pieces(&mut self, pos: [f32; 2], size: [f32; 2], argb: [f32; 4]) {
        // The HUD's `+0x480`…`+0x48C`: the whole texture.
        let (u0, v0, u1, v1) = (0.0, 0.0, 1.0, 1.0);
        if size[0] > 72.0 {
            let mid = (u0 + u1) * 0.5;
            self.panel_piece(pos, [36.0, size[1]], [u0, v0, mid, v1], argb);
            self.panel_piece([pos[0] + 36.0, pos[1]], [size[0] - 72.0, size[1]], [mid, v0, mid, v1], argb);
            self.panel_piece([pos[0] + size[0] - 36.0, pos[1]], [36.0, size[1]], [mid, v0, u1, v1], argb);
        } else {
            self.panel_piece(pos, size, [u0, v0, u1, v1], argb);
        }
    }

    /// `hud_draw_panel_piece` (`0x21EA48`): a column, in three rows with
    /// 36-pixel ends when taller than 72.
    fn panel_piece(&mut self, pos: [f32; 2], size: [f32; 2], uv: [f32; 4], argb: [f32; 4]) {
        let rows = if size[1] > 72.0 {
            let mid = (uv[1] + uv[3]) * 0.5;
            vec![(pos[1], 36.0, uv[1], mid), (pos[1] + 36.0, size[1] - 72.0, mid, mid), (pos[1] + size[1] - 36.0, 36.0, mid, uv[3])]
        } else {
            vec![(pos[1], size[1], uv[1], uv[3])]
        };
        for (y, h, v0, v1) in rows {
            self.out.push(Quad { source: Source::Particle(PART), uv: [uv[0], v0, uv[2], v1], pos: [pos[0], y], size: [size[0], h], rgba: rgba(argb), layer: self.layer, anchor: self.anchor });
        }
    }

    /// `hud_draw_clock`, `hud_draw_time` (`0x1F1708`, `0x1F1888`): "%02d"
    /// fields in fixed cells with the separator between, a field's 1s
    /// shifted to sit centred; with flag 1 ".%02d" after; flags 2 and 4 a
    /// sign before (− or +). The layer is left as it was.
    fn time(&mut self, r: usize, fields: [i32; 4], time_flags: u32, colour: Option<[f32; 4]>) {
        let rc = *self.rec(r);
        let view = self.view;
        self.time_at(place::pos(&rc), rc.scale, rc.align, view, fields, time_flags, colour.unwrap_or(rc.argb));
    }

    /// `hud_draw_time` with its place, scale, alignment and view flags
    /// given rather than a record's.
    #[allow(clippy::too_many_arguments)]
    fn time_at(&mut self, pos: [f32; 2], scale: [f32; 2], align: [i8; 2], view: u32, fields: [i32; 4], time_flags: u32, argb: [f32; 4]) {
        let [sep, pair, sign, shift] = self.clock;
        let n = if time_flags & 1 != 0 { 4.0 } else { 3.0 };
        let size = [pair * n + (sep + 2.0 + 2.0) * (n - 1.0), self.a.hudfont.line as f32];
        let [mut x, y] = self.at(pos, size, scale, align, view);
        let hud = FontId::Hud;
        let (cell, one) = ((pair + 2.0) * scale[0], shift * scale[0]);
        if time_flags & 6 != 0 {
            self.string(hud, x, y, if time_flags & 2 != 0 { b"-" } else { b"+" }, scale, argb);
            x += sign;
        }
        for (i, v) in fields[..3].iter().enumerate() {
            if i > 0 {
                self.string(hud, x, y, b":", scale, argb);
                x += (sep + 2.0) * scale[0];
            }
            let digits = format!("{v:02}");
            let ones = digits.bytes().take(2).filter(|&c| c == b'1').count() as f32;
            self.string(hud, x + one * ones, y, digits.as_bytes(), scale, argb);
            x += cell;
        }
        if time_flags & 1 != 0 {
            self.string(hud, x, y, format!(".{:02}", fields[3]).as_bytes(), scale, argb);
        }
    }

    /// `0x21ED90`: one of the trick level's letters (pip `i`), by its
    /// [`Pip`] kind: the letter (dim white, or lit in the record's colour);
    /// but for [`Pip::Dim`], behind it its frame (texture record 0,
    /// [`PIP_FRAME`], in the frame record's colour, its width ×
    /// `box_scale`, which message 10 turns); lit, while the level runs, a
    /// panel round that.
    #[allow(clippy::too_many_arguments)]
    fn pip(&mut self, i: usize, kind: Pip, layer_up: i32, text_scale: [f32; 2], box_scale: [f32; 2], level_pulse: f32, level_colour: [f32; 4]) {
        // The second view takes each word's letters from the other end
        // (`0x46E980`), so mirrored they still read forwards.
        let r = if self.view == 0 { 2 * i + 30 } else { usize::from(MIRRORED_PIPS[i]) };
        let rc = *self.rec(r);
        let argb = if kind == Pip::Lit { rc.argb } else { [DIM, 1.0, 1.0, 1.0] };
        let size = place::size(&rc, None);
        let p = self.at(place::pos(&rc), size, text_scale, rc.align, self.view);
        let font_scale = [text_scale[0] * PER_PIXEL * size[0], text_scale[1] * PER_PIXEL * size[1]];
        self.set_layer(i32::from(rc.layer) + layer_up);
        self.string(FontId::Hud, p[0], p[1], &LETTERS[i..=i], font_scale, argb);
        if kind == Pip::Dim {
            return;
        }
        let rb = *self.rec(r + 1);
        let bs = place::size(&rb, None);
        let bs = [bs[0] * box_scale[0], bs[1] * box_scale[1]];
        let bp = self.at(place::pos(&rb), bs, [1.0, 1.0], rc.align, self.view);
        self.set_layer(i32::from(rb.layer) + layer_up);
        // `hud_draw_quad` given a negative width draws the texture mirrored
        // over the box to the left.
        if let Some(t) = self.a.textures.texture(PIP_FRAME) {
            let (mut pos, mut size, mut uv) = (bp, bs, t.uv);
            if size[0] < 0.0 {
                (pos[0], size[0], uv) = (pos[0] + size[0], -size[0], [uv[2], uv[1], uv[0], uv[3]]);
            }
            self.out.push(Quad { source: Source::Overlay(t.image), uv, pos, size, rgba: rgba(rb.argb), layer: self.layer, anchor: self.anchor });
        }
        if kind == Pip::Lit && level_pulse >= 0.0 {
            self.set_layer(i32::from(rb.layer) + layer_up - 1);
            let t = if level_pulse > 1.0 { 2.0 - level_pulse } else { level_pulse };
            let mut c = level_colour;
            c[0] *= t * PIP_PANEL_ALPHA[1] + PIP_PANEL_ALPHA[0];
            let grow = [bs[0] * PIP_PANEL, bs[1] * PIP_PANEL];
            self.panel_pieces([bp[0] - grow[0] * 0.5, bp[1] - grow[1] * 0.5], [bs[0] + grow[0], bs[1] + grow[1]], c);
        }
    }
}

impl Hud {
    /// The meter's piece count and scale for a record (`hud_setup`, from
    /// records 4 and 84): as many 23-pixel middles as fit the height less
    /// the 54 of the ends (rounding at a half), then the scale that makes
    /// them fill it.
    pub fn meter_counts(r: &Record) -> (f32, i32) {
        let h = place::size(r, None)[1];
        let room = h - 54.0;
        let mut n = 1;
        if PIECE < room {
            n = (room * 0.04347826) as i32;
            if (n as f32 + 0.5) * PIECE < room {
                n += 1;
            }
        }
        (h / (n as f32 * PIECE + 54.0), n)
    }

    /// `hud_draw_song_box` (`0x2204E8(hud, layout, one view)`): the box at
    /// record 60 (its place and alignment, scale 1), its heights × 1 / the
    /// screen window's height (`gfx` vtable `+0x154`, `+0x08`: 0.75 in the
    /// letterbox); while not all in (`+0x194` < 1) it slides by (1 − in)²,
    /// from the left with one view (x − f × (x + 30 + width)), else from
    /// the bottom (y + f × (510 − y)). Three pieces, `chyronleft` 42 px,
    /// `chyron` the width − 56, `chyronright` 14, white, at the record's
    /// layer; two layers up, without the fonts' shadow, the lines from
    /// 14.002357 below its top, each by the alignment (20 in from the left,
    /// centred, or 20 in from the right, less its width): "EA RADIO BIG"
    /// in `hudfont` at the record's scale, the title and the rest in
    /// `fefont` at it × 0.75001717, the heights × the window's; colours
    /// (ARGB) the radio's and the artist's and album's black, the title's
    /// white (`0x4C80A8`, `0x4C80E8`, `0x4C80C8`, copied by the module's
    /// static constructor from `0x4C6388`, `0x4C6378`, `0x4C6398`), their
    /// alpha × the text's (`+0x198`). The fonts' shadow goes back to
    /// (2, 2); `hudfont` keeps the scale.
    fn draw_song_box(&self, d: &mut Painter, one_view: bool) {
        let b = &self.song;
        let inv = 1.0 / self.window_height;
        let rc = *d.rec(song::RECORD);
        let hud_scale = [rc.scale[0], rc.scale[1] * inv];
        let size = [b.size[0], b.size[1] * inv];
        let mut p = d.at(place::pos(&rc), size, [1.0, 1.0], rc.align, 0);
        if b.box_in < 1.0 {
            let f = 1.0 - b.box_in;
            let f = f * f;
            if one_view {
                p[0] -= f * (p[0] + 30.0 + size[0]);
            } else {
                p[1] += f * (510.0 - p[1]);
            }
        }
        let layer = i32::from(rc.layer);
        d.set_layer(layer);
        let mut x = p[0];
        for (name, w) in CHYRON.into_iter().zip([CHYRON_ENDS[0], size[0] - CHYRON_MIDDLE, CHYRON_ENDS[1]]) {
            d.sprite(name, [x, p[1]], [w, size[1]], |uv| uv, [1.0, 1.0, 1.0, 1.0]);
            x += w;
        }
        let fe_scale = [hud_scale[0] * song::FE_SCALE, hud_scale[1] * song::FE_SCALE];
        d.shadow = [[0.0, 0.0]; 2];
        d.set_layer(layer + 2);
        let mut y = p[1] + SONG_TEXT_TOP;
        for (i, line) in b.lines.iter().enumerate() {
            let (f, s, mut c) = if i > b.title_last {
                (FontId::Fe, fe_scale, SONG_BLACK)
            } else if i == 0 {
                (FontId::Hud, hud_scale, SONG_BLACK)
            } else {
                (FontId::Fe, fe_scale, SONG_WHITE)
            };
            c[0] *= b.text_alpha;
            let x = match rc.align[0] {
                a if a < 0 => p[0] + 20.0,
                0 => p[0] + (size[0] - line.width) * 0.5,
                _ => p[0] - 20.0 - line.width,
            };
            d.string(f, x, y, &line.text, s, c);
            y += line.height * inv;
        }
        d.shadow = [SHADOW; 2];
        d.hud_scale = hud_scale;
    }

    /// `hud_draw_skip_prompt` (`0x220B18`): "Press @skip to skip" at record
    /// 77 (620, 460, right and bottom, scale 1.2, layer 27) by `0x1E95E8`,
    /// its alpha × the blink folded (2b to 0.5, then 2(1 − b)), `fefont`'s
    /// shadow (2, 2); while a movie plays (the script engine's `+0x504`)
    /// outside the anamorphic mode, its height × 0.75 and 60 px up.
    fn draw_skip(&self, d: &mut Painter, options: Options) {
        let rc = *d.rec(SKIP_RECORD);
        let (mut pos, mut scale) = (place::pos(&rc), rc.scale);
        if self.movie && !options.anamorphic {
            scale[1] *= 0.75;
            pos[1] -= 60.0;
        }
        let b = self.skip_blink;
        let fold = if b <= 0.5 { b + b } else { (1.0 - b) + (1.0 - b) };
        let mut c = rc.argb;
        c[0] *= fold;
        d.shadow[FontId::Fe as usize] = SHADOW;
        d.set_layer(i32::from(rc.layer));
        d.glyph_text_at(&self.skip_text, pos, scale, c, rc.align);
    }

    /// `hud_draw` for the first view: the quads to put on screen, through
    /// the renderer's screen window ([`window_quad`]); the song box's own
    /// 1 / height undoes the window for its heights only (retail Snow Jam
    /// intro: the box's bottom 30 px of 930 above the bottom bar, "Press X
    /// to skip" likewise inside the picture).
    pub fn draw(&self, a: &Assets, race: &Race, you: &Player, options: Options) -> Vec<Quad> {
        self.draw_views(a, race, &[you], options)
    }

    /// `hud_draw` for each view drawn: with two (split screen, the view
    /// list's `+0x10`, and [`Hud::second`] kept) the split layout
    /// (`0x477030`), `views[1]` the second player's rider, its elements
    /// mirrored across the screen (`hud_align_x`'s view).
    pub fn draw_views(&self, a: &Assets, race: &Race, views: &[&Player], options: Options) -> Vec<Quad> {
        let mut out = self.draw_unwindowed(a, race, views, options);
        for q in &mut out {
            window_quad(self.window_top, self.window_height, q);
        }
        out
    }

    fn draw_unwindowed(&self, a: &Assets, race: &Race, views: &[&Player], options: Options) -> Vec<Quad> {
        let mut d = Painter::new(a);
        let second = self.second.as_ref().zip(views.get(1)).filter(|_| self.views == 2);
        if second.is_some() {
            d.base = ssx3_formats::hud_layout::SPLIT;
        }
        // Step 2: the song box, unless the hide count is up (a cinematic
        // doesn't hide it), while its clock runs; "Press X to skip" while
        // its blink runs (`+0xC94` ≥ 0), whatever hides the rest. (One
        // view: the box slides in from the left; two, up from the bottom.)
        if self.hide == 0 && self.flags & flags::SONG != 0 && self.song.time > 0.0 {
            self.draw_song_box(&mut d, second.is_none());
        }
        if self.skip_blink >= 0.0 {
            self.draw_skip(&mut d, options);
        }
        // Step 3: hidden (a cinematic), the hide count up (an overlay open)
        // or a replay playing back (`0x1EC9AC`–`0x1EC9EC`), nothing more.
        if self.hidden || self.hide > 0 || self.replaying {
            return d.out;
        }
        // Step 4, each view: the first player's, then the second's with its
        // own view state and trick messages, mirrored.
        let none = self.option == 2;
        if let Some(&you) = views.first() {
            self.draw_view(&mut d, race, you, options);
        }
        if let Some((s, &you)) = second {
            let other = Hud { view: s.view.clone(), feed: s.feed.clone(), ..self.clone() };
            d.view = crate::place::MIRROR;
            other.draw_view(&mut d, race, you, options);
            d.view = 0;
        }
        // The big message, or the countdown.
        if self.big == BIG_GO {
            let rc = *d.rec(8);
            let s = self.big_progress * GROW[0] + GROW[1];
            let size = place::size(&rc, Some([1.0, 1.0]));
            let size = [size[0] * s, size[1] * s];
            let p = d.at(place::pos(&rc), size, rc.scale, rc.align, d.view);
            let mut c = rc.argb;
            c[0] = 1.0 - (self.big_progress - GROW[0]) * FADE;
            d.set_layer(i32::from(rc.layer));
            d.quad("go", p, size, rc.scale, c);
        } else if self.big == BIG_MISSION {
            // MISSION SUCCESS (`0x1F0970`): "MISSION SUCCESS" at layout 58
            // and, with money, its amount (`fe_format_money`, the race's English) at 59, `hudfont` at
            // the records' scale × (0.4 + 0.6 p), their alphas faded past
            // 0.6 as GO's.
            let p = self.big_progress;
            let fade = if GROW[0] < p { 1.0 - (p - GROW[0]) * FADE } else { 1.0 };
            let s = p * GROW[0] + GROW[1];
            let mut c = d.rec(58).argb;
            c[0] *= fade;
            d.text_ex(FontId::Hud, 58, MISSION_SUCCESS, [s, s], [0.0, 0.0], Some(c), None);
            if self.big_value > 0 {
                let mut c = d.rec(59).argb;
                c[0] *= fade;
                d.text_ex(FontId::Hud, 59, crate::charequip::money(self.big_value).as_bytes(), [s, s], [0.0, 0.0], Some(c), None);
            }
        } else if self.big == BIG_NONE && race.to_start > 0 {
            let n = race.to_start / 60 + i32::from(race.to_start % 60 != 0);
            let f = (race.to_start % 60) as f32 * 0.016666668;
            let alpha = if f < COUNT_FADE_IN {
                f * 10.0
            } else if GROW[0] < f {
                1.0 - (f - GROW[0]) * FADE
            } else {
                1.0
            };
            let rc = *d.rec(8 + n as usize);
            let s = f * GROW[0] + GROW[1];
            let size = place::size(&rc, Some([1.0, 1.0]));
            let size = [size[0] * s, size[1] * s];
            let p = d.at(place::pos(&rc), size, rc.scale, rc.align, d.view);
            let mut c = rc.argb;
            c[0] = alpha;
            d.set_layer(i32::from(rc.layer));
            d.quad(&format!("nm{n}w"), p, size, rc.scale, c);
        }
        // The clock, red in the low-time blink's second half.
        if !none && self.flags & flags::CLOCK != 0 {
            let colour = (self.blink >= 0.5).then_some(LOW_TIME);
            d.time(26, self.clock, (self.flags >> 3) & 1, colour);
        }
        // The mail icon (`0x1F0F84`, flag 0x80000) at record 61: white
        // (`0x4C8188`) in its pulse's first half, orange (`0x4C81A8`) past
        // it.
        if !none && self.flags & flags::MAIL != 0 {
            let rc = *d.rec(61);
            let size = place::size(&rc, d.a.textures.texture("mail_icon").map(|_| [1.0, 1.0]));
            let p = d.at(place::pos(&rc), size, rc.scale, rc.align, d.view);
            d.set_layer(i32::from(rc.layer));
            d.quad("mail_icon", p, size, rc.scale, if 0.5 < self.mail.1 { MAIL_ORANGE } else { WHITE });
        }
        d.out
    }

    /// `hud_draw`'s step 4 for one view (`d.view` its index): the finish
    /// display, then, unless the HUD option is none, the trick messages,
    /// the recover bar, the meter, the Uber hint, the position, the speed,
    /// the switch and (one view) the progress bar.
    fn draw_view(&self, d: &mut Painter, race: &Race, you: &Player, options: Options) {
        let vf = self.view_flags();
        let v = &self.view;
        let counts = Hud::meter_counts(d.rec(4));
        // The finish display (`hud_draw_finished`, `0x21F6A8`).
        if vf & flags::FINISH != 0 && (v.finish == 1 || v.finish == 2) {
            self.draw_finished(d, you);
        }
        // The HUD option at none (2, `0x1EC9A4`): the view's trick messages
        // and everything after them up to the big message skipped, and the
        // clock and the mail icon (`0x1ECC68`, `0x1EFB20`, `0x1F0EF0`).
        if self.option == 2 {
            return;
        }
        // The pop of message 0x18 (points awarded): the meters' width, the
        // score's size and colour.
        let popping = self.feed.get(id::POP).map(Slot::progress);
        let mut m = Messages { pop: popping.map_or(1.0, |p| wobble(p, WOBBLE)), popping: popping.is_some(), lit: 0, milestone: None, recover: -1.0, fill: 0.0, recovered: false };
        // Each slot in turn, by its id (the jump table `0x46E8B0`).
        for s in self.feed.slots.iter().flatten() {
            self.draw_message(d, s, &mut m, vf, counts);
        }
        // A milestone's word (one view), and the recover bar while down or
        // just recovered.
        if let Some(word) = m.milestone
            && vf & flags::PANELS != 0
        {
            d.text(FontId::Fe, 0, word.as_bytes(), None);
        }
        if m.recover >= 0.0 {
            let s = if m.recover < BAR_POP[0] { wobble(m.recover * BAR_POP[1], BAR_POP[2]) } else { 1.0 };
            let alpha = if BAR_FADE[2] < m.recover {
                0.0
            } else if BAR_FADE[0] < m.recover {
                1.0 - (m.recover - BAR_FADE[0]) * BAR_FADE[1]
            } else {
                1.0
            };
            d.recover_bar(m.fill, alpha, [s, s]);
            // Its hint, at record 55 as the record has it.
            if !m.recovered && vf & flags::HINTS != 0 {
                d.glyph_text(55, RECOVER_HINT);
            }
        }
        if vf & flags::METER != 0 {
            self.draw_meter_frame(d, counts, m.pop, m.lit);
        }
        // The Uber hint (`hud_draw`, `0x1F0228`) at record 73, after the
        // meter's dim letters (it takes the layer the last draw left).
        if vf & (flags::HINTS | flags::UBER_HINT) == flags::HINTS | flags::UBER_HINT {
            d.glyph_text(73, UBER_HINTS[self.uber_hint]);
        }
        if vf & flags::POSITION != 0 && v.last_place >= 0 {
            self.draw_position(d, race, you);
        }
        if vf & flags::SPEED != 0 {
            draw_speed(d, you, options);
        }
        if vf & flags::SWITCH != 0 {
            let rc = *d.rec(79);
            let size = place::size(&rc, d.a.textures.texture("switch").map(|_| [1.0, 1.0]));
            let p = d.at(place::pos(&rc), size, rc.scale, rc.align, d.view);
            let mut c = rc.argb;
            if !you.switch {
                c[0] *= SWITCH_DIM;
            }
            d.set_layer(i32::from(rc.layer));
            d.quad("switch", p, size, rc.scale, c);
        }
        // The progress bar (`0x1F03B4`–`0x1F042C`, before the collectibles
        // and the challenge's texts): with one view `0x20EDE8`, with two `0x20FB88`
        // (its third argument the view isn't the first).
        if self.progress_drawn() {
            if d.base == 0 {
                self.draw_progress(d, race, self.you.min(race.racers.len().saturating_sub(1)));
            } else {
                self.draw_progress_split(d, race, usize::from(d.view != 0));
            }
        }
        // The collectibles count (`0x1F0444`, flag 0x80).
        if vf & flags::COUNT != 0
            && let Some(count) = race.collectibles
        {
            let p = self.feed.get(id::COLLECT).map_or(1.0, Slot::progress);
            draw_collectibles(d, p, count);
        }
        // A Big Challenge's (`0x1F044C`, with any of 0x400000 and
        // 0x400–0x2000): its icon, then its texts down layouts 48–50 and
        // the trick it asks for.
        if vf & 0x40_3C00 != 0
            && let Some(c) = &self.challenge
        {
            self.draw_challenge(d, c, vf);
        }
    }

    /// The progress bar with two views (`0x20FB88(widget, rider, second)`;
    /// read 2026-10-11). Each view's widget is laid out from record 52 of
    /// the split table (132), the second's mirrored (`hud_setup`, `0x1E9FC0`:
    /// `hud_place` with the view), the rectangle and its height × 0.0001
    /// kept (`+0x20`–`+0x30`). A bare line at the rectangle's inner edge
    /// (the first view's right, the second's left), `radarline` 2.7497661
    /// px each side (`0x49D5B0`), its texture upside down, top to bottom,
    /// layer 9; the window 50 m behind the view's rider to 50 m ahead
    /// (`0x49D5B4`, `0x49D5B8`), no percent and no arrows. Each rider in
    /// it (ends included) a half marker against the line on the view's
    /// side (`radar2P ply`, `encpu`, `enply`: the view's rider layer 12,
    /// another human 13, a CPU 14), its texture turned across for the
    /// first view, drawn only when wholly inside the line's ends and faded
    /// over the last 60 px at each (1 − the overlap × 0.016666668,
    /// `0x49D5BC`). The checkpoints likewise (layer 11), half of their
    /// texture each side of its middle, kind 1 hidden with No Checkpoints
    /// under a time limit. (The sides are eased as with one view, but not
    /// drawn.)
    fn draw_progress_split(&self, d: &mut Painter, race: &Race, view: usize) {
        let p = &self.progress;
        let Some(radar) = &p.radar else { return };
        let rc = *d.rec(52);
        let size = place::size(&rc, None);
        let size = [size[0] * rc.scale[0], size[1] * rc.scale[1]];
        let [rx, top] = d.at(place::pos(&rc), size, [1.0, 1.0], rc.align, d.view);
        let [rw, rh] = size;
        let bottom = top + rh;
        let scale = rh * SPLIT_PER_CM;
        let x = if view == 0 { rx + rw } else { rx };
        let lo = p.riders[view].done - BEHIND;
        let hi = lo + SPAN;
        d.set_layer(9);
        d.sprite(LINE, [x - SPLIT_LINE_HALF, top], [SPLIT_LINE_HALF * 2.0, rh], |uv| [uv[0], uv[3], uv[2], uv[1]], OPAQUE);
        // The fade over the last 60 px at either end.
        let fade = |y0: f32, y1: f32| -> f32 {
            let a = if y0 < top + 60.0 {
                1.0 - (top + 60.0 - y0) * SPLIT_FADE
            } else if bottom - 60.0 < y1 {
                1.0 - (y1 - (bottom - 60.0)) * SPLIT_FADE
            } else {
                1.0
            };
            a.max(0.0)
        };
        let count = race.racers.len().min(crate::progress::RIDERS);
        for (k, t) in p.riders[..count].iter().enumerate() {
            if !(lo <= t.done && t.done <= hi) {
                continue;
            }
            let y = bottom - (t.done - lo) * scale;
            let (marker, layer) = match (k == view, race.racers[k].human) {
                (true, _) => (3, 12),
                (false, true) => (5, 13),
                (false, false) => (4, 14),
            };
            let (name, [w, h]) = CHECKPOINTS[marker];
            let (y0, y1) = (y - h * 0.5, y + h * 0.5);
            if !(top < y0 && y1 < bottom) {
                continue;
            }
            let a = fade(y0, y1);
            let x0 = if view == 0 { x - w } else { x };
            d.set_layer(layer);
            d.sprite(name, [x0, y0], [w, h], |uv| if view == 0 { [uv[2], uv[1], uv[0], uv[3]] } else { uv }, [1.0, 1.0, 1.0, a]);
        }
        d.set_layer(11);
        for &(kind, at) in &radar.checkpoints {
            if !(lo <= at && at <= hi) {
                continue;
            }
            let Some(&(name, [w, h])) = usize::try_from(kind).ok().and_then(|k| CHECKPOINTS.get(k)) else { continue };
            let y = bottom - (at - lo) * scale;
            let (y0, y1) = (y - h * 0.5, y + h * 0.5);
            if y0 <= top || bottom <= y1 {
                continue;
            }
            let a = fade(y0, y1);
            let half = w * 0.5;
            let x0 = if view == 0 { x - half } else { x };
            d.sprite(name, [x0, y0], [half, h], |uv| {
                let mid = (uv[0] + uv[2]) * 0.5;
                if view == 0 { [uv[0], uv[1], mid, uv[3]] } else { [mid, uv[1], uv[2], uv[3]] }
            }, [1.0, 1.0, 1.0, a]);
        }
    }

    /// A trick message's handler in `hud_draw` (the jump table `0x46E8B0`
    /// by the slot's id; p its progress; `docs/code/ui.md`, *Trick messages
    /// drawn*).
    fn draw_message(&self, d: &mut Painter, s: &Slot, m: &mut Messages, vf: u32, counts: (f32, i32)) {
        let v = &self.view;
        let a = d.a;
        let p = s.progress();
        let text = s.text.as_bytes();
        let panels = vf & flags::PANELS != 0;
        let hud = FontId::Hud;
        match s.id {
            id::NAME if vf & flags::NAMES != 0 => d.wrapped(29, text),
            // The jump's points so far and their stars, pulsing when the
            // count changes.
            id::POINTS if panels => {
                let k = if v.stars_pulse >= 0.0 { wobble(v.stars_pulse, WOBBLE) } else { 1.0 };
                d.text(hud, 18, text, None);
                d.stars(1.0, s.value, None, [k, k]);
            }
            // "+%s" and the style bonus icon, popping green.
            id::BONUS if panels => {
                let (k, colour) = if p < 1.0 { (wobble(p, WOBBLE), Some(POP_PALE)) } else { (1.0, None) };
                d.text_ex(hud, 14, format!("+{}", s.text).as_bytes(), [k, k], [0.0, 0.0], colour, None);
                let rc = *d.rec(15);
                let size = place::size(&rc, Some([1.0, 1.0]));
                let size = [size[0] * rc.scale[0] * k, size[1] * rc.scale[1] * k];
                let at = d.at(place::pos(&rc), size, [1.0, 1.0], rc.align, d.view);
                d.set_layer(i32::from(rc.layer));
                d.quad("stylebonus", at, size, [1.0, 1.0], colour.unwrap_or(rc.argb));
            }
            id::COMBO if panels => self.draw_combo(d, s, p),
            // "X%s", popping green.
            id::MULTIPLIER if panels => {
                let text = format!("X{}", s.text);
                if p < 1.0 {
                    let k = wobble(p, WOBBLE_MULTIPLIER);
                    d.text_ex(hud, 28, text.as_bytes(), [k, k], [0.0, 0.0], Some(POP_MULTIPLIER), None);
                } else {
                    d.text(hud, 28, text.as_bytes(), None);
                }
            }
            id::STEM if vf & flags::METER != 0 => {
                let c = if v.level_pulse >= 0.0 { WHITE } else { d.rec(7).argb };
                d.stack_meter(p, [m.pop, 1.0], 7, 4, counts, c);
            }
            id::COIL if vf & flags::METER != 0 => {
                d.stack_meter(p, [m.pop, 1.0], 6, 2, counts, if v.level_pulse >= 0.0 { WHITE } else { coil_colour(p) });
            }
            // The score, larger and green while points pop.
            id::SCORE if vf & (flags::SCORE | flags::SCORE_CHALLENGE) != 0 => {
                // A challenge's score (0x400: the script manager's `+0x08`)
                // in place of the run's.
                let challenge = self.challenge.as_ref().and_then(|c| c.score).filter(|_| vf & flags::SCORE_CHALLENGE != 0);
                let text = challenge.map_or(s.points, |c| c.0).to_string();
                if m.popping {
                    d.text_ex(hud, 17, text.as_bytes(), [m.pop, m.pop], [0.0, 0.0], Some(POP_GREEN), None);
                } else {
                    d.text(hud, 17, text.as_bytes(), None);
                }
                if vf & flags::RECORDS != 0 {
                    self.draw_board(d);
                }
                // "GOAL: %d" of the mode object's `+0x7C` at layout 23
                // (`0x1ED4F4`): popping by w(`+0x78`, 0.2) while its pop
                // runs, green (`0x4C8108`) once met (`+0x74`), else in its
                // record's colour.
                if vf & flags::GOAL != 0 {
                    let text = format!("GOAL: {}", self.goal.unwrap_or(0));
                    let k = if v.goal_pop > 0.0 { wobble(v.goal_pop, WOBBLE) } else { 1.0 };
                    d.text_ex(hud, 23, text.as_bytes(), [k, k], [0.0, 0.0], v.goal_met.then_some(GOAL_MET), None);
                }
            }
            // A checkpoint (0x29, `tmbo` at layout 65) or a time
            // challenge's split (0x2A, `ckpt` at layout 64), with the clock
            // and no big message (`0x1ED9D8`).
            id::CHECKPOINT | id::SPLIT_TIME if vf & flags::CLOCK != 0 && self.big == BIG_NONE => self.draw_split(d, s, p),
            // A points challenge's split (0x2B, `ckpt` at layout 64), with
            // the score and no big message (`0x1EDCB4`).
            id::SPLIT_POINTS if vf & flags::SCORE != 0 && self.big == BIG_NONE => self.draw_split(d, s, p),
            // The letters lit up to the level, each as the gauge reaches it,
            // the newest popping in a layer up.
            id::LEVEL if vf & flags::METER != 0 && s.value != 0 => {
                d.shadow[hud as usize] = [0.0, 0.0];
                let mut from = 0.0f32;
                let mut to = PIP_SHARE;
                if p >= from {
                    loop {
                        let mut scale = [1.0f32, 1.0];
                        let mut up = 0;
                        if p < to && from <= p {
                            let k = (to - p) * PIP_POP + 1.0;
                            scale = [k, k];
                            up = 2;
                        }
                        d.pip(m.lit, Pip::Lit, up, scale, scale, v.level_pulse, v.level_colour);
                        m.lit += 1;
                        if m.lit as i32 >= s.value {
                            break;
                        }
                        from = to;
                        to = from + PIP_SHARE;
                        if p < from {
                            break;
                        }
                    }
                }
                d.shadow[hud as usize] = SHADOW;
            }
            // The letters the Ubers would add, after the level's: dim, their
            // frames turning with the pulse (`0x1EF6F0`–`0x1EF7E8`: the box
            // scale's x × (pulse − 0.5) × 2, kind 1).
            id::LETTERS if vf & flags::METER != 0 && v.letters_pulse >= 0.0 => {
                d.shadow[hud as usize] = [0.0, 0.0];
                let frame = [(v.letters_pulse - 0.5) * 2.0, 1.0];
                let to = (m.lit + s.value.max(0) as usize).min(LETTERS.len());
                for i in m.lit..to {
                    d.pip(i, Pip::Uber, 0, [1.0, 1.0], frame, v.level_pulse, v.level_colour);
                }
                m.lit = to;
                d.shadow[hud as usize] = SHADOW;
            }
            // Down: the recover bar's fill (drawn after the slots).
            id::RECOVER => {
                if m.recover < 0.0 {
                    (m.fill, m.recover) = (p, 0.0);
                }
            }
            id::MODIFIER if panels => d.text(FontId::Fe, 70, text, None),
            id::BIG_AIR..=id::LONG_GRAB => m.milestone = Some(MILESTONES[usize::from(s.id - id::BIG_AIR)]),
            id::RECOVERED => {
                d.text(FontId::Fe, 53, b"RECOVERED!", None);
                (m.recover, m.fill, m.recovered) = (p, 1.0, true);
            }
            // A landing's points flying to the score, with their stars:
            // popping first, green (red for a repeat).
            id::LANDED | id::LANDED_REPEAT if panels && vf & flags::FREE_RIDE_MONEY == 0 => {
                d.shadow[hud as usize] = [0.0, 0.0];
                let r = if s.id == id::LANDED_REPEAT { 22 } else { 21 };
                let (b, k) = if LANDED_POP[0] <= p {
                    (d.text_between(p, hud, r, 17, text, [1.0, 1.0], None), 1.0)
                } else {
                    let k = wobble(p * LANDED_POP[1], WOBBLE);
                    let colour = if s.id == id::LANDED_REPEAT { POP_RED } else { POP_GREEN };
                    (d.text_between(p, hud, r, 17, text, [k, k], Some(colour)), k)
                };
                let alpha = if 1.0 < p {
                    0.0
                } else if 0.0 < p {
                    1.0 - p
                } else {
                    1.0
                };
                d.stars(alpha, s.value, Some([b[0] + b[2] * 0.5, b[1] + b[3] * 0.5]), [k, k]);
                d.shadow[hud as usize] = SHADOW;
            }
            // The banked points falling away to the bottom (record 20) as
            // they come apart.
            id::BANKED | id::BANKED_COMBO | id::BANKED_BONUS if panels => {
                d.shadow[hud as usize] = [0.0, 0.0];
                let r = match s.id {
                    id::BANKED_COMBO => 13,
                    id::BANKED_BONUS => 14,
                    _ => 19,
                };
                let (from, to) = (*d.rec(r), *d.rec(20));
                let w = a.hudfont.measure(text, d.hud_scale, [0.0, 0.0], false)[2];
                let pa = d.at(place::pos(&from), [w, 0.0], [1.0, 1.0], from.align, d.view);
                let pb = d.at(place::pos(&to), [w, 0.0], [1.0, 1.0], to.align, d.view);
                let p2 = p * p;
                let at = [(pb[0] - pa[0]) * p2 + pa[0], (pb[1] - pa[1]) * p2 + pa[1]];
                let colour = std::array::from_fn(|i| (to.argb[i] - from.argb[i]) * p + from.argb[i]);
                let scale = [(to.scale[0] - from.scale[0]) * p + from.scale[0], (to.scale[1] - from.scale[1]) * p + from.scale[1]];
                d.set_layer(i32::from(from.layer));
                d.scatter(p, hud, at, text, scale, colour);
                d.hud_scale = scale;
                d.shadow[hud as usize] = SHADOW;
            }
            // The combo's pot flying to the score, "%dX Combo" over it
            // fading by 0.6.
            // The combo's end (38, outside free ride's 0x200), or in free
            // ride the money it earned (48, `0x1EE6D8`: the same with
            // 0x200 and the pot as money, `fe_format_money`).
            id::COMBO_END | id::MONEY_COMBO if panels && (vf & flags::FREE_RIDE_MONEY != 0) == (s.id == id::MONEY_COMBO) => {
                d.shadow[hud as usize] = [0.0, 0.0];
                let (k, mut colour) = if p < COMBO_END_POP[0] { (wobble(p * COMBO_END_POP[1], WOBBLE), POP_PALE) } else { (1.0, d.rec(2).argb) };
                let money;
                let text = if s.id == id::MONEY_COMBO {
                    money = crate::charequip::money(s.points);
                    money.as_bytes()
                } else {
                    text
                };
                let b = d.text_between(p, hud, 2, 17, text, [k, k], Some(colour));
                if p < COMBO_END_POP[2] {
                    if COMBO_END_POP[0] < p {
                        colour[0] *= 1.0 - (p - COMBO_END_POP[0]) * COMBO_END_POP[1];
                    }
                    d.text_ex(hud, 2, format!("{}X Combo", s.value).as_bytes(), [k, k], [0.0, -b[3]], Some(colour), None);
                }
                d.shadow[hud as usize] = SHADOW;
            }
            // The icons `hud_update` picks one of.
            id::KNOCKDOWN if vf & flags::FINISH != 0 && v.finish == 6 => d.icon("knkd", 12),
            id::WRONG_WAY if vf & flags::FINISH != 0 && v.finish == 4 => d.icon("Off Limits", 78),
            id::NAMED_COMBO if vf & flags::FINISH != 0 && v.finish == 5 => d.icon("monster trick", 76),
            // A collectable's money (`0x1EF66C`): "Collect +%s" of its
            // points as money (`fe_format_money`, the race's English) in
            // `hudfont` at layout 1.
            id::COLLECT if vf & flags::FINISH != 0 && v.finish == 3 => {
                let t = format!("Collect +{}", crate::charequip::money(s.points));
                d.text(FontId::Hud, 1, t.as_bytes(), None);
            }
            // The character's money (25, `0x1EF898`, free ride's 0x100): as
            // money in `hudfont` at layout 56, popping green with the
            // points' pop as the score does.
            id::MONEY if vf & flags::MONEY != 0 => {
                let t = crate::charequip::money(s.points);
                if m.popping {
                    d.text_ex(hud, 56, t.as_bytes(), [m.pop, m.pop], [0.0, 0.0], Some(POP_GREEN), None);
                } else {
                    d.text(hud, 56, t.as_bytes(), None);
                }
            }
            // Money earned (46, 47, `0x1EF96C`, with 0x200): flying from
            // layout 18 to the money's 56 as a landing's points fly to the
            // score (popping green at first), without its stars.
            id::MONEY_POINTS | id::MONEY_SEQUENCE if panels && vf & flags::FREE_RIDE_MONEY != 0 => {
                d.shadow[hud as usize] = [0.0, 0.0];
                let t = crate::charequip::money(s.points);
                if LANDED_POP[0] <= p {
                    d.text_between(p, hud, 18, 56, t.as_bytes(), [1.0, 1.0], None);
                } else {
                    let k = wobble(p * LANDED_POP[1], WOBBLE);
                    d.text_between(p, hud, 18, 56, t.as_bytes(), [k, k], Some(POP_GREEN));
                }
                d.shadow[hud as usize] = SHADOW;
            }
            _ => {}
        }
    }

    /// Message 3, the combo under way (popping green as it's added to): with
    /// two tricks or more "%dX" large, right of the middle, its clock left of
    /// it; "+%s" and "Combo" above it from the middle (centred with one
    /// trick, its clock left of "Combo").
    /// Messages 0x29–0x2B (`0x1ED9D8`, `0x1EDCB4`): popping w(2p, 0.1)
    /// through their first half; the icon (`tmbo` for 0x29 at layout 65,
    /// `ckpt` at 64 for the splits: the textures `hud_setup` finds by the
    /// names at `0x4C82D8` + 0x1C and + 0x18) at its record, its size × the
    /// record's scale × the pop, in the record's colour and layer; under
    /// it, centred on its middle and from its bottom, at that scale ×
    /// 1.000125 (`0x49D3C8`): 0x29 and 0x2A the value as a signed time
    /// (`hud_draw_time`: "+" or "−", hours, minutes and seconds), white
    /// (`0x4C81E8`) for a checkpoint, a split's orange (`0x4C82C8`) when
    /// over it, green (`0x4C8288`) under; 0x2B "+%d" in green at or over
    /// the split, "%d" in orange under, `hudfont` centred
    /// (`font_draw_centred`).
    fn draw_split(&self, d: &mut Painter, s: &Slot, p: f32) {
        let k = if p < 0.5 { wobble(p + p, SPLIT_WOBBLE) } else { 1.0 };
        let (r, texture) = if s.id == id::CHECKPOINT { (65, "tmbo") } else { (64, "ckpt") };
        let rc = *d.rec(r);
        let scale = [rc.scale[0] * k, rc.scale[1] * k];
        let size = place::size(&rc, Some([1.0, 1.0]));
        let at = d.at(place::pos(&rc), size, scale, rc.align, d.view);
        d.set_layer(i32::from(rc.layer));
        d.quad(texture, at, size, scale, rc.argb);
        let below = [at[0] + size[0] * scale[0] * 0.5, at[1] + size[1] * scale[1]];
        let text_scale = [scale[0] * SPLIT_TEXT_SCALE, scale[1] * SPLIT_TEXT_SCALE];
        let v = s.points;
        if s.id == id::SPLIT_POINTS {
            let (text, colour) = if v >= 0 { (format!("+{v}"), SPLIT_UNDER) } else { (v.to_string(), SPLIT_OVER) };
            let width = d.measure(FontId::Hud, text.as_bytes(), text_scale)[2];
            d.string(FontId::Hud, below[0] - width * 0.5, below[1], text.as_bytes(), text_scale, colour);
            d.hud_scale = [1.0, 1.0];
            return;
        }
        let colour = match (s.id, v < 0) {
            (id::CHECKPOINT, _) => WHITE,
            (_, true) => SPLIT_UNDER,
            _ => SPLIT_OVER,
        };
        let (a, time_flags) = if v < 0 { (v.wrapping_neg(), 2) } else { (v, 4) };
        let fields = [a / 3600, a % 3600 / 60, a % 3600 % 60, 0];
        d.time_at(below, text_scale, [0, -1], 0, fields, time_flags, colour);
    }

    /// A Big Challenge's part of the draw (`0x1F044C`): with 0x400000 its
    /// icon (`0x21FD80`); then from layout 48 on, a line each: with 0x400
    /// and a goal (native 98's second word, not negative) "Goal: %d"
    /// (`0x46E820`); with 0x800 "Count: %d / %d" (`0x46E830`); with 0x1000
    /// "Height: %d.%02dm" (`0x46E840`: the height × 0.01 m, its
    /// hundredths rounded); with 0x2000 the trick it asks for, wrapped at
    /// layout 51 in `hudfont`.
    fn draw_challenge(&self, d: &mut Painter, c: &crate::Challenge, vf: u32) {
        if vf & 0x40_0000 != 0 {
            draw_challenge_icon(d, c);
        }
        let hud = FontId::Hud;
        let mut r = 48;
        if vf & 0x400 != 0
            && let Some((_, goal)) = c.score.filter(|s| s.1 >= 0)
        {
            d.text(hud, r, format!("Goal: {goal}").as_bytes(), None);
            r += 1;
        }
        if vf & 0x800 != 0
            && let Some((n, of)) = c.count
        {
            d.text(hud, r, format!("Count: {n} / {of}").as_bytes(), None);
            r += 1;
        }
        if vf & 0x1000 != 0 {
            let m = c.height.unwrap_or(0.0) * HEIGHT_METRES;
            let whole = m as i32;
            let cm = ((m - whole as f32) * 100.0 + 0.5) as i32;
            d.text(hud, r, format!("Height: {whole}.{cm:02}m").as_bytes(), None);
        }
        if vf & 0x2000 != 0
            && let Some(t) = &c.trick
        {
            d.wrapped_in(hud, 51, t.as_bytes());
        }
    }

    fn draw_combo(&self, d: &mut Painter, s: &Slot, p: f32) {
        let hud = FontId::Hud;
        let rc = *d.rec(13);
        let (k, colour) = if p < 1.0 { (wobble(p, WOBBLE), Some(POP_PALE)) } else { (1.0, None) };
        let clock = |d: &mut Painter, gap: f32, size: f32| {
            let pos = place::pos(&rc);
            let at = d.at([pos[0] + gap, pos[1]], [size, size], [1.0, 1.0], [1, 0], d.view);
            d.set_layer(i32::from(rc.layer));
            d.quad("cc_bg", at, [size, size], [1.0, 1.0], rc.argb);
            d.set_layer(i32::from(rc.layer) + 1);
            if let Some(name) = usize::try_from(s.quarter).ok().and_then(|q| QUARTERS.get(q)) {
                d.quad(name, at, [size, size], [1.0, 1.0], rc.argb);
            }
        };
        let align = if s.value >= 2 {
            let scale = [k * COMBO_COUNT_SCALE[0], k * COMBO_COUNT_SCALE[1]];
            let b = d.text_ex(hud, 13, format!("{}X", s.value).as_bytes(), scale, [0.0, -1.0], colour, Some([1, 0]));
            clock(d, COMBO_CLOCK_GAP[0] - b[2], b[3]);
            [-1, -1]
        } else {
            [0, -1]
        };
        let b = d.text_ex(hud, 13, format!("+{}", s.text).as_bytes(), [k, k], [0.0, 0.0], colour, Some(align));
        let b = d.text_ex(hud, 13, b"Combo", [k, k], [0.0, -b[3]], colour, Some(align));
        if s.value == 1 {
            clock(d, COMBO_CLOCK_GAP[1] - b[2] * 0.5, b[3] * COMBO_CLOCK_SIZE);
        }
    }

    /// `hud_draw_finished` (`0x21F6A8`): `fini` and the finish time under it,
    /// or `timeup`.
    fn draw_finished(&self, d: &mut Painter, you: &Player) {
        let time_up = self.view.finish == 2;
        let (r, name) = if time_up { (27, "timeup") } else { (66, "fini") };
        let rc = *d.rec(r);
        let size = place::size(&rc, Some([1.0, 1.0]));
        let size = [size[0] * rc.scale[0], size[1] * rc.scale[1]];
        let p = d.at(place::pos(&rc), size, [1.0, 1.0], rc.align, d.view);
        d.set_layer(i32::from(rc.layer));
        d.quad(name, p, size, [1.0, 1.0], rc.argb);
        if time_up {
            return;
        }
        // A race's (kinds 0 and 5) time, else the slot's score and the
        // view's bonus ("%d").
        let text = match &you.points {
            Some(pts) => pts.results.get(pts.slot).copied().unwrap_or(0).wrapping_add(pts.bonus).to_string(),
            None => {
                let t = (you.finished.unwrap_or(0) as f32 * 0.016666668) as i32;
                format!("{:02}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 3600 % 60)
            }
        };
        let scale = [rc.scale[0] * FINISH_SCALE, rc.scale[1] * FINISH_SCALE];
        let w = d.measure(FontId::Hud, text.as_bytes(), scale)[2];
        d.string(FontId::Hud, p[0] + size[0] * 0.5 - w * 0.5, p[1] + size[1], text.as_bytes(), scale, FINISH_TIME);
    }

    /// The records board (flag 0x10, in the score's message, after the
    /// score): at layout 23's place, scale, colour and layer, the rows a line
    /// apart (the font's line height × the scale); first every row's score
    /// right-aligned in the column (each measured, set back by the widest's
    /// width less its own, as `hud_update` keeps them at `+0x3F0`); then
    /// down the left a record's row its place, "1" to "3", and its suffix at
    /// half scale, the player's the first three letters of its character's
    /// name over a box from the left to the column's right edge, a line
    /// high.
    fn draw_board(&self, d: &mut Painter) {
        let rc = *d.rec(23);
        let pos = place::pos(&rc);
        d.anchor_on(pos[0], 0);
        let scale = rc.scale;
        let hud = FontId::Hud;
        let line = d.font(hud).line as f32 * scale[1];
        let column = pos[0] + scale[0] * BOARD_COLUMN;
        let widths: Vec<f32> = self.board.iter().map(|r| d.measure(hud, r.text.as_bytes(), scale)[2]).collect();
        let widest = widths.iter().fold(0.0f32, |m, &w| if m < w { w } else { m });
        d.set_layer(i32::from(rc.layer));
        let mut y = pos[1];
        for (r, w) in self.board.iter().zip(&widths) {
            d.string(hud, column + (widest - w), y, r.text.as_bytes(), scale, rc.argb);
            y += line;
        }
        let half = [scale[0] * 0.5, scale[1] * 0.5];
        let mut y = pos[1];
        for (k, r) in self.board.iter().enumerate() {
            d.set_layer(i32::from(rc.layer));
            if r.player {
                d.string(hud, pos[0], y, self.board_name.as_bytes(), scale, rc.argb);
                d.set_layer(i32::from(rc.layer) - 1);
                d.solid([pos[0], y], [column - pos[0] + widest, line], rgba(BOARD_BOX));
            } else {
                let digit = [b'1' + k as u8];
                d.string(hud, pos[0], y, &digit, scale, rc.argb);
                let w = d.measure(hud, &digit, scale)[2];
                d.string(hud, pos[0] + 1.0 + w, y + BOARD_SUFFIX_DOWN, BOARD_SUFFIXES[k], half, rc.argb);
            }
            y += line;
        }
    }

    /// The coil section (flag 0x200000): the sphere, the empty coil and the
    /// stem's background, glowing while the trick level runs; then the
    /// letters not lit.
    fn draw_meter_frame(&self, d: &mut Painter, counts: (f32, i32), pop: f32, lit: usize) {
        let v = &self.view;
        let running = v.level_pulse >= 0.0;
        let panel_layer = i32::from(d.rec(5).layer) - 1;
        let rc = *d.rec(3);
        let mut size = place::size(&rc, Some([1.0, 1.0]));
        let colour = if running {
            size[0] *= if v.level_pulse < 1.0 { v.level_pulse } else { 2.0 - v.level_pulse };
            v.level_colour
        } else {
            rc.argb
        };
        let p = d.at(place::pos(&rc), size, [1.0, 1.0], rc.align, d.view);
        d.set_layer(i32::from(rc.layer));
        d.quad("Sphere", p, size, [1.0, 1.0], colour);
        if running {
            d.set_layer(panel_layer);
            let pos = [p[0] - SPHERE_MARGIN[0], p[1] - SPHERE_MARGIN[0]];
            let sz = [size[0] + SPHERE_MARGIN[1], size[1] + SPHERE_MARGIN[1]];
            d.panel(v.level_pulse, [1.0, 1.0], PANEL_ALPHA, v.level_colour, pos, sz);
        }
        let c = if running { v.level_colour } else { d.rec(4).argb };
        let b = d.stack_meter(1.0, [pop, 1.0], 4, 0, counts, c);
        if running {
            d.set_layer(panel_layer);
            d.panel(v.level_pulse, COIL_PANEL, PANEL_ALPHA, v.level_colour, [b[0], b[1]], [b[2], b[3]]);
        }
        let (c, set) = if running { (v.level_colour, 3) } else { (d.rec(5).argb, 1) };
        let b = d.stack_meter(1.0, [pop, 1.0], 5, set, counts, c);
        if running {
            d.set_layer(panel_layer);
            d.panel(v.level_pulse, STEM_PANEL, PANEL_ALPHA, v.level_colour, [b[0], b[1]], [b[2], b[3]]);
        }
        d.shadow[FontId::Hud as usize] = [0.0, 0.0];
        for i in lit..9 {
            d.pip(i, Pip::Dim, 0, [1.0, 1.0], [1.0, 1.0], v.level_pulse, v.level_colour);
        }
        d.shadow[FontId::Hud as usize] = SHADOW;
    }

    /// The progress bar (`0x20EDE8`, after its easing, `Progress::ease`): the
    /// percent done, an arrow at the end for each rider out of the window,
    /// the line (shorter where the window runs past the start or the
    /// finish) with the share done filled red from its bottom, a marker for
    /// each rider by its distance and its side of the line, the checkpoints.
    fn draw_progress(&self, d: &mut Painter, race: &Race, you: usize) {
        let p = &self.progress;
        let Some(radar) = &p.radar else { return };
        let w = crate::progress::Widget::new(d.rec(52), &d.a.fefont, OFF.1[1]);
        d.anchor_on(f32::from(d.rec(52).x), 0);
        let count = race.racers.len().min(crate::progress::RIDERS);
        let done = p.riders[you].done;
        let lo = done - BEHIND;
        let share = done / radar.length;
        let hi = lo + SPAN;
        // "%d%%" in `fefont`, centred.
        let text = format!("{}%", (share * 100.0 + 0.5) as i32);
        let scale = [crate::progress::TEXT_SCALE; 2];
        d.set_layer(10);
        let width = d.measure(FontId::Fe, text.as_bytes(), scale)[2];
        d.string(FontId::Fe, w.text[0] - width * 0.5, w.text[1], text.as_bytes(), scale, WHITE);
        // Riders out of the window: the arrow at the top pointing up, or at
        // the bottom upside down.
        let (name, [aw, ah]) = OFF;
        for t in &p.riders[..count] {
            if t.done < lo || hi < t.done {
                let ahead = hi < t.done;
                let x = w.x - t.eased * SIDE_PX;
                let (x0, x1) = (x - aw * 0.5, x + aw * 0.5);
                d.sprite(name, [x0, if ahead { w.ahead } else { w.behind }], [x1 - x0, ah], |uv| if ahead { uv } else { [uv[0], uv[3], uv[2], uv[1]] }, OPAQUE);
            }
        }
        // The line, its texture upside down, and the fill.
        let (mut top, mut bottom) = (w.top, w.bottom);
        if radar.length < hi {
            top += (hi - radar.length) * w.scale;
        }
        if lo < 0.0 {
            bottom += lo * w.scale;
        }
        d.set_layer(9);
        let (x0, x1) = (w.x - LINE_HALF, w.x + LINE_HALF);
        d.sprite(LINE, [x0, top], [x1 - x0, bottom - top], |uv| [uv[0], uv[3], uv[2], uv[1]], OPAQUE);
        let fill = bottom + (top - bottom) * share;
        d.set_layer(10);
        let (x0, x1) = (w.x - FILL_HALF, w.x + FILL_HALF);
        d.solid([x0, fill], [x1 - x0, bottom - fill], FILL);
        // The markers: the view's rider at the middle; the others by their
        // distance and their eased side, over it.
        let (from, to) = (lo - MARGIN / w.scale, hi + MARGIN / w.scale);
        for (k, t) in p.riders[..count].iter().enumerate() {
            if t.done < from || to < t.done {
                continue;
            }
            let y = w.bottom - (t.done - lo) * w.scale;
            let (marker, x, layer) = match (k == you, race.racers[k].human) {
                (true, _) => (0, w.x, 12),
                (false, false) => (1, w.x - t.eased * SIDE_PX, 14),
                (false, true) => (2, w.x - t.eased * SIDE_PX, 13),
            };
            d.set_layer(layer);
            clipped(d, MARKERS[marker].0, x, y, MARKERS[marker].1, w.top, w.bottom);
        }
        // The checkpoints (kind 1 is hidden with bit 9 of `0x5302D0` and a
        // time limit, which a race hasn't).
        d.set_layer(11);
        for &(kind, at) in &radar.checkpoints {
            if at < from || to < at {
                continue;
            }
            let Some(&(name, size)) = usize::try_from(kind).ok().and_then(|k| CHECKPOINTS.get(k)) else { continue };
            let y = w.bottom - (at - lo) * w.scale;
            clipped(d, name, w.x, y, size, w.top, w.bottom);
        }
    }

    /// The race position (`0x21E1F8`): the place's digit and suffix in its
    /// colour (gold first, else blue), "/" and the rider count; a new place
    /// flashes in (first pops), and first place glows.
    fn draw_position(&self, d: &mut Painter, race: &Race, you: &Player) {
        let v = &self.view;
        let a = d.a;
        let place_i = you.place.min(5);
        let mut colour = d.rec(160 + place_i).argb;
        let mut pop = 1.0;
        if v.flash >= 0.0 {
            if place_i == 0 {
                let k = (v.flash * POP[0] * POP[1]) as i32 & 0x1FF;
                pop = sine_table(k as usize) * POP[2] * (1.0 - v.flash * v.flash) + 1.0;
            } else {
                colour[0] *= v.flash * 0.5 + 0.5;
            }
        }
        let r24 = *d.rec(24);
        let scale = r24.scale;
        let digit = format!("nm{}w", place_i + 1);
        let own = a.textures.texture(&digit).map(|_| [1.0, 1.0]);
        let s = place::size(d.rec(166), None);
        let mut suffix = [s[0] * scale[0], s[1] * scale[1]];
        let n = place::size(d.rec(160 + place_i), own);
        let mut number = [n[0] * scale[0], n[1] * scale[1]];
        let mut total = [number[0] + suffix[0], number[1]];
        let mut p = d.at(place::pos(&r24), total, [1.0, 1.0], r24.align, d.view);
        p[0] += number[0];
        p[1] += suffix[1];
        d.set_layer(i32::from(r24.layer));
        let r167 = *d.rec(167);
        let slash = place::size(&r167, None);
        let slash = [slash[0] * scale[0], slash[1] * scale[1]];
        d.quad("slash", p, slash, [1.0, 1.0], r167.argb);
        p[0] += slash[0];
        let r168 = *d.rec(168);
        d.quad(&format!("nm{}w", race.riders.clamp(1, 6)), p, place::size(&r168, None), scale, r168.argb);
        if pop != 1.0 {
            number = [number[0] * pop, number[1] * pop];
            suffix = [suffix[0] * pop, suffix[1] * pop];
            total = [total[0] * pop, total[1] * pop];
        }
        let p = d.at(place::pos(&r24), total, [1.0, 1.0], r24.align, d.view);
        d.set_layer(i32::from(r24.layer));
        d.quad(&digit, p, number, [1.0, 1.0], colour);
        let after = [p[0] + number[0], p[1]];
        d.quad(SUFFIXES[place_i.min(3)], after, suffix, [1.0, 1.0], colour);
        if v.pulse >= 0.0 {
            d.set_layer(i32::from(r24.layer) - 1);
            d.panel(v.pulse, [PLACE_PANEL, PLACE_PANEL], [0.5, 1.0], colour, p, number);
            d.panel(v.pulse, [PLACE_PANEL, PLACE_PANEL], [0.5, 1.0], colour, after, suffix);
        }
    }
}

/// A marker or checkpoint of the progress bar centred on (x, y), cut (its
/// texture with it) to the bar's top and bottom (`0x20EDE8`).
fn clipped(d: &mut Painter, name: &str, x: f32, y: f32, size: [f32; 2], top: f32, bottom: f32) {
    let half = size[1] * 0.5;
    let (mut y0, mut y1) = (y - half, y + half);
    if !(y0 < bottom && top < y1) {
        return;
    }
    let Some(t) = d.a.textures.texture(name) else { return };
    let (mut v0, mut v1) = (t.uv[1], t.uv[3]);
    if y0 < top {
        v0 = v1 + (v0 - v1) * (y1 - top) / size[1];
        y0 = top;
    } else if bottom < y1 {
        v1 = v0 + (v1 - v0) * (bottom - y0) / size[1];
        y1 = bottom;
    }
    let (x0, x1) = (x - size[0] * 0.5, x + size[0] * 0.5);
    d.sprite(name, [x0, y0], [x1 - x0, y1 - y0], |uv| [uv[0], v0, uv[2], v1], OPAQUE);
}

/// The coil's colour by its fill (`hud_draw`'s message 6): yellow to 0.35,
/// to orange over 0.35–0.45, orange to 0.75, to red over 0.75–0.85.
fn coil_colour(p: f32) -> [f32; 4] {
    let [a, b, c] = COIL_COLOURS;
    let mix = |x: [f32; 4], y: [f32; 4], t: f32| -> [f32; 4] { std::array::from_fn(|i| x[i] + (y[i] - x[i]) * t) };
    if p <= COIL_STEPS[0] {
        a
    } else if p < COIL_STEPS[1] {
        mix(a, b, (p - COIL_STEPS[2] + COIL_STEPS[3]) * COIL_STEPS[7])
    } else if p <= COIL_STEPS[4] {
        b
    } else if p < COIL_STEPS[5] {
        mix(b, c, (p - COIL_STEPS[6] + COIL_STEPS[3]) * COIL_STEPS[7])
    } else {
        c
    }
}

/// The speedometer (`0x220108`, flag 0x8000): the unit at record 25, the
/// speed centred over it, larger for up to two digits.
fn draw_speed(d: &mut Painter, you: &Player, options: Options) {
    let rc = *d.rec(25);
    let scale = rc.scale;
    let (unit, speed): (&[u8], f32) = if options.kmh { (b"KM/H", you.speed * KMH) } else { (b"MPH", you.speed * KMH * MPH) };
    let b = d.measure(FontId::Hud, unit, scale);
    let p = d.at(place::pos(&rc), [b[2], b[3]], [1.0, 1.0], rc.align, d.view);
    d.string(FontId::Hud, p[0], p[1], unit, scale, rc.argb);
    let n = ((speed + 0.5) as i32).to_string();
    let k = if n.len() > 2 { SPEED_SCALE[1] } else { SPEED_SCALE[0] };
    let scale = [scale[0] * k, scale[1] * k];
    let x = p[0] + b[2] * 0.5;
    let y = p[1] - (d.a.hudfont.line as f32 * scale[1] * 0.5 + SPEED_LIFT);
    let w = d.measure(FontId::Hud, n.as_bytes(), scale)[2];
    d.string(FontId::Hud, x - w * 0.5, y, n.as_bytes(), scale, rc.argb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_sine_follows_the_sine() {
        for k in 0..640 {
            let x = k as f32 * 0.012271846;
            assert!((sine_table(k) - x.sin()).abs() < 2e-6, "{k}");
            assert!((game_sin(-x) + game_sin(x)).abs() < 1e-6);
        }
        assert_eq!(sine_table(128), 1.0);
    }

    #[test]
    fn the_meter_fits_eight_middles_in_242() {
        let r = Record { x: 582, y: 392, width: 50, height: 242, scale: [1.0, 1.0], argb: [1.0; 4], align: [0, 1], layer: 13 };
        let (scale, n) = Hud::meter_counts(&r);
        assert_eq!(n, 8);
        assert!((scale - 242.0 / 238.0).abs() < 1e-6);
    }

    /// The dump at `SSX3_EXTRACTED`, else at the repository's root
    /// (`AGENTS.md`), if it's there.
    fn assets() -> Option<Assets> {
        let root = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extracted"));
        root.join("SLES_516.97").is_file().then(|| Assets::load(&root).unwrap())
    }

    #[test]
    fn retail_progress_bar() {
        use crate::progress::Racer;
        use crate::{Phase, Player, Race};
        use ssx3_formats::world::radar::{Node, Radar};
        let Some(a) = assets() else { return };
        // A straight kilometre; you 30% down it, one rider 20 m ahead and
        // 30 m to the left, one 200 m ahead.
        let nodes = (0..=100).map(|i| Node { normal: [0.0, 1.0], point: [i as f32 * 1000.0, 0.0], along: i as f32 * 1000.0 }).collect();
        let mut h = Hud::default();
        h.progress.load(Radar { nodes, checkpoints: vec![(0, 0.0), (2, 100_000.0)], length: 100_000.0 });
        let racers = vec![Racer { to_finish: 70_000.0, pos: [30_000.0, 0.0], human: true }, Racer { to_finish: 68_000.0, pos: [32_000.0, 3000.0], human: false }, Racer { to_finish: 50_000.0, pos: [50_000.0, 0.0], human: false }];
        let race = Race { phase: Phase::Race, to_start: 0, elapsed: 600, riders: 3, over: false, paused: false, event_type: 0, limit: None, racers, goal: None, challenge: None, collectibles: None };
        let you = Player::default();
        h.update(&race, &you);
        h.update(&race, &you);
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        let with = |name: &str| {
            let t = a.textures.texture(name).unwrap();
            q.iter().filter(|q| q.source == Source::Overlay(t.image) && (q.uv[0] == t.uv[0] || q.uv[2] == t.uv[2])).cloned().collect::<Vec<_>>()
        };
        // The line from 122 down to the bottom arrow's top, upside down.
        let line = with(LINE);
        assert_eq!(line.len(), 1);
        assert_eq!(line[0].pos[1], 122.0);
        assert!(line[0].uv[1] > line[0].uv[3]);
        let w = crate::progress::Widget::new(&a.layout[52], &a.fefont, 12.0);
        assert!((line[0].pos[1] + line[0].size[1] - w.bottom).abs() < 1e-3);
        // You at the middle, the rider ahead above you and to the left; the
        // one beyond the window an arrow at the top.
        let you_q = with("radar1P ply");
        assert_eq!(you_q.len(), 1);
        assert!((you_q[0].pos[1] + you_q[0].size[1] * 0.5 - (w.bottom - 5000.0 * w.scale)).abs() < 1e-3);
        assert!((you_q[0].pos[0] + you_q[0].size[0] * 0.5 - 60.0).abs() < 1e-3);
        let cpu = with("radar1P encpu");
        assert_eq!(cpu.len(), 1);
        // Its side held to 20 m: 10 px left.
        assert!(cpu[0].pos[1] < you_q[0].pos[1] && (cpu[0].pos[0] + cpu[0].size[0] * 0.5 - 50.0).abs() < 1e-3);
        let arrow = with("offup");
        assert_eq!((arrow.len(), arrow[0].pos[1]), (1, 110.0));
        // The fill: 30% of the line, red.
        let fill: Vec<_> = q.iter().filter(|q| q.source == Source::Solid).collect();
        assert_eq!(fill.len(), 1);
        assert!((fill[0].size[1] - line[0].size[1] * 0.3).abs() < 1e-2);
        assert_eq!(fill[0].rgba, FILL);
    }

    /// A time challenge's split under the station's: `ckpt` at layout 64
    /// and "−" and the time below it, green; a points challenge's goal met:
    /// "GOAL: %d" green; its split over: "+%d".
    #[test]
    fn retail_challenge_splits_and_goal() {
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        let ckpt = a.textures.texture("ckpt").expect("ckpt");
        let mut h = Hud::default();
        let race = Race { phase: Phase::Race, to_start: 0, elapsed: 600, riders: 1, over: false, paused: false, event_type: 6, limit: Some(48_000), racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player::default();
        h.feed.message(id::SPLIT_TIME, 5.0, -8, 0);
        h.update(&race, &you);
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        let icon: Vec<_> = q.iter().filter(|q| q.source == Source::Overlay(ckpt.image) && q.uv == ckpt.uv).collect();
        assert_eq!(icon.len(), 1);
        let green = rgba([1.0, SPLIT_UNDER[1] * TEXT_RGB, SPLIT_UNDER[2] * TEXT_RGB, SPLIT_UNDER[3] * TEXT_RGB]);
        assert!(q.iter().any(|q| matches!(q.source, Source::Font(FontId::Hud)) && q.rgba == green && q.pos[1] >= icon[0].pos[1] + icon[0].size[1] - 1.0));
        // The points challenge.
        let mut h = Hud::default();
        let jam = Race { event_type: 9, goal: Some(130_000), limit: Some(43_200), ..race };
        let you = Player { score: 140_000, ..Default::default() };
        h.feed.hold(id::SCORE, 0.0, 140_000, 0);
        h.feed.message(id::SPLIT_POINTS, 5.0, 5_000, 0);
        h.update(&jam, &you);
        let q = h.draw(&a, &jam, &you, Options { kmh: true, anamorphic: false });
        let goal = rgba([1.0, GOAL_MET[1] * TEXT_RGB, GOAL_MET[2] * TEXT_RGB, GOAL_MET[3] * TEXT_RGB]);
        assert!(h.view.goal_met);
        assert!(q.iter().any(|q| matches!(q.source, Source::Font(FontId::Hud)) && q.rgba == goal));
        assert_eq!(q.iter().filter(|q| q.source == Source::Overlay(ckpt.image) && q.uv == ckpt.uv).count(), 1);
    }

    #[test]
    fn retail_textures_are_there() {
        let Some(a) = assets() else { return };
        let mut names: Vec<String> = ["go", "slash", "switch", "fini", "timeup", "Sphere", PIP_FRAME, "st_w", "nd_w", "rd_w", "th_w"].map(String::from).to_vec();
        names.extend((1..=6).map(|n| format!("nm{n}w")));
        for set in PIECES {
            names.extend(["Top", "Mid Stacker", "Bottom"].map(|p| format!("{set} {p}")));
        }
        for n in names {
            assert!(a.textures.texture(&n).is_some(), "{n}");
        }
        assert_eq!(Hud::meter_counts(&a.layout[4]).1, 8);
    }

    #[test]
    fn retail_countdown_and_race() {
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        let options = Options { kmh: true, anamorphic: false };
        let mut h = Hud::default();
        let you = Player { speed: 2000.0, ..Default::default() };
        // 2.5 s to go: the 3, centred under the top at 120, and the clock.
        let race = Race { phase: Phase::Countdown, to_start: 150, elapsed: 0, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        h.feed.tick(&crate::feed::Rider { meter: 0.5, ..Default::default() });
        h.update(&race, &you);
        let q = h.draw(&a, &race, &you, options);
        let digit = q.iter().find(|q| q.source == Source::Overlay(3) && q.pos[1] == 120.0).expect("the countdown's digit");
        assert!((digit.pos[0] + digit.size[0] * 0.5 - 320.0).abs() < 1e-3);
        let glyphs = q.iter().filter(|q| q.source == Source::Font(FontId::Hud)).count();
        // "00:00:00" and its shadow, the score's "0", "KM/H", "72", and nine letters.
        assert_eq!(glyphs, 16 + 2 + 8 + 4 + 9);
        // Racing in third: the place, its suffix, "/", "6".
        let race = Race { phase: Phase::Race, to_start: 0, elapsed: 600, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player { place: 2, ..you };
        h.update(&race, &you);
        let q = h.draw(&a, &race, &you, options);
        let top_left: Vec<_> = q.iter().filter(|q| q.pos[0] < 120.0 && q.pos[1] < 80.0).collect();
        assert_eq!(top_left.len(), 4, "{top_left:?}");
        for q in &q {
            assert!(q.pos[0] >= 0.0 && q.pos[0] + q.size[0] <= 640.0 && q.pos[1] >= 0.0 && q.pos[1] + q.size[1] <= 480.0, "{q:?}");
        }
    }

    /// The collectibles count: its icon and "found/total" at its right,
    /// green and larger while message 0x31 pops, the record's after.
    #[test]
    fn retail_collectibles_count() {
        let Some(a) = assets() else { return };
        assert!(a.textures.texture(COUNT_ICON).is_some());
        let mut d = Painter::new(&a);
        draw_collectibles(&mut d, 0.1, (2, 30));
        let icon = d.out.iter().find(|q| matches!(q.source, Source::Overlay(_))).expect("the icon").clone();
        let glyphs: Vec<_> = d.out.iter().filter(|q| q.source == Source::Font(FontId::Hud)).collect();
        // "2/30" and its shadow.
        assert_eq!(glyphs.len(), 8);
        assert!(glyphs.iter().all(|g| g.pos[0] >= icon.pos[0] + icon.size[0] - 1e-3));
        let mut e = Painter::new(&a);
        draw_collectibles(&mut e, 1.0, (2, 30));
        let still = e.out.iter().find(|q| matches!(q.source, Source::Overlay(_))).expect("the icon");
        assert!(icon.size[0] != still.size[0]);
    }

    #[test]
    fn retail_trick_level() {
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        let mut h = Hud::default();
        let race = Race { phase: Phase::Race, to_start: 0, elapsed: 600, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player { place: 0, ..Default::default() };
        let rider = crate::feed::Rider { meter: 1.0, level: 3, level_timer: 10.0, ..Default::default() };
        for _ in 0..120 {
            h.feed.tick(&rider);
            h.update(&race, &you);
        }
        assert!(h.view.level_pulse >= 0.0);
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        // Panels round the sphere (one piece), the coil (3 × 3), the stem (3
        // rows), the two lit letters (one each), first place's digit (3 rows)
        // and its suffix (3 columns).
        assert_eq!(q.iter().filter(|q| q.source == Source::Particle(PART)).count(), 1 + 9 + 3 + 2 + 3 + 3);
        // The two lit letters ("UB") in the records' blue, the rest dim.
        let lit = q.iter().filter(|q| q.source == Source::Font(FontId::Hud) && q.rgba[3] == 1.0 && q.rgba[2] > q.rgba[0] + 0.3).count();
        assert_eq!(lit, 2);
        // Their frames, still, at the frame records' full size.
        let frame = a.textures.texture(PIP_FRAME).unwrap();
        let frames: Vec<_> = q.iter().filter(|q| q.source == Source::Overlay(frame.image) && q.uv == frame.uv).collect();
        assert_eq!(frames.len(), 2);
        assert!(frames.iter().all(|f| (f.size[0] - place::size(&a.layout[31], None)[0]).abs() < 1e-3));
    }

    #[test]
    fn retail_uber_frames_turn_then_settle() {
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        let frame = *a.textures.texture(PIP_FRAME).unwrap();
        let race = Race { phase: Phase::Race, to_start: 0, elapsed: 600, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player { place: 0, ..Default::default() };
        let options = Options { kmh: true, anamorphic: false };
        let widths = |h: &Hud| -> Vec<f32> {
            let q = h.draw(&a, &race, &you, options);
            q.iter().filter(|q| matches!(q.source, Source::Overlay(i) if i == frame.image) && (q.uv == frame.uv || q.uv == [frame.uv[2], frame.uv[1], frame.uv[0], frame.uv[3]])).map(|q| q.size[0]).collect()
        };
        let full = place::size(&a.layout[31], None)[0];
        let mut h = Hud::default();
        // Level 1 and an Uber under way: one letter for it, its frame turning.
        let mut rider = crate::feed::Rider { meter: 0.5, level: 1, uber: true, ..Default::default() };
        let mut seen = Vec::new();
        for _ in 0..12 {
            h.feed.tick(&rider);
            h.update(&race, &you);
            seen.extend(widths(&h));
        }
        assert!(seen.iter().any(|w| *w < full * 0.5), "{seen:?}");
        // Landed: the level takes it, and the frame stands still.
        (rider.uber, rider.level) = (false, 2);
        for _ in 0..120 {
            h.feed.tick(&rider);
            h.update(&race, &you);
        }
        let w = widths(&h);
        assert_eq!(w.len(), 1);
        assert!((w[0] - full).abs() < 1e-3);
    }

    /// A replay playing back stops the draw where a cinematic does
    /// (`0x1EC9D0`): the clock and the rest not drawn.
    #[test]
    fn replay_stops_the_draw() {
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        let race = Race { phase: Phase::Race, to_start: 0, elapsed: 600, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player::default();
        let mut h = Hud { flags: flags::CLOCK | flags::SPEED, ..Default::default() };
        assert!(!h.draw(&a, &race, &you, Options::from_word(OPTIONS_START)).is_empty());
        h.replaying = true;
        assert!(h.draw(&a, &race, &you, Options::from_word(OPTIONS_START)).is_empty());
    }

    #[test]
    fn retail_song_box_and_skip_prompt() {
        use crate::song::Song;
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        for n in ["chyronleft", "chyron", "chyronright", "x NML"] {
            assert!(a.textures.texture(n).is_some(), "{n}");
        }
        let race = Race { phase: Phase::Countdown, to_start: 300, elapsed: 0, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player::default();
        // A cinematic: the HUD hidden, the box and the prompt still drawn.
        let mut h = Hud { hidden: true, skippable: true, skip_text: "Press @skip to skip".into(), ..Default::default() };
        h.song_started(Song { title: "Go".into(), artist: "Andy Hunter".into(), album: "Exodus".into() });
        for _ in 0..60 {
            h.update(&race, &you);
            h.update_song(&a, &race);
        }
        assert_eq!(h.song.lines.len(), 4);
        assert!(h.song.size[0] > 40.0 && h.song.size[1] > 28.0);
        let q = h.draw(&a, &race, &you, Options::from_word(OPTIONS_START));
        let chyron = a.textures.texture("chyron").unwrap();
        let box_ = q.iter().find(|q| q.source == Source::Overlay(chyron.image) && q.uv == chyron.uv).expect("the box");
        // All in after 0.4 s: 20 + 42 from the left, its bottom on 460.
        assert_eq!(box_.pos[0], 62.0);
        assert!((box_.pos[1] + box_.size[1] - 460.0).abs() < 1e-3);
        let cross = a.textures.texture("x NML").unwrap();
        assert!(q.iter().any(|q| q.source == Source::Overlay(cross.image) && q.uv == cross.uv && q.layer == 27));
        // After 8 s the box is gone with its flag.
        for _ in 0..480 {
            h.update(&race, &you);
            h.update_song(&a, &race);
        }
        assert_eq!(h.flags & flags::SONG, 0);
    }

    #[test]
    fn retail_trick_messages() {
        use crate::feed::{Air, Rider, State};
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        for n in ["knkd", "Off Limits", "monster trick", "ptstar", "cc_bg", "cc_25", "cc_50", "cc_75", "cc_100", "stylebonus", "Wipeout Bar Cap", "Wipeout Bar Mid", "square NML"] {
            assert!(a.textures.texture(n).is_some(), "{n}");
        }
        let race = Race { phase: Phase::Race, to_start: 0, elapsed: 600, riders: 6, over: false, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player { place: 3, ..Default::default() };
        let count = |q: &[Quad], name: &str| {
            let t = a.textures.texture(name).unwrap();
            q.iter().filter(|q| q.source == Source::Overlay(t.image) && q.uv == t.uv).count()
        };
        let on_screen = |q: &[Quad]| q.iter().all(|q| q.pos[0] >= -40.0 && q.pos[0] + q.size[0] <= 680.0 && q.pos[1] >= -40.0 && q.pos[1] + q.size[1] <= 520.0);
        // In the air: 4,200 points so far (three stars), STALLED!.
        let mut h = Hud::default();
        let air = Rider { points: 4200, bonus: 30, state: State::Air(Air { turning: true, dpad: true, modifier: Some((1, 1)) }), ..Default::default() };
        h.feed.tick(&air);
        h.update(&race, &you);
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        assert_eq!(count(&q, "ptstar"), 3);
        assert!(q.iter().any(|q| q.source == Source::Font(FontId::Fe)), "the modifier's word");
        assert!(on_screen(&q));
        // Landed, a combo of two under way: the points fly off, a repeat's
        // with one star; the combo's count, pot and clock; the pop.
        h.feed.clear(id::POINTS);
        h.feed.message(id::LANDED_REPEAT, 2.5, 1200, 1);
        h.feed.message(id::POP, 0.7, 1200, 0);
        h.feed.hold_keeping_points(id::COMBO, 0.0, 2);
        let landed = Rider { combo: (2, 1500, 1.5), ..Default::default() };
        for _ in 0..10 {
            h.feed.tick(&landed);
            h.update(&race, &you);
        }
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        assert_eq!(count(&q, "ptstar"), 1);
        assert_eq!((count(&q, "cc_bg"), count(&q, "cc_100")), (1, 0));
        assert!(on_screen(&q));
        // The combo ends: its pot banked, falling apart; down, the recover
        // bar, the trick names off; off the course, its icon.
        h.feed.message(id::BANKED_COMBO, 1.5, 1500, 0);
        h.feed.message(id::WRONG_WAY, 1.5, 0, 0);
        let down = Rider { state: State::Crash { recover: 0.5, getting_up: false }, ..Default::default() };
        for _ in 0..30 {
            h.feed.tick(&down);
            h.update(&race, &you);
        }
        assert_eq!(h.view.finish, 4);
        assert_eq!(h.view_flags() & flags::NAMES, 0);
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        let fill: Vec<_> = q.iter().filter(|q| q.source == Source::Solid).collect();
        assert_eq!(fill.len(), 1);
        // The bar's button and its hint's, "RECOVER = @square".
        assert_eq!(count(&q, "square NML"), 2);
        assert!(on_screen(&q));
    }

    #[test]
    fn retail_finish() {
        use crate::{Phase, Player, Race};
        let Some(a) = assets() else { return };
        let mut h = Hud::default();
        let race = Race { phase: Phase::EndRace, to_start: 0, elapsed: 7600, riders: 6, over: true, paused: false, event_type: 0, limit: None, racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let you = Player { finished: Some(125 * 60 + 30), ..Default::default() };
        h.update(&race, &you);
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        // `fini` at record 66 (213 × 41 centred on 320,190), "00:02:05" and
        // its shadow under it, nothing else.
        let fini = a.textures.texture("fini").unwrap();
        assert_eq!(q[0].source, Source::Overlay(fini.image));
        assert_eq!((q[0].pos, q[0].size), ([213.5, 169.5], [213.0, 41.0]));
        assert_eq!(q.len(), 1 + 16);
        assert!(q[1..].iter().all(|g| g.source == Source::Font(FontId::Hud) && g.pos[1] >= 210.0));
    }

    #[test]
    fn retail_points_finish_and_board() {
        use crate::{Phase, Player, Points, Race};
        let Some(a) = assets() else { return };
        let mut h = Hud::default();
        let race = Race { phase: Phase::EndRace, to_start: 0, elapsed: 3600, riders: 1, over: true, paused: false, event_type: 3, limit: Some(3600), racers: Vec::new(), goal: None, challenge: None, collectibles: None };
        let points = Points { score: 5000, bonus: 0, results: vec![12345, 9000, 4000], order: vec![0, 1, 2], slot: 0, name: "Zoe".into() };
        let you = Player { finished: Some(600), points: Some(points.clone()), ..Default::default() };
        h.update(&race, &you);
        // A points event's finish: `fini` and "12345" (five glyphs and their
        // shadows), not a time.
        let q = h.draw(&a, &race, &you, Options { kmh: true, anamorphic: false });
        assert_eq!(q.len(), 1 + 10);
        // The board: the player's row on a box a layer under the text.
        h.board = crate::records_board(&Points { score: 9500, ..points });
        h.board_name = "Zoe".into();
        assert!(h.board[1].player);
        let mut d = Painter::new(&a);
        h.draw_board(&mut d);
        let boxes: Vec<&Quad> = d.out.iter().filter(|q| q.source == Source::Solid).collect();
        let rc = rec(&a, 23);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].layer, i32::from(rc.layer) - 1);
        assert_eq!(boxes[0].rgba, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn the_options_start_in_kmh() {
        assert!(Options::from_word(OPTIONS_START).kmh);
        assert!(!Options::from_word(OPTIONS_START & !(1 << 19)).kmh);
    }

    #[test]
    fn the_coil_reddens_as_it_fills() {
        assert_eq!(coil_colour(0.2), COIL_COLOURS[0]);
        assert_eq!(coil_colour(0.6), COIL_COLOURS[1]);
        assert_eq!(coil_colour(1.0), COIL_COLOURS[2]);
        let half = coil_colour(0.4);
        assert!(half[2] < COIL_COLOURS[0][2] && half[2] > COIL_COLOURS[1][2]);
    }
}
