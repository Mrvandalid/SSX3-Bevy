//! A jump's trick descriptor, its name and the named combinations, as the
//! game builds them (`docs/code/tricks.md`, *Names*): the descriptor
//! (`0x11A8C8`) packs the spin, the flips, a named rotation, the stance and
//! the grabs into two words, which the repeat penalty compares, the named
//! combinations match (`trick_named_combo`, `0x11B1A8`) and the name is
//! spelled from (`0x116950`); a rail's own descriptor ([`Descriptor::rail`])
//! and the "Rail To" and "To Rail" words. The handplant and press parts
//! aren't transcribed.

use crate::trick::NAMES;

/// The descriptor's two words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Descriptor(pub [u32; 2]);

/// What a jump's descriptor is built from.
#[derive(Clone, Copy, Debug, Default)]
pub struct Jump<'a> {
    /// The last rotation's spin and flip (rad; the spin's sign flipped for a
    /// goofy rider, positive clockwise from above), as the trick keeps them
    /// (`trick+0x34`, `+0x38`).
    pub spin: f32,
    pub flip: f32,
    /// Riding switch when the jump (or its late rotation) started, a late
    /// rotation, and landing switch.
    pub switched: bool,
    pub late: bool,
    pub landed_switch: bool,
    /// The first three grabs (trick ids).
    pub grabs: &'a [usize],
    /// The jump left a rail (`trick+0x0C`: "Rail To", "Rail To Switch"), and
    /// it lands on one (the ending "To Rail").
    pub rail_to: bool,
    pub to_rail: bool,
    /// The jump left a press (`trick+0x10`: 1 "Nose Press To", 2 "Tail Press To").
    pub press_to: u8,
    /// It lands into a press (`trick_land`'s press, `Rider+0x330`): the
    /// ending "To Nose Press" (1) or "To Tail Press" (2), before "To Rail".
    pub to_press: u8,
}

/// Degrees to the nearest multiple of 180 (halves away from zero).
pub(crate) fn to_half_turns(degrees: i32) -> i32 {
    let rem = degrees % 180;
    if rem < -90 {
        degrees - rem - 180
    } else if rem > 90 {
        degrees - rem + 180
    } else {
        degrees - rem
    }
}

/// The named rotations by half turns (rows; +14 for a spin the positive way
/// or beyond 14) and flips (columns; +5 for a back flip or beyond 5): the
/// table at `0x43CF88`, indices into [`ROTATIONS`].
const ROTATION_TABLE: [[u8; 11]; 29] = {
    let mut t = [[0; 11]; 29];
    let a = [0, 0, 0, 0, 7, 45, 0, 0, 0, 26, 50];
    let b = [0, 0, 0, 19, 7, 45, 0, 0, 38, 26, 50];
    let c = [0, 8, 10, 19, 17, 46, 27, 29, 38, 36, 49];
    let d = [0, 8, 10, 20, 17, 46, 27, 29, 44, 36, 49];
    let e = [0, 9, 11, 20, 18, 47, 28, 30, 44, 37, 48];
    let f = [0, 0, 0, 0, 22, 52, 0, 0, 0, 42, 53];
    let g = [0, 0, 0, 21, 22, 52, 0, 0, 40, 42, 53];
    let h = [0, 13, 14, 21, 23, 51, 32, 33, 40, 43, 54];
    let i = [0, 13, 14, 16, 23, 51, 32, 33, 41, 43, 54];
    let j = [0, 12, 15, 16, 24, 25, 31, 34, 41, 35, 39];
    t[3] = a;
    t[4] = a;
    t[5] = b;
    t[6] = b;
    t[7] = c;
    t[8] = c;
    t[9] = c;
    t[10] = d;
    t[11] = e;
    t[12] = e;
    t[13] = e;
    t[14] = e;
    t[17] = f;
    t[18] = f;
    t[19] = g;
    t[20] = g;
    t[21] = h;
    t[22] = h;
    t[23] = h;
    t[24] = i;
    t[25] = j;
    t[26] = j;
    t[27] = j;
    t[28] = j;
    t
};

/// The words the name is spelled from (`0x43CB40` …).
const RAIL_KINDS: [&str; 6] = ["", "50/50 Rail", "Switch 50/50 Rail", "FS Rail", "BS Rail", "Bonk"];
const RAIL_SPINS: [&str; 11] = ["", "180", "360", "540", "720", "900", "1080", "1260", "1440", "1620", "1800"];
const UBER_GRINDS: [&str; 5] = ["", "Handstand", "Edge Grind", "Butt Stand", "Foot Surf"];
/// The stalls (`0x43CED0`, by word 1 bits 18–19, `trick+0x7C`).
const STALLS: [&str; 3] = ["", "Handplant", "Handspring"];
const PRESSES: [&str; 16] = [
    "", "Nose Press", "Tail Press", "Nose Slide", "Tail Slide", "Nose Butter", "Tail Butter", "Nose Butter the Muffin", "Tail Butter the Muffin",
    "Nose Butter Pressident", "Tail Butter Pressident", "Nose Butter Buddha", "Tail Butter Buddha", "Butter", "Like Butter", "Sweet Butter",
];
const PREFIXES: [&str; 7] = ["", "Switch", "Rail To", "Rail To Switch", "Late", "Nose Press To", "Tail Press To"];
const SIDES: [&str; 3] = ["", "FS", "BS"];
const SPINS: [&str; 15] = ["", "180", "360", "540", "720", "900", "1080", "1260", "1440", "1620", "1800", "1980", "2160", "2340", "2520"];
const FLIP_COUNTS: [&str; 6] = ["", "", "Double", "Triple", "Quad", "5x"];
const FLIP_KINDS: [&str; 5] = ["", "Front Flip", "Back Flip", "Rodeo", "Misty"];
const ROTATIONS: [&str; 55] = [
    "", "???", "Crippler", "Egg Flip", "Mc Twist", "Haakon Flip", "Wetcat", "Full On", "Breakdancer", "Scratch Artist", "Famous", "DJ", "Mindless", "Banzai", "Shiny",
    "Torpedo", "Twister", "Nose Picker", "Horrifying", "Gross", "Backwash", "Ambulance Trip", "Ligament", "Cartilage", "Hospitalized", "Life Insurance", "Tripped Out",
    "Plain Brown Wrapper", "Brown Bag", "Lunch Box", "Grab Bag", "Crippled Squirrel", "Montezuma", "Homesick", "Double Jointed", "Spider", "Chunks", "Heimlich", "Gargle",
    "Sick", "Shell Cracker", "Deathwish", "Iron Lung", "Multiple Fracture", "Roadkill", "Cheesy McQueen", "Disco Dancer", "Bento Box", "Side of Fries", "Washer Drier",
    "Tasty Mix", "Funkadelic", "Dizzy Dene", "Big Toe", "Flip A Nator",
];
const ENDINGS: [&str; 6] = ["", "Air", "To Fakie", "To Rail", "To Nose Press", "To Tail Press"];
/// The named combinations' names (`0x43CF20`): the soundtrack's artists.
const COMBO_NAMES: [&str; 25] = [
    "", "Da Housecat", "Aphrodite", "Thrice", "Swollen Member", "Yellowcard", "Alpine Star", "MxPx", "Ultimate dnL BOOST", "Black Eyed Pea", "Deepsky", "Basement Jaxx",
    "Fischerspooner", "Chemical Brother", "X-Executioner", "Ultimate dnL FlipIt", "Juana's Addicion", "Audio Bully", "Finger 11", "N.E.R.D. Fly or Die", "Overseer",
    "Stoneage", "Autopilot Off", "The Automator", "Placebo",
];

/// The named combinations (`0x43D208`, 16 bytes each): (name, bonus points,
/// side, spin, flips, flip kind, spin with flips, first grab, second grab).
const COMBOS: [(u32, u32, [u32; 7]); 24] = [
    (1, 10000, [1, 3, 0, 0, 0, 37, 0]),
    (2, 10000, [0, 0, 3, 2, 0, 38, 0]),
    (3, 10000, [1, 0, 1, 3, 4, 39, 0]),
    (4, 10000, [2, 4, 0, 0, 0, 40, 0]),
    (5, 10000, [2, 5, 0, 0, 0, 43, 0]),
    (6, 20000, [1, 0, 2, 2, 3, 44, 0]),
    (7, 10000, [0, 0, 1, 2, 0, 7, 45]),
    (8, 20000, [1, 0, 1, 3, 4, 46, 0]),
    (9, 10000, [2, 5, 0, 0, 0, 49, 0]),
    (10, 10000, [1, 5, 0, 0, 0, 50, 4]),
    (11, 20000, [2, 0, 1, 4, 5, 51, 0]),
    (12, 20000, [2, 0, 1, 2, 2, 52, 6]),
    (13, 20000, [0, 0, 2, 2, 0, 55, 5]),
    (14, 30000, [1, 0, 3, 2, 1, 56, 0]),
    (15, 20000, [1, 0, 2, 1, 2, 57, 3]),
    (16, 20000, [2, 4, 0, 0, 0, 3, 58]),
    (17, 10000, [1, 6, 0, 0, 0, 61, 0]),
    (18, 20000, [2, 0, 1, 2, 2, 62, 0]),
    (19, 30000, [1, 0, 1, 4, 4, 63, 7]),
    (20, 30000, [0, 0, 3, 2, 0, 7, 64]),
    (21, 20000, [2, 0, 2, 2, 1, 67, 0]),
    (22, 20000, [0, 0, 2, 2, 0, 68, 30]),
    (23, 20000, [2, 2, 0, 0, 0, 30, 69]),
    (24, 20000, [2, 3, 0, 0, 0, 3, 70]),
];

impl Descriptor {
    /// `0x11A8C8` for a jump: `None` for a plain one (no rotation, no grab).
    pub fn of(j: &Jump) -> Option<Self> {
        let (d, counts) = Self::words(j);
        counts.then_some(d)
    }

    /// `0x11A8C8`'s buffer, written whether or not the jump has a
    /// descriptor (it is cleared first, then filled: `trick_sequence_end`
    /// keeps it as the run's best sequence either way), and whether it has.
    pub fn words(j: &Jump) -> (Self, bool) {
        let spin = if j.switched { -j.spin } else { j.spin };
        let spin = to_half_turns((spin.to_degrees()) as i32);
        let flip = to_half_turns((j.flip.to_degrees()) as i32);
        let flips = (flip / 360).unsigned_abs();
        let half = (spin / 180).unsigned_abs();
        let grabs = j.grabs.len().min(3);
        // Each flip with three half turns of its own is corked.
        let (mut corks, mut left, mut h) = (0, flips, half);
        while left > 0 {
            left -= 1;
            if h <= 2 {
                break;
            }
            corks += 1;
            h -= 3;
        }
        let row = if spin > 0 || half > 14 { half + 14 } else { half };
        let col = if flip < 0 || flips > 5 { flips + 5 } else { flips };
        let mut w = [0u32; 2];
        let prefix = if j.press_to != 0 {
            4 + u32::from(j.press_to)
        } else if j.rail_to {
            if j.switched { 3 } else { 2 }
        } else if j.late {
            4
        } else if j.switched {
            1
        } else {
            0
        };
        w[0] |= prefix << 7;
        if row > 28 || col > 10 {
            return (Descriptor([1 << 22, 0]), true);
        }
        let rotation = u32::from(ROTATION_TABLE[row as usize][col as usize]);
        w[0] |= rotation << 22;
        let mut with_flips = rotation != 0;
        if rotation == 0 {
            if half > 0 {
                let side = if spin < 1 { 1 } else { 2 };
                w[0] |= side << 10;
            }
            if flips == 0 {
                w[0] |= (half & 0xF) << 12;
            }
            w[0] |= (flips & 7) << 16;
            if flips > 0 {
                let kind = match (corks >= 1 && corks == flips, j.flip > 0.0) {
                    (false, true) => 1,
                    (false, false) => 2,
                    (true, false) => 3,
                    (true, true) => 4,
                };
                w[0] |= kind << 19;
                with_flips = true;
            }
        }
        if with_flips && flips > 0 && half != flips * 3 && half < 15 {
            w[0] |= half << 28;
        }
        // The ending, then the grabs.
        let plain = rotation == 0 && (corks == 0 || w[0] >> 28 != 0);
        let mut grabs_too = true;
        // Into a press, then on to a rail, else by the plain jump
        // (`trick_descriptor`, `0x11AFEC`).
        if j.to_press == 1 {
            w[1] |= 4 << 24;
        } else if j.to_press == 2 {
            w[1] |= 5 << 24;
        } else if j.to_rail {
            w[1] |= 3 << 24;
        } else if plain {
            if j.landed_switch && !j.switched {
                w[1] |= 2 << 24;
            } else if half == 0 && flips == 0 {
                if grabs < 1 {
                    grabs_too = false;
                } else {
                    w[1] |= 1 << 24;
                }
            }
        }
        if grabs_too && grabs > 0 {
            w[1] |= (j.grabs[0] as u32 & 0x7F) << 3;
            match grabs {
                1 => {}
                2 => w[1] |= 0x400 | (j.grabs[1] as u32 & 0x7F) << 11,
                _ => w[1] |= 0xC00,
            }
        }
        (Descriptor(w), half > 0 || flips > 0 || grabs > 0)
    }

    /// A rail's descriptor (`trick_descriptor`, its rail branch): the grind
    /// stance it ended in (`trick+0x20`: 1 "50/50 Rail", 2 "Switch 50/50
    /// Rail", the two swapped for a goofy rider, 3 "FS Rail", 4 "BS Rail") and
    /// the rail spins' half turns (the total negated if it started switch),
    /// or "Bonk" for 50 cm or less.
    pub fn rail(kind: u8, spin: f32, dist: f32, goofy: bool, switched: bool) -> Self {
        if dist <= 50.0 {
            return Descriptor([5, 0]);
        }
        let spin = if switched { -spin } else { spin };
        let half = (to_half_turns(spin.to_degrees() as i32) / 180).unsigned_abs().min(10);
        let kind = match (kind, goofy) {
            (1, true) => 2,
            (2, true) => 1,
            (k, _) => u32::from(k),
        };
        Descriptor([kind & 7 | (half & 0xF) << 3, 0])
    }

    /// An Uber grind's descriptor (`trick_descriptor`, `trick+0x70` set): the
    /// rail's kind (the grind stance it started from) and the trick: 1
    /// "Handstand", 2 "Edge Grind", 3 "Butt Stand", 4 "Foot Surf".
    /// With a stall's kind (`trick+0x7C`: 1 Handplant, 2 Handspring) in
    /// word 1 bits 18–19 (`trick_descriptor`'s end).
    pub fn with_stall(self, kind: u8) -> Self {
        let [w0, w1] = self.0;
        Descriptor([w0, (w1 & !(3 << 18)) | (u32::from(kind) & 3) << 18])
    }

    pub fn uber_grind(stance: u8, kind: u8) -> Self {
        Descriptor([u32::from(stance) & 7, u32::from(kind) & 7])
    }

    /// A press's descriptor (`trick_descriptor`, its press branch): by its
    /// pivots' half turns h and the time t pressed: "Nose Press"/"Tail
    /// Press" (on a rail "Nose Slide"/"Tail Slide", "180" with one pivot);
    /// one pivot and 3 s or more, the butters by time; two pivots or more
    /// "Butter", six "Like Butter", twelve "Sweet Butter".
    pub fn press(kind: u8, spin: f32, time: f32, rail: bool) -> Self {
        let half = (to_half_turns(spin.to_degrees() as i32) / 180).unsigned_abs();
        let nose = kind == 1;
        let word = if half < 2 && !(half == 1 && time >= 3.0) {
            let word = match (nose, rail) {
                (true, false) => 1,
                (false, false) => 2,
                (true, true) => 3,
                (false, true) => 4,
            };
            return Descriptor([(half.min(10) & 0xF) << 3, word << 20]);
        } else if half < 2 {
            let step = if time >= 12.0 { 6 } else if time >= 9.0 { 4 } else if time >= 6.0 { 2 } else { 0 };
            5 + step + u32::from(!nose)
        } else if half < 12 {
            if half > 5 { 14 } else { 13 }
        } else {
            15
        };
        Descriptor([0, word << 20])
    }

    /// `trick_named_combo`: a named combination's bonus points, if the jump
    /// is one, the descriptor then holding only its name.
    pub fn named_combo(&mut self) -> u32 {
        let [w0, w1] = self.0;
        let fields = [w0 >> 10 & 3, w0 >> 12 & 0xF, w0 >> 16 & 7, w0 >> 19 & 7, w0 >> 28, w1 >> 3 & 0x7F, w1 >> 11 & 0x7F];
        match COMBOS.iter().find(|c| c.2 == fields) {
            Some(&(name, points, _)) => {
                self.0 = [0, name << 27];
                points
            }
            None => 0,
        }
    }

    /// A descriptor holding only a named combination's name (its id in
    /// the high word's top five bits), as the career stats spell it.
    pub fn combo(id: u32) -> Self {
        Descriptor([0, (id & 0x1F) << 27])
    }

    /// `trick_named_combo_name` (`0x116E08`): the descriptor of the named
    /// combination `id`'s parts (side, spin, flips, flip kind, spin with
    /// flips, the first grab and, with a second, the grab bit), to spell;
    /// none for an id not in the table.
    pub fn combo_parts(id: u32) -> Option<Self> {
        let &(_, _, [side, spin, flips, kind, with, g1, g2]) = COMBOS.iter().find(|c| c.0 == id)?;
        let w0 = (side & 3) << 10 | (spin & 0xF) << 12 | (flips & 7) << 16 | (kind & 7) << 19 | (with & 0xF) << 28;
        let mut w1 = (g1 & 0x7F) << 3 | (g2 & 0x7F) << 11;
        if g2 & 0x7F != 0 {
            w1 |= 1 << 10;
        }
        Some(Descriptor([w0, w1]))
    }

    /// The name as the game spells it (`0x116950`).
    pub fn name(&self) -> String {
        let [w0, w1] = self.0;
        let word = |table: &[&'static str], i: u32| table.get(i as usize).copied().unwrap_or("");
        let parts = [
            word(&RAIL_KINDS, w0 & 7),
            word(&RAIL_SPINS, w0 >> 3 & 0xF),
            word(&PREFIXES, w0 >> 7 & 7),
            word(&SIDES, w0 >> 10 & 3),
            word(&SPINS, w0 >> 12 & 0xF),
            word(&FLIP_COUNTS, w0 >> 16 & 7),
            word(&FLIP_KINDS, w0 >> 19 & 7),
            word(&ROTATIONS, w0 >> 22 & 0x3F),
            word(&SPINS, w0 >> 28),
            word(&NAMES, w1 >> 3 & 0x7F),
            if w1 >> 10 & 1 != 0 { "To Late" } else { "" },
            word(&NAMES, w1 >> 11 & 0x7F),
            word(&UBER_GRINDS, w1 & 7),
            word(&STALLS, w1 >> 18 & 3),
            word(&PRESSES, w1 >> 20 & 0xF),
            word(&ENDINGS, w1 >> 24 & 7),
            word(&COMBO_NAMES, w1 >> 27),
        ];
        parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{PI, TAU};

    fn name(spin: f32, flip: f32, grabs: &[usize]) -> String {
        Descriptor::of(&Jump { spin, flip, grabs, ..Jump::default() }).map_or("Air".into(), |d| d.name())
    }

    #[test]
    fn presses_are_named_by_pivots_and_time() {
        assert_eq!(Descriptor::press(1, 0.0, 2.0, false).name(), "Nose Press");
        assert_eq!(Descriptor::press(2, 0.0, 2.0, true).name(), "Tail Slide");
        assert_eq!(Descriptor::press(1, PI, 1.0, false).name(), "180 Nose Press");
        assert_eq!(Descriptor::press(2, PI, 7.0, false).name(), "Tail Butter the Muffin");
        assert_eq!(Descriptor::press(1, 3.0 * TAU, 7.0, false).name(), "Like Butter");
        assert_eq!(Descriptor::uber_grind(3, 1).name(), "FS Rail Handstand");
        let after = Descriptor::of(&Jump { spin: PI, press_to: 2, ..Jump::default() }).unwrap();
        assert_eq!(after.name(), "Tail Press To BS 180");
        // Landed into a press, on the snow or a rail: the press's ending.
        let into = Descriptor::of(&Jump { spin: PI, to_press: 1, ..Jump::default() }).unwrap();
        assert_eq!(into.name(), "BS 180 To Nose Press");
        let slide = Descriptor::of(&Jump { grabs: &[4], to_press: 2, to_rail: true, ..Jump::default() }).unwrap();
        assert_eq!(slide.name(), "Method To Tail Press");
    }

    #[test]
    fn rails_are_named_by_stance_and_spins() {
        assert_eq!(Descriptor::rail(1, 0.0, 500.0, false, false).name(), "50/50 Rail");
        assert_eq!(Descriptor::rail(1, PI, 500.0, true, false).name(), "Switch 50/50 Rail 180");
        assert_eq!(Descriptor::rail(4, -TAU, 500.0, false, false).name(), "BS Rail 360");
        assert_eq!(Descriptor::rail(3, 0.0, 40.0, false, false).name(), "Bonk");
        let after = Descriptor::of(&Jump { spin: PI, rail_to: true, ..Jump::default() }).unwrap();
        assert_eq!(after.name(), "Rail To BS 180");
        let on = Descriptor::of(&Jump { grabs: &[4], to_rail: true, ..Jump::default() }).unwrap();
        assert_eq!(on.name(), "Method To Rail");
    }

    #[test]
    fn jumps_are_named_as_the_game_names_them() {
        assert_eq!(name(PI, 0.0, &[]), "BS 180");
        assert_eq!(name(-3.0 * PI, 0.0, &[4]), "FS 540 Method");
        assert_eq!(name(0.0, TAU, &[]), "Front Flip");
        assert_eq!(name(0.0, -2.0 * TAU, &[]), "Double Back Flip");
        // Four flips with a 540 the other way is a named rotation.
        assert_eq!(name(-3.0 * PI, 4.0 * TAU, &[]), "Full On 540");
        assert_eq!(name(0.0, 0.0, &[4, 3]), "Method To Late Indy Air");
        assert_eq!(name(0.0, 0.0, &[]), "Air");
        let late = Descriptor::of(&Jump { spin: TAU, late: true, ..Jump::default() }).unwrap();
        assert_eq!(late.name(), "Late BS 360");
    }

    #[test]
    fn a_named_combination_pays_and_takes_the_name() {
        // FS 540 with G-Money (trick 37).
        let mut d = Descriptor::of(&Jump { spin: -3.0 * PI, grabs: &[37], ..Jump::default() }).unwrap();
        assert_eq!(d.named_combo(), 10000);
        assert_eq!(d.name(), "Da Housecat");
        assert_eq!(Descriptor::combo(1).name(), "Da Housecat");
        // Its parts spell the jump it names.
        let parts = Descriptor::combo_parts(1).unwrap();
        let mut again = parts;
        assert_eq!(again.named_combo(), 10000);
        assert!(!parts.name().is_empty());
        assert!(Descriptor::combo_parts(25).is_none());
    }
}
