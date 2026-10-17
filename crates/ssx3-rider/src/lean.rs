//! The rider's lean, kept as the game keeps it (`docs/code/rider.md`). The
//! riding state's input handler (`0x131620`) aims the lean at the stick, and
//! every step (`0x1211F8`) each of the rider's smoothed values moves toward
//! its target by at most its rate. The lean tilts the rider (`rider_lean`); a
//! second value trailing it picks the blend of carving clips.

/// Speed (cm/s) below which the lean's target shrinks in proportion
/// (`0x113E80`; 25 km/h).
pub const FULL_LEAN_SPEED: f32 = 694.5388;

/// The lean's rate: the distance to its target times this, per second,
/// within [`LEAN_RATE_MIN`, `LEAN_RATE_MAX`] (`0x113E80`).
pub const LEAN_RATE_GAIN: f32 = 12.002403;
pub const LEAN_RATE_MIN: f32 = 0.1;
pub const LEAN_RATE_MAX: f32 = 14.001209;

/// Surface types 2, 3 and 13 slow the lean's aim rate (`0x113F18`,
/// [gp-0x7C30] at 0x49AE40, bits 0x3F4191FF).
pub const POWDER_LEAN_RATE: f32 = 0.756134;

/// How far the animation's lean moves per step (`0x131620`).
pub const ANIM_LEAN_STEP: f32 = 1.0 / 30.0;

/// The bound on the lean while a jump is charging (`0x131620`, `0x12E9B8`).
pub const CHARGING_LEAN: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Lean {
    /// The lean (`Rider+0x1F0`): −1 hard left to 1 hard right.
    pub value: f32,
    /// What it moves toward (`+0x1F8`), and by at most how much per step (`+0x1F4`).
    pub target: f32,
    pub rate: f32,
    /// The riding animation's lean (`+0x1FC`): it moves toward its aim
    /// (`+0x204`) by its rate a step (`+0x200`) and picks the blend of
    /// carving clips. Riding aims it at `value`, or at 0, at
    /// [`ANIM_LEAN_STEP`]; the crouch's entry at 0; the wobble only sets the
    /// rate to 1/15; the air aims nothing.
    pub anim: f32,
    pub anim_target: f32,
    pub anim_rate: f32,
}

impl Lean {
    /// One 60 Hz step on the ground. `steer` is the stick, −1 to 1, and
    /// `speed` is in cm/s; the anim lean as `anim` says, the aim rate
    /// slowed on powder according to the ground's `surface` type.
    pub fn ride(&mut self, steer: f32, speed: f32, charging: bool, anim: AnimAim, surface: u16) {
        self.ride_aims(steer, speed, charging, anim, surface);
        self.coast();
    }

    /// [`Lean::ride`]'s aims alone, for a state that aims again after
    /// them, before the values move (`rider_smooth_values`).
    pub fn ride_aims(&mut self, steer: f32, speed: f32, charging: bool, anim: AnimAim, surface: u16) {
        let mut target = steer.clamp(-1.0, 1.0);
        if charging {
            target = target.clamp(-CHARGING_LEAN, CHARGING_LEAN);
        }
        // `rider_aim_lean` (`0x113E80`): under 694.5388 cm/s the target ×
        // the speed's share of it (`div.s`, `mul.s`).
        let share = crate::fpu::fdiv(speed, FULL_LEAN_SPEED);
        self.aim(if share < 1.0 { crate::fpu::mul(target, share) } else { target }, surface);
        match anim {
            AnimAim::Lean => (self.anim_target, self.anim_rate) = (self.value, ANIM_LEAN_STEP),
            AnimAim::Rest => (self.anim_target, self.anim_rate) = (0.0, ANIM_LEAN_STEP),
            AnimAim::Keep => {}
        }
    }

    /// One step with no new aim: on toward the last targets.
    pub fn coast(&mut self) {
        self.value = approach(self.value, self.target, self.rate);
        self.anim = approach(self.anim, self.anim_target, self.anim_rate);
    }

    /// The anim lean aimed at 0 (the crouch's entry, `state_crouch_enter`).
    pub fn rest_anim(&mut self) {
        (self.anim_target, self.anim_rate) = (0.0, ANIM_LEAN_STEP);
    }

    /// Aimed at 0 (`rider_aim_lean(0)`), as the ollie does.
    pub fn release(&mut self, surface: u16) {
        self.aim(0.0, surface);
    }

    /// `0x113E80` without the speed scale: the target, and a rate that grows
    /// with the distance to it.
    pub(crate) fn aim(&mut self, target: f32, surface: u16) {
        // In the EE's arithmetic (`0x113EC8`–`0x113F30`).
        use crate::fpu::{fsub, mul};
        let rate = mul(fsub(target, self.value).abs(), LEAN_RATE_GAIN);
        let mut rate = if LEAN_RATE_MIN <= rate { rate.min(LEAN_RATE_MAX) } else { LEAN_RATE_MIN };
        if crate::surface::is_powder(surface) {
            rate = mul(rate, POWDER_LEAN_RATE);
        }
        self.target = target;
        self.rate = mul(rate, 0.016_666_668);
    }
}

/// How a step aims the anim lean: at the lean as it stands, at 0, or not
/// at all (its last aim kept).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AnimAim {
    Lean,
    Rest,
    Keep,
}

/// One of the rider's smoothed values (`Rider+0x1F0` … `+0x2D3`): a value,
/// what it moves toward, and by at most how much per 60 Hz step.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Smoothed {
    pub value: f32,
    pub target: f32,
    pub rate: f32,
}

impl Smoothed {
    pub fn aim(&mut self, target: f32, rate: f32) {
        self.target = target;
        self.rate = rate;
    }

    /// One step of [`approach`].
    pub fn step(&mut self) {
        self.value = approach(self.value, self.target, self.rate);
    }
}

/// `0x1211F8`'s rule for each of the rider's smoothed values: move toward the
/// target by at most `rate`, landing on it when within reach; in the EE's
/// `add.s`/`sub.s` (the target ± the rate against the value, then the
/// value ∓ the rate).
pub fn approach(value: f32, target: f32, rate: f32) -> f32 {
    use crate::fpu::{fadd, fsub};
    if fadd(target, rate) < value {
        fsub(value, rate)
    } else if value < fsub(target, rate) {
        fadd(value, rate)
    } else {
        target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lean_closes_a_fifth_of_the_gap_per_step() {
        let mut l = Lean::default();
        l.ride(1.0, 2000.0, false, AnimAim::Lean, 0);
        assert!((l.value - 0.2).abs() < 1e-3, "{}", l.value);
        // The animation's lean trails by a step and moves 1/30 per step.
        assert_eq!(l.anim, 0.0);
        l.ride(1.0, 2000.0, false, AnimAim::Lean, 0);
        assert!((l.anim - 1.0 / 30.0).abs() < 1e-6);
        for _ in 0..60 {
            l.ride(1.0, 2000.0, false, AnimAim::Lean, 0);
        }
        assert_eq!(l.value, 1.0);
        assert!(l.anim > 0.9);
    }

    #[test]
    fn slow_riders_and_charging_jumps_lean_less() {
        let mut l = Lean::default();
        for _ in 0..200 {
            l.ride(-1.0, FULL_LEAN_SPEED / 2.0, false, AnimAim::Lean, 0);
        }
        assert!((l.value + 0.5).abs() < 1e-4);
        let mut l = Lean::default();
        for _ in 0..200 {
            l.ride(1.0, 2000.0, true, AnimAim::Lean, 0);
        }
        assert!((l.value - CHARGING_LEAN).abs() < 1e-4);
    }

    #[test]
    fn powder_slows_the_lean_and_its_release_but_keeps_the_target() {
        let mut snow = Lean::default();
        snow.ride(1.0, 2000.0, false, AnimAim::Lean, 0);
        for surface in [2, 3, 13] {
            let mut powder = Lean::default();
            powder.ride(1.0, 2000.0, false, AnimAim::Lean, surface);
            assert_eq!(powder.target, snow.target);
            assert!(powder.value < snow.value && powder.rate < snow.rate);
            // A new zero aim uses the same surface rule; coasting
            // afterwards keeps the stored rate, including off the snow.
            powder.value = snow.value;
            let mut released = snow;
            released.release(0);
            powder.release(surface);
            assert_eq!(powder.target, released.target);
            assert!(powder.rate < released.rate);
            let rate = powder.rate;
            powder.coast();
            assert_eq!(powder.rate, rate);
            assert!(powder.value > released.value - released.rate);
        }
        for surface in [1, 4, 12, 14] {
            let mut lean = Lean::default();
            lean.ride(1.0, 2000.0, false, AnimAim::Lean, surface);
            assert_eq!(lean, snow);
        }
    }
}
