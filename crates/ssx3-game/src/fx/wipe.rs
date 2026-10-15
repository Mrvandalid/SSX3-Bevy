//! The iris wipe (`wipe_iris_draw` `0x2EBD88`; `docs/code/effects-2.md`,
//! *The wipes*): everything outside a circle closing on a centre covered in
//! the wipe's colour, on the 640 × 480 screen stretched over the window.
//!
//! The game draws two quads beside the circle and two 80-vertex strips over
//! 40 columns, from the top down to the circle and from the circle down to
//! the bottom; the columns' edges are straight between the column points, so
//! the cover is a polygon. [`iris`] makes the game's column points and the
//! UI material's shader fills what the quads and strips cover.

use bevy::asset::embedded_asset;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

pub struct WipePlugin;

impl Plugin for WipePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "wipe.wgsl");
        app.add_plugins(UiMaterialPlugin::<IrisMaterial>::default());
    }
}

/// The columns of the iris's strips.
pub const COLUMNS: usize = 40;

/// The iris's cover on the 640 × 480 screen: the side quads end at `left`
/// (cx − r) and start at `right` (cx + r), and column k is at x with the
/// top strip down to `top` and the bottom one from `bottom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iris {
    pub left: f32,
    pub right: f32,
    /// (x, top, bottom) per column, x from cx + r down to cx − r.
    pub columns: [[f32; 3]; COLUMNS],
}

/// The game's 512-entry sine table (`sine_table_fill` `0x392940`, at
/// `0x5049B8`): sin(k × 2π/512).
fn sine(k: usize) -> f32 {
    (k as f32 * 0.012_271_846).sin()
}

/// The iris at the transition's t (`wipe_iris_draw` `0x2EBD88`, read in
/// the disassembly): r = (1 − t) × 800; the angle steps by 0.08055366 from
/// 0 (40 columns, to π), into the sine table at (int)(angle × 81.48733) &
/// 0x1FF (the cosine 128 entries on); x = cx + r cos held to 0–640
/// (`min.s` only when 0 ≤ x, else 0), h = r sin, the strips' ends cy ∓ h
/// held to 0–480 alike.
pub fn iris(centre: [f32; 2], t: f32) -> Iris {
    let [cx, cy] = centre;
    let r = (1.0 - t) * 800.0;
    let hold = |v: f32, max: f32| if 0.0 <= v { v.min(max) } else { 0.0 };
    let mut columns = [[0.0; 3]; COLUMNS];
    let mut angle = 0.0f32;
    for c in &mut columns {
        let i = (angle * 81.487_33) as i32 as usize & 0x1FF;
        let h = r * sine(i);
        let x = hold(cx + r * sine(i + 128), 640.0);
        *c = [x, hold(cy - h, 480.0), hold(cy + h, 480.0)];
        angle += 0.080_553_66;
    }
    Iris { left: cx - r, right: cx + r, columns }
}

#[derive(ShaderType, Clone, Copy, Debug)]
pub struct IrisParams {
    /// The wipe's colour (`wipe_quad`: R, G, B × 255 untextured, alpha ×
    /// 128, so 1.0 is opaque), in the frame's values.
    pub colour: Vec4,
    /// x: the left quad's end, y: the right quad's start (screen pixels).
    pub sides: Vec4,
    /// (x, top, bottom, 0) per column.
    pub columns: [Vec4; COLUMNS],
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct IrisMaterial {
    #[uniform(0)]
    pub params: IrisParams,
}

impl UiMaterial for IrisMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/fx/wipe.wgsl".into()
    }
}

impl IrisMaterial {
    pub fn set(&mut self, iris: &Iris, colour: Vec4) {
        self.params.colour = colour;
        self.params.sides = Vec4::new(iris.left, iris.right, 0.0, 0.0);
        for (p, c) in self.params.columns.iter_mut().zip(iris.columns) {
            *p = Vec4::new(c[0], c[1], c[2], 0.0);
        }
    }
}

/// The node the iris is drawn on, over the whole window.
#[derive(Component)]
pub struct IrisNode;

/// Spawns the iris's node, hidden.
pub fn spawn(commands: &mut Commands, materials: &mut Assets<IrisMaterial>) -> Entity {
    let material = materials.add(IrisMaterial { params: IrisParams { colour: Vec4::ZERO, sides: Vec4::ZERO, columns: [Vec4::ZERO; COLUMNS] } });
    commands
        .spawn((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        MaterialNode(material),
        Visibility::Hidden,
        IrisNode,
    ))
    .id()
}

/// Shows the iris at `iris` in `colour`, or hides it.
pub fn show(iris: Option<(Iris, Vec4)>, nodes: &mut Query<(&MaterialNode<IrisMaterial>, &mut Visibility), With<IrisNode>>, materials: &mut Assets<IrisMaterial>) {
    for (node, mut v) in nodes.iter_mut() {
        let want = if iris.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
        if let Some((i, colour)) = &iris
            && let Some(mut m) = materials.get_mut(&node.0)
        {
            m.set(i, *colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At t = 0 the circle (r 800) passes beyond the screen: the side
    /// quads have no width on it and the columns reach the screen's edges.
    #[test]
    fn an_open_iris_covers_nothing_of_the_screen() {
        let i = iris([320.0, 240.0], 0.0);
        assert!(i.left < 0.0 && i.right > 640.0);
        assert_eq!(i.columns[0][0], 640.0);
        assert_eq!(i.columns[COLUMNS - 1][0], 0.0);
        // The middle column's strips end at the screen's top and bottom.
        assert_eq!(i.columns[20][1], 0.0);
        assert_eq!(i.columns[20][2], 480.0);
    }

    /// Closed (t = 1), every column sits on the centre.
    #[test]
    fn a_closed_iris_shrinks_to_its_centre() {
        let i = iris([100.0, 50.0], 1.0);
        assert_eq!((i.left, i.right), (100.0, 100.0));
        assert!(i.columns.iter().all(|c| *c == [100.0, 50.0, 50.0]));
    }

    /// The angle runs from 0 to about π: the first column at cx + r, the
    /// last at cx − r (the table's entry 256, or 255 by the sum's rounding).
    #[test]
    fn the_columns_sweep_half_a_turn() {
        let i = iris([320.0, 240.0], 0.9);
        assert!((i.columns[0][0] - 400.0).abs() < 1e-3);
        assert!((i.columns[COLUMNS - 1][0] - 240.0).abs() < 0.1);
        assert!(i.columns.windows(2).all(|w| w[0][0] >= w[1][0]));
    }
}
