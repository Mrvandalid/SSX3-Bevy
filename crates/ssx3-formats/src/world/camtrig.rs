//! Camera triggers (`.ssb` blocks of kind 17), one block per location that
//! has them. Read by the game at `0x16C298`; what they do is in
//! `docs/code/camera.md`.
//!
//! A header (version 7, a float, the trigger count, the next free id), then
//! each trigger: its id, a mode mask (bit 0 replays, bit 1 play), a volume
//! and two actions (on entering, on leaving). The block ends in `0xDEADBEEF`
//! padding.

use crate::bytes::Reader;
use crate::{Result, bad};

use super::patch::Vec3;

const FORMAT: &str = "camera triggers";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Triggers {
    pub version: u32,
    /// The float after the version (0.741 on location 8); unread.
    pub value: f32,
    /// The next free id.
    pub next_id: u32,
    pub triggers: Vec<Trigger>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Trigger {
    pub id: u32,
    /// The modes it's live in (`0x16CFB8`): bit 0 replays, bit 1 play.
    pub modes: u32,
    pub volume: Volume,
    /// On entering, and on leaving with no other trigger beneath it.
    pub enter: Action,
    pub exit: Action,
}

/// A placed shape: position, three rotations (rad) and a scale.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Transform {
    pub pos: Vec3,
    pub rot: Vec3,
    pub scale: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    /// The unit sphere scaled: an ellipsoid with the scale as its radii.
    Sphere,
    Box,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Volume {
    pub shape: Shape,
    pub at: Transform,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Action {
    /// Switch to camera algorithm `id` (the trigger's own numbering, mapped
    /// by `0x16E248`) over `time` s (0: at once).
    Switch { time: f32, id: u32 },
    /// The Bounded camera (0x5B): the camera kept to `bound`, looking at the
    /// rider (or at `look` with `fixed_look`).
    Bound(Bound),
    /// The Spline camera (0x5C): five floats, a transform and four control
    /// points. No trigger uses it.
    Spline { values: [f32; 5], at: Transform, points: [Vec3; 4] },
    None,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bound {
    /// The blend time (s; 0 at once).
    pub time: f32,
    /// `+0x10`: unread by the camera's tick (its distance at the start).
    pub distance: f32,
    /// The field of view (the horizontal half-angle, rad).
    pub fov: f32,
    /// The look-at's height over the hips (cm).
    pub height: f32,
    /// `+0x1C`: unread by the camera's tick (its pitch at the start).
    pub pitch: f32,
    /// The look-at's distance ahead of the hips along the forward (cm).
    pub ahead: f32,
    pub fixed_look: bool,
    pub look: Vec3,
    pub shape: BoundShape,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum BoundShape {
    Ellipse(Transform),
    Box(Transform),
    /// The camera on the line through `a` and `b` (placed by `at`).
    Line { at: Transform, a: Vec3, b: Vec3 },
    /// The camera at this point.
    Point(Vec3),
}

fn vec3(r: &mut Reader) -> Result<Vec3> {
    Ok([r.f32_le()?, r.f32_le()?, r.f32_le()?])
}

fn transform(r: &mut Reader) -> Result<Transform> {
    Ok(Transform { pos: vec3(r)?, scale: vec3(r)?, rot: vec3(r)? })
}

fn action(r: &mut Reader) -> Result<Action> {
    Ok(match r.u32_le()? {
        0 => Action::Switch { time: r.f32_le()?, id: r.u32_le()? },
        1 => {
            let [time, distance, fov, height, pitch, ahead] = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
            let fixed_look = r.u32_le()? == 1;
            let look = vec3(r)?;
            let shape = match r.u32_le()? {
                0 => BoundShape::Ellipse(transform(r)?),
                1 => BoundShape::Box(transform(r)?),
                2 => BoundShape::Line { at: transform(r)?, a: vec3(r)?, b: vec3(r)? },
                3 => BoundShape::Point(vec3(r)?),
                k => return Err(bad(FORMAT, format!("bound kind {k}"))),
            };
            Action::Bound(Bound { time, distance, fov, height, pitch, ahead, fixed_look, look, shape })
        }
        2 => Action::Spline {
            values: [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?],
            at: transform(r)?,
            points: [vec3(r)?, vec3(r)?, vec3(r)?, vec3(r)?],
        },
        3 => Action::None,
        k => return Err(bad(FORMAT, format!("action kind {k}"))),
    })
}

pub fn parse(data: &[u8]) -> Result<Triggers> {
    let mut r = Reader::new(data, FORMAT);
    let version = r.u32_le()?;
    let value = r.f32_le()?;
    let count = r.u32_le()? as usize;
    let next_id = r.u32_le()?;
    let mut triggers = Vec::with_capacity(count);
    for _ in 0..count {
        let id = r.u32_le()?;
        let modes = r.u32_le()?;
        let shape = match r.u32_le()? {
            0 => Shape::Sphere,
            1 => Shape::Box,
            k => return Err(bad(FORMAT, format!("volume kind {k}"))),
        };
        let volume = Volume { shape, at: transform(&mut r)? };
        let enter = action(&mut r)?;
        let exit = action(&mut r)?;
        triggers.push(Trigger { id, modes, volume, enter, exit });
    }
    Ok(Triggers { version, value, next_id, triggers })
}
