//! Whether a rider is in view this frame (`Rider+0xB18`; `docs/code/rider.md`,
//! `rider_visible` `0x122278`, called for each rider by `riders_draw`
//! `0x1291E0`). The draw takes the answer for the rider's model, its light
//! set and its shadow, and for four of its effects (the sparks, the anger
//! mark, the spray and the fist's glow); the effects' steps run for every
//! rider whatever it says.
//!
//! **The test** (`rider_visible`): a rider not set up (`+0x880` ≠ 7), not
//! shown (`+0x884`, the AI riders' appear flag) or hidden (`+0xAD0`) is out
//! of view. Otherwise its box (`+0x400`, `+0x410`: [`rider_bounds`]) goes
//! through the renderer's box test ([`box_test`], graphics manager vtable
//! `+0x2EC`) with the view's clip matrix (vtable `+0x15C`: `gfx+0x58A0`,
//! the projection of `render_set_projection` `0x376798` times the view);
//! anything but "outside" is in view. With the board lost (`+0x150`) the
//! board's own box (the state machine's `+0x80`, `+0x90`: the box
//! `lost_board_collide` takes from the board's four spheres,
//! [`spheres_bounds`]) is tried when the rider's is outside, and that is
//! the answer. Without a lost board, a rider in view is then tested
//! against the occluders the view's draw picked (the nearest two, VU0
//! routine `0x105` on its sphere `+0x420`, the root and 250 cm): inside one
//! it is out of view ([`crate::occluder::Occluders::hides_rider`]).

use glam::{Vec3, Vec4};

/// A view as the renderer clips it: the eye and its axes (game space, cm)
/// and the projection's scales. `render_set_projection` scales x by
/// 1 / tan of the horizontal half-angle and y by 4/3 of that (the 4:3
/// picture), maps depth d from the near plane to the far one onto
/// −w … w ((f + n)/(f − n) × d − 2fn/(f − n)), and w is d.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    /// The tangents of the half-angles across and up.
    pub tan_x: f32,
    pub tan_y: f32,
    /// The planes (cm).
    pub near: f32,
    pub far: f32,
}

impl View {
    /// A point through the clip matrix.
    pub fn clip(&self, p: Vec3) -> Vec4 {
        let d = p - self.eye;
        let (x, y, w) = (d.dot(self.right), d.dot(self.up), d.dot(self.forward));
        let span = self.far - self.near;
        let z = (self.far + self.near) / span * w - (self.far + self.far) * self.near / span;
        Vec4::new(x / self.tan_x, y / self.tan_y, z, w)
    }
}

/// The box test's answer (`0x37D9C8`'s vi1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxTest {
    /// 0: no corner beyond any face.
    Inside,
    /// 1: all eight corners beyond one face.
    Outside,
    /// 2: some corner beyond some face.
    Crossing,
}

/// The renderer's box test (`0x37D9C8`, graphics manager vtable `+0x2EC`,
/// VU0 microcode at pair 174; `docs/code/render.md`, *The shadow pass*):
/// the eight corners of the box spanned by `a` and `b` (in either order:
/// `lost_board_collide` stores the board's maximum first) through the clip
/// matrix, each `CLIPw`'d (a coordinate past +|w| or −|w| flags that face);
/// outside when one face is flagged at all eight, crossing when any face is
/// flagged at any, else inside.
pub fn box_test(view: &View, a: Vec3, b: Vec3) -> BoxTest {
    let (mut all, mut any) = (0x3F_u8, 0_u8);
    for i in 0..8 {
        let corner = Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z });
        let c = view.clip(corner);
        let w = c.w.abs();
        let flags = u8::from(c.x > w) | u8::from(c.x < -w) << 1 | u8::from(c.y > w) << 2 | u8::from(c.y < -w) << 3 | u8::from(c.z > w) << 4 | u8::from(c.z < -w) << 5;
        all &= flags;
        any |= flags;
    }
    if all != 0 {
        BoxTest::Outside
    } else if any != 0 {
        BoxTest::Crossing
    } else {
        BoxTest::Inside
    }
}

/// `rider_bounds` (`0x11E150`, from every post-step and `rider_place`): the
/// rider's box (`Rider+0x400`, `+0x410`), from its root (`+0x110`) and its
/// frame's side, forward and up (`+0x1A0`, `+0x1B0`, `+0x1C0`): the root
/// and the eight corners ±150 cm along the forward, ±100 across, +250 and
/// −50 along the up (whatever the rider's size), summed in that order.
pub fn rider_bounds(root: Vec3, side: Vec3, forward: Vec3, up: Vec3) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (root, root);
    for f in [150.0, -150.0] {
        for s in [100.0, -100.0] {
            for u in [250.0, -50.0] {
                let c = root + forward * f + side * s + up * u;
                lo = lo.min(c);
                hi = hi.max(c);
            }
        }
    }
    (lo, hi)
}

/// A sphere set's box (`0x329890` with its mask set: each sphere's centre
/// ± its radius), as `lost_board_collide` (`0x137138`) keeps the lost
/// board's in the state machine's `+0x80`, `+0x90` (by the query
/// `0x32F118`, then moved with the board's push out of the world).
pub fn spheres_bounds(spheres: &[(Vec3, f32)]) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for &(c, r) in spheres {
        lo = lo.min(c - Vec3::splat(r));
        hi = hi.max(c + Vec3::splat(r));
    }
    (lo, hi)
}

/// `rider_visible` (`0x122278`) for a rider set up, shown and not hidden:
/// its box against the view, or, with the board lost, the board's box
/// when the rider's is outside. The occluders (tested only without a lost
/// board) are the caller's ([`crate::occluder::Occluders::hides_rider`]).
pub fn rider_visible(view: &View, rider: (Vec3, Vec3), lost_board: Option<(Vec3, Vec3)>) -> bool {
    let seen = |(a, b): (Vec3, Vec3)| box_test(view, a, b) != BoxTest::Outside;
    seen(rider) || lost_board.is_some_and(seen)
}

/// `rider_lod` (`0x121F30`, from `rider_draw`): a rider's level of detail
/// by its depth in the view (cm; its place through the view matrix, `gfx`
/// vtable `+0x11C`) × the tangent of the view's angle (vtable `+0xEC`) ×
/// 0.01 (gp−0x78C4): under 6 the nearest (0), under 10 the middle (1),
/// else the farthest (2).
pub fn rider_lod(depth: f32, tan_angle: f32) -> u8 {
    let d = depth * tan_angle * 0.01;
    if d < 6.0 {
        0
    } else if d < 10.0 {
        1
    } else {
        2
    }
}

/// What `rider_draw` (`0x122448`) leaves on a rider it draws, which the
/// riders' next tick reads, and keeps while the rider is out of view
/// (`riders_draw` draws only those in view): its level of detail
/// (`Rider+0x898`, [`rider_lod`]; the spray's emitters go by it) and
/// whether the anim blend takes only the body's and the board's bones
/// (`+0xB1C`, set at the farthest level: `0x11EB60` hands it through
/// `anim_controller_tick` `0x3120E8` and `anim_update` to `anim_blend`,
/// which then masks every instance with the model's second mask `+0x158`,
/// parts 0 and 1 from `rider_setup`; the accessories, the board's flex and
/// the morphs take their rest). The anims' time runs on either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    pub lod: u8,
    pub body_only: bool,
}

impl Drawn {
    /// Drawn in the one view (the current view `GameViewMan+0x14` is 0; a
    /// second view could only clear `body_only`), at level of detail `lod`.
    pub fn draw(&mut self, lod: u8) {
        *self = Drawn { lod, body_only: lod == 2 };
    }

    /// Drawn in the second view (`GameViewMan+0x14` 1) at `lod`: the level
    /// left as it is drawn, `+0xB1C` only ever cleared (a rider near in
    /// either view blends whole).
    pub fn draw_second(&mut self, lod: u8) {
        *self = Drawn { lod, body_only: self.body_only && lod == 2 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looking along +Y from the origin, Z up, 45° each side across, the
    /// game's planes 30 and 30,000 cm.
    fn view() -> View {
        View { eye: Vec3::ZERO, right: Vec3::X, up: Vec3::Z, forward: Vec3::Y, tan_x: 1.0, tan_y: 0.75, near: 30.0, far: 30_000.0 }
    }

    #[test]
    fn the_box_takes_the_frames_corners() {
        let (lo, hi) = rider_bounds(Vec3::new(10.0, 20.0, 30.0), Vec3::X, Vec3::Y, Vec3::Z);
        assert_eq!((lo, hi), (Vec3::new(-90.0, -130.0, -20.0), Vec3::new(110.0, 170.0, 280.0)));
        // Turned a quarter: the forward along X.
        let (lo, hi) = rider_bounds(Vec3::ZERO, -Vec3::Y, Vec3::X, Vec3::Z);
        assert_eq!((lo, hi), (Vec3::new(-150.0, -100.0, -50.0), Vec3::new(150.0, 100.0, 250.0)));
    }

    #[test]
    fn the_planes_and_the_sides_clip() {
        let v = view();
        // The near and far planes map onto −w and w.
        assert!((v.clip(Vec3::new(0.0, 30.0, 0.0)).z + 30.0).abs() < 1e-3);
        assert!((v.clip(Vec3::new(0.0, 30_000.0, 0.0)).z - 30_000.0).abs() < 1.0);
        let at = |c: Vec3| rider_bounds(c, Vec3::X, Vec3::Y, Vec3::Z);
        let seen = |c: Vec3| rider_visible(&v, at(c), None);
        assert!(seen(Vec3::new(0.0, 1000.0, 0.0)));
        // Behind the eye, past the far plane, off to a side.
        assert!(!seen(Vec3::new(0.0, -1000.0, 0.0)));
        assert!(!seen(Vec3::new(0.0, 40_000.0, 0.0)));
        assert!(!seen(Vec3::new(2000.0, 1000.0, 0.0)));
        // Above the view: out once its lowest far corners (50 cm below the
        // root, 1150 cm deep) are above 0.75 × 1150.
        assert!(seen(Vec3::new(0.0, 1000.0, 900.0)));
        assert!(!seen(Vec3::new(0.0, 1000.0, 925.0)));
        // Straddling the left edge: crossing, so in view.
        assert_eq!(box_test(&v, at(Vec3::new(-1000.0, 1000.0, 0.0)).0, at(Vec3::new(-1000.0, 1000.0, 0.0)).1), BoxTest::Crossing);
        assert_eq!(box_test(&v, at(Vec3::new(0.0, 1000.0, 0.0)).0, at(Vec3::new(0.0, 1000.0, 0.0)).1), BoxTest::Inside);
    }

    #[test]
    fn a_lost_board_in_view_keeps_its_rider_in_view() {
        let v = view();
        let rider = rider_bounds(Vec3::new(0.0, -500.0, 0.0), Vec3::X, Vec3::Y, Vec3::Z);
        let board = spheres_bounds(&[70.0, 30.0, -30.0, -70.0].map(|d| (Vec3::new(d, 800.0, 0.0), 20.0)));
        assert_eq!(board, (Vec3::new(-90.0, 780.0, -20.0), Vec3::new(90.0, 820.0, 20.0)));
        assert!(!rider_visible(&v, rider, None));
        assert!(rider_visible(&v, rider, Some(board)));
        // Its corners either way round.
        assert!(rider_visible(&v, rider, Some((board.1, board.0))));
    }

    #[test]
    fn the_farthest_detail_blends_the_body_alone_until_drawn_nearer() {
        // tan 45°: 600 cm deep is the middle level, 1000 cm the farthest.
        assert_eq!([599.0, 600.0, 999.0, 1000.0].map(|d| rider_lod(d, 1.0)), [0, 1, 1, 2]);
        let mut d = Drawn::default();
        assert_eq!(d, Drawn { lod: 0, body_only: false });
        d.draw(2);
        assert!(d.body_only);
        // Out of view nothing draws it, so it stays; drawn nearer, it clears.
        d.draw(1);
        assert_eq!(d, Drawn { lod: 1, body_only: false });
    }
}
