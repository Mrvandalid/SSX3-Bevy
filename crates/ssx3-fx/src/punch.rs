//! The fist's glow (the rider's effects object at machine `+0xC70`;
//! `docs/code/effects.md`, *The fist's glow*): four sparkles at the punching
//! hand while a punch is wound up or lands, brighter and bigger the more
//! power it carries. `fx_punch_glow_step` (`0x2F0E78`) places them each
//! tick; `fx_punch_glow_draw` (`0x2F1238`) draws them as screen-facing
//! sprites (`renderer_sprite`) of texture 24 `ospk`, added to the frame.
//! Places in the game's axes (cm).

use glam::{Vec3, Vec4};

use crate::spray::{Bone, r};
use crate::trail::FxRand;

/// The texture the sparkles draw (`gfx+0xFB0`: the renderer's texture 24,
/// `ospk`).
pub const TEXTURE: u32 = 24;

/// What the step reads of its rider each tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    /// The punch's power (`C+0x350`, 0–1).
    pub power: f32,
    /// The anim on layer 0 (`anim_current_id(…, 0)`, the layer's id word):
    /// a wind-up 0x146 or 0x147 while a punch is held; none once it is let
    /// go (`anim_layer_stop` `0x311BB0` sets the id to 0x1B6 as its fade
    /// starts).
    pub layer0: Option<u16>,
    /// The anim on layer 1 and whether it is a punch (category 0xD)
    /// between its markers 0 and 1 (marker 0 passed, marker 1 not).
    pub layer1: Option<u16>,
    pub landing: bool,
    /// The stance flag (`C+0x320`).
    pub stance: bool,
    /// The hands' matrices (`C+0x8B0` handleft, `C+0x8B8` handright; the
    /// first bone table): X axis first, place last.
    pub left: Bone,
    pub right: Bone,
}

/// One sparkle: its place, half its size (cm) and its colour (R, G, B, A;
/// 1.0 the GS's 128).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sparkle {
    pub place: Vec3,
    pub size: f32,
    pub colour: Vec4,
}

/// A rider's glow (`+0x10` the places, `+0x50` the colours, `+0x90` the
/// sizes, `+0xA0` on).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Glow {
    pub on: bool,
    pub sparkles: [Sparkle; 4],
}

impl Glow {
    /// A step (`fx_punch_glow_step`): on while the power is above 0 and
    /// either the wind-up 0x146 plays on layer 0 or the punch 0x143 lands
    /// on layer 1 (the right hand; the left with the stance flag), or the
    /// wind-up 0x147 or the punch 0x144 (the left hand; the right with the
    /// stance flag). The sparkles sit 8 cm along the hand's X axis, each
    /// jittered by up to 3 × the power on each axis, 15 + 15 × the power × r
    /// in size, grey c = 0.9 × the power × r, alpha 1.
    pub fn step(&mut self, i: &Input, rand: &mut FxRand) {
        self.on = i.power > 0.0;
        if !self.on {
            return;
        }
        let landing = |anim: u16| i.layer1 == Some(anim) && i.landing;
        let hand = if i.layer0 == Some(0x146) || landing(0x143) {
            if i.stance { &i.left } else { &i.right }
        } else if i.layer0 == Some(0x147) || landing(0x144) {
            if i.stance { &i.right } else { &i.left }
        } else {
            self.on = false;
            return;
        };
        // The hand's matrix × (8, 0, 0, 0), then its place.
        let at = hand[0] * 8.0 + hand[3];
        let power = i.power;
        for s in &mut self.sparkles {
            let reach = power * 3.0;
            let lo = -reach;
            let span = reach - lo;
            let x = lo + span * r(rand);
            let y = lo + span * r(rand);
            let z = lo + span * r(rand);
            s.place = at + Vec3::new(x, y, z);
            s.size = ((power * 15.0 + 15.0) - 15.0) * r(rand) + 15.0;
            let c = power * 0.9 * r(rand);
            s.colour = Vec4::new(c, c, c, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hand(x: f32) -> Bone {
        [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(x, 0.0, 100.0)]
    }

    fn input(power: f32, layer0: Option<u16>, layer1: Option<u16>, landing: bool) -> Input {
        Input { power, layer0, layer1, landing, stance: false, left: hand(-30.0), right: hand(30.0) }
    }

    #[test]
    fn a_wind_up_glows_at_its_fist() {
        let mut g = Glow::default();
        let mut rand = FxRand::default();
        g.step(&input(1.0, Some(0x146), Some(0x143), false), &mut rand);
        assert!(g.on);
        for s in g.sparkles {
            // The right hand, 8 cm along its X axis, within 3 cm.
            assert!((s.place - Vec3::new(38.0, 0.0, 100.0)).abs().max_element() <= 3.0, "{:?}", s.place);
            assert!((15.0..30.0).contains(&s.size));
            assert!(s.colour.x < 0.9 && s.colour.w == 1.0);
        }
        // Switch stance: the other fist.
        let mut i = input(0.5, Some(0x146), None, false);
        i.stance = true;
        g.step(&i, &mut rand);
        assert!(g.sparkles.iter().all(|s| s.place.x < -20.0));
    }

    #[test]
    fn no_power_or_no_punch_no_glow() {
        let mut g = Glow::default();
        let mut rand = FxRand::default();
        g.step(&input(0.0, Some(0x146), None, false), &mut rand);
        assert!(!g.on);
        // A punch outside its markers, or a held block.
        g.step(&input(0.8, None, Some(0x144), false), &mut rand);
        assert!(!g.on);
        g.step(&input(0.8, Some(0x145), Some(0x142), true), &mut rand);
        assert!(!g.on);
        g.step(&input(0.8, None, Some(0x144), true), &mut rand);
        assert!(g.on && g.sparkles.iter().all(|s| s.place.x < -20.0));
    }
}
