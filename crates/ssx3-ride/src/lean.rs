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

/// How far the animation's lean moves per step (`0x131620`).
pub const ANIM_LEAN_STEP: f32 = 1.0 / 30.0;

/// The bound on the lean while a jump is charging (`0x131620`, `0x12E9B8`).
pub const CHARGING_LEAN: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
    /// `speed` is in cm/s; the anim lean as `anim` says.
    pub fn ride(&mut self, steer: f32, speed: f32, charging: bool, anim: AnimAim) {
        self.ride_aims(steer, speed, charging, anim);
        self.coast();
    }

    /// [`Lean::ride`]'s aims alone, for a state that aims again after
    /// them, before the values move (`rider_smooth_values`).
    pub fn ride_aims(&mut self, steer: f32, speed: f32, charging: bool, anim: AnimAim) {
        let mut target = steer.clamp(-1.0, 1.0);
        if charging {
            target = target.clamp(-CHARGING_LEAN, CHARGING_LEAN);
        }
        self.aim(target * (speed / FULL_LEAN_SPEED).min(1.0));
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
    pub fn release(&mut self) {
        self.aim(0.0);
    }

    /// `0x113E80` without the speed scale: the target, and a rate that grows
    /// with the distance to it.
    fn aim(&mut self, target: f32) {
        let rate = ((target - self.value).abs() * LEAN_RATE_GAIN).clamp(LEAN_RATE_MIN, LEAN_RATE_MAX);
        self.target = target;
        self.rate = rate / 60.0;
    }
}

/// How a step aims the anim lean: at the lean as it stands, at 0, or not
/// at all (its last aim kept).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimAim {
    Lean,
    Rest,
    Keep,
}

/// One of the rider's smoothed values (`Rider+0x1F0` … `+0x2D3`): a value,
/// what it moves toward, and by at most how much per 60 Hz step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
/// target by at most `rate`, landing on it when within reach.
pub fn approach(value: f32, target: f32, rate: f32) -> f32 {
    if target + rate < value {
        value - rate
    } else if value < target - rate {
        value + rate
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
        l.ride(1.0, 2000.0, false, AnimAim::Lean);
        assert!((l.value - 0.2).abs() < 1e-3, "{}", l.value);
        // The animation's lean trails by a step and moves 1/30 per step.
        assert_eq!(l.anim, 0.0);
        l.ride(1.0, 2000.0, false, AnimAim::Lean);
        assert!((l.anim - 1.0 / 30.0).abs() < 1e-6);
        for _ in 0..60 {
            l.ride(1.0, 2000.0, false, AnimAim::Lean);
        }
        assert_eq!(l.value, 1.0);
        assert!(l.anim > 0.9);
    }

    #[test]
    fn slow_riders_and_charging_jumps_lean_less() {
        let mut l = Lean::default();
        for _ in 0..200 {
            l.ride(-1.0, FULL_LEAN_SPEED / 2.0, false, AnimAim::Lean);
        }
        assert!((l.value + 0.5).abs() < 1e-4);
        let mut l = Lean::default();
        for _ in 0..200 {
            l.ride(1.0, 2000.0, true, AnimAim::Lean);
        }
        assert!((l.value - CHARGING_LEAN).abs() < 1e-4);
    }
}
