//! The front end's 3D rider views (`docs/code/frontend.md`, *The 3D rider
//! view*): two inline at the FEModule's `+0xB0` (0xCE0 bytes each,
//! `0x1A03F8`), one per player, each a character's model in its outfit, its
//! anim controller and where the screen showing it puts the rider and its
//! board; and the front end's camera (the FEModule's view, `+0x10`), which
//! those screens aim with `cam_object_look_at`. This is their state and the
//! screens' poses as the game's code has them; `ssx3-game`'s
//! `rider_view.rs` loads the models, plays the anims and draws them into the
//! UI's layer 21 (`femodule_draw`).
//!
//! Places are the game's (cm, Z up), quaternions stored x, y, z, w (read in
//! PCSX2: the character select's camera quaternion (0, 0, 0.707, 0.707)).

use std::collections::BTreeMap;

use crate::charequip::Wardrobe;
use crate::outfit_cache::OutfitCache;

/// A point and a quaternion (x, y, z, w), as the views keep them.
pub type Place = ([f32; 3], [f32; 4]);

/// The identity quaternion.
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Degrees to radians (gp−0x5A14, `0x49D05C`; the shop's `0x49D0F0`).
const DEG: f32 = 0.017_453_294;

/// The product `a ⊗ b` (the VU code the poses build their quaternions
/// with: the running one times each axis's turn, `acc ⊗ new`; checked
/// against the board's quaternion read in PCSX2 in Equip Gear).
pub fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx, aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz]
}

/// A turn about a unit axis by twice `half` (`math_sincos` of the half
/// angle times the axis, its cosine the w).
fn turn(axis: [f32; 3], half: f32) -> [f32; 4] {
    let (s, c) = half.sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];

/// The poses' quaternion: the identity turned about X, then Y, then Z, by
/// those half angles (the axes at `0x4FEB40`, `0x4FEB50`, `0x4FEB60`).
fn xyz(hx: f32, hy: f32, hz: f32) -> [f32; 4] {
    qmul(qmul(qmul(IDENTITY, turn(X, hx)), turn(Y, hy)), turn(Z, hz))
}

/// The front end's camera (the FEModule's view `+0x10`): its eye, the point
/// `cam_object_look_at` (`0x15E0C0`) aims it at (no roll, Z up), and its
/// field of view, the horizontal half angle (`render_set_projection`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Camera {
    pub eye: [f32; 3],
    /// None while only `femodule_load`'s view is set (the eye (0, 0, −195)
    /// and the quaternion (0, 1, 0, 1), which no screen with a rider keeps).
    pub target: Option<[f32; 3]>,
    pub fov: f32,
}

/// The fov the screens with a rider set (gp−0x5A28, gp−0x5A0C, `0x49D0FC`).
pub const FOV: f32 = 0.436_332_35;
/// Its near and far planes (`femodule_base_new`'s `cam_view_setup`).
pub const NEAR: f32 = 5.0;
pub const FAR: f32 = 5000.0;

/// What a view's anim controller is asked to do (`anim_controller_reset`,
/// `anim_play_id(−1, …, id, 0)`: the record's blend), in order; the game's
/// side plays them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AnimCmd {
    Reset,
    Play(u16),
}

/// The anims the views play (`0x1B2` the character's gear cycle, `0x1B3`
/// its select anim, `0x1B4` the uber screen's idle; `0x71`–`0x9E` the uber
/// tricks).
pub const GEAR: u16 = 0x1B2;
pub const SELECT: u16 = 0x1B3;
pub const IDLE: u16 = 0x1B4;

/// A view (0xCE0 bytes, `0x19E408`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct View {
    /// `+0x00` the character in (−1 none; 10 and up draw nothing), `+0x10`
    /// the flag it was asked with.
    pub character: i32,
    pub flag: bool,
    /// `+0xC24`, `+0xC28`: the character asked for and its flag.
    pub asked: (i32, bool),
    /// `+0xCD4`: the frame after which the asked character is swapped in
    /// (−1 none: `0x19E5C0` sets the graphics manager's frame + 4).
    pub swap_at: i32,
    /// `+0xCBC`, `+0xCB8`, `+0xCB4`, `+0xCC0`: the load's steps done
    /// (`rider_view_tick`).
    pub stages: Stages,
    /// The times a model was built (`rider_view_load`), for the drawing
    /// side to build it again.
    pub built: u32,
    /// `+0xCC4` shown once loaded, `+0xCC8` shown (`0x19E570`).
    pub want_shown: bool,
    pub shown: bool,
    /// `+0xC2C`: the UI layer it draws in, −1 the module's (21).
    pub layer: i32,
    /// `+0xCCC`: the uber trick screen's preview (the board on the rider).
    pub preview: bool,
    /// `+0xCD0`: set while a trick is focused on the uber trick screen,
    /// which picks the light set (`rider_view_draw`).
    pub trick_focus: bool,
    /// `+0xC1C`, `+0xC20`: the rider's front-end line to say at the
    /// character setup's next pose (Equip Gear left; a character chosen).
    pub line_equip: bool,
    pub line_chosen: bool,
    /// `+0xC30`, `+0xC40` the rider's place and quaternion (`0x19F420`),
    /// `+0xC50`, `+0xC60` the board's (`0x19F580`).
    pub rider: Place,
    pub board: Place,
    /// `+0x14`: posed (`rider_view_pose`), which the draw waits for.
    pub posed: bool,
    /// The outfit its record wears (`charsave_record`'s, flag 0x10), as
    /// the model was dressed (`0x19FF38`, again by `0x19FC18`); and how
    /// many times it was dressed again.
    pub outfit: Vec<i16>,
    pub dressed: u32,
    /// The controller's asks since last taken, and the ticks it is to be
    /// stepped (`anim_controller_tick(1, …)` each `rider_view_tick` while
    /// shown).
    pub anims: Vec<AnimCmd>,
    pub steps: u32,
    /// The index table's entries for this view (gp−0x1784, `boltidx_*`):
    /// per record item, the outfit cache's entry holding its part file and
    /// its texture file, while asked for and not yet taken in.
    pub part_files: BTreeMap<i16, usize>,
    pub texture_files: BTreeMap<i16, usize>,
}

impl Default for View {
    fn default() -> View {
        let rest = ([0.0; 3], IDENTITY);
        View {
            character: -1,
            flag: false,
            line_equip: false,
            line_chosen: false,
            asked: (-1, false),
            swap_at: -1,
            stages: Stages::default(),
            built: 0,
            want_shown: false,
            shown: false,
            layer: -1,
            preview: false,
            trick_focus: false,
            rider: rest,
            board: rest,
            posed: false,
            outfit: Vec::new(),
            dressed: 0,
            anims: Vec::new(),
            steps: 0,
            part_files: BTreeMap::new(),
            texture_files: BTreeMap::new(),
        }
    }
}

/// A view's load, step by step (`rider_view_tick` `0x19F170`, one step a
/// tick): the outfit's models (`+0xCBC`, `rider_view_load_models`
/// `0x1A0138`), its textures (`+0xCB8`, `rider_view_load_textures`
/// `0x19FD90`) with the anim controller made the same tick (`+0xCB4`,
/// `rider_view_anim_setup` `0x19EDB8`), then the slots dressed (`+0xCC0`,
/// `rider_view_dress_slots` `0x19F7B8`). The models' and textures' steps
/// wait until the outfit cache holds every file they need (`0x19E270`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stages {
    pub models: bool,
    pub textures: bool,
    pub anims: bool,
    pub slots: bool,
}

impl View {
    /// The model in and ready (`+0x00` below 10, `+0xCB8` and `+0xCB4`).
    pub fn ready(&self) -> bool {
        (0..10).contains(&self.character) && self.stages.textures && self.stages.anims
    }

    /// Loaded as `0x19E570` asks: `+0xCC0`, `+0xCB8` and `+0xCB4`.
    pub fn loaded(&self) -> bool {
        self.stages.slots && self.stages.textures && self.stages.anims
    }

    /// The anim controller reset and `id` played (`anim_controller_reset`,
    /// `anim_play_id`), when there is one (`+0x0C`).
    fn restart(&mut self, id: u16) {
        if self.stages.anims {
            self.anims.push(AnimCmd::Reset);
            self.anims.push(AnimCmd::Play(id));
        }
    }

    /// `rider_view_tick` (`0x19F170`): a pending swap, once the frame
    /// counter passes `+0xCD4`, loads the character asked for
    /// ([`View::load`]); otherwise, for a character (below 10), the load's
    /// next step ([`Stages`]: the models and the textures each once the
    /// outfit cache holds their files), the last also showing the view if
    /// it was to be. Then, when shown, the controller stepped by 1 and its
    /// ends run, the pose, the emitters.
    fn tick(&mut self, frame: i32, cache: &mut OutfitCache, w: &Wardrobe) {
        if self.swap_at >= 0 {
            if self.swap_at < frame {
                self.swap_at = -1;
                let (c, flag) = self.asked;
                self.load(c, flag, cache, w);
            }
        } else {
            if !(0..10).contains(&self.character) {
                return;
            }
            self.step(cache);
        }
        if self.shown {
            self.steps += 1;
            self.posed = true;
        }
    }

    /// The character as the cache counts it.
    fn cache_character(&self) -> usize {
        usize::try_from(self.character).unwrap_or(0)
    }

    /// `rider_view_load_models` (`0x1A0138`, `+0xCBC`) and
    /// `rider_view_load_textures` (`0x19FD90`, `+0xCB8`): once the cache
    /// holds every file of the kind asked for, each taken in (attached,
    /// uploaded) and given back.
    fn take_in(&mut self, cache: &mut OutfitCache, textures: bool) -> bool {
        let c = self.cache_character();
        let files = if textures { &mut self.texture_files } else { &mut self.part_files };
        if !files.values().all(|&e| cache.ready(c, e)) {
            return false;
        }
        for (_, e) in std::mem::take(files) {
            cache.release(c, e);
        }
        true
    }

    /// One step of the load (the middle of `rider_view_tick`).
    fn step(&mut self, cache: &mut OutfitCache) {
        if !self.stages.models {
            // `rider_view_load_models`: the outfit's model files, attached.
            self.stages.models = self.take_in(cache, false);
            return;
        }
        if !self.stages.textures {
            // `rider_view_load_textures`; the controller made with it
            // (`rider_view_anim_setup`: the rider's mapping, the view its
            // owner, 0x1B2 played).
            if self.take_in(cache, true) {
                self.stages.textures = true;
                if !self.stages.anims {
                    self.stages.anims = true;
                    self.anims.push(AnimCmd::Reset);
                    self.anims.push(AnimCmd::Play(GEAR));
                }
            }
            return;
        }
        let st = &mut self.stages;
        if !st.anims || st.slots {
            return;
        }
        // `rider_view_dress_slots`: the worn items' slots on; shown if it
        // was to be.
        st.slots = true;
        self.shown = self.want_shown || self.shown;
        self.want_shown = false;
    }

    /// `rider_view_release_files` (`0x19ECA0`, from `rider_view_reset`):
    /// every file still asked for given back.
    fn release_files(&mut self, cache: &mut OutfitCache) {
        let c = self.cache_character();
        for (_, e) in std::mem::take(&mut self.part_files).into_iter().chain(std::mem::take(&mut self.texture_files)) {
            cache.release(c, e);
        }
    }

    /// `rider_view_ask_models` (`0x19FF38`): without the flag, the files of
    /// items no longer worn given back; then each record item not asked for
    /// (every one with the flag, else those worn) whose Bolt item has a
    /// part file asks the cache for it (kind 8, asynchronously, ordered by
    /// the queue), the models' and anims' steps cleared; the queue sorted.
    fn ask_models(&mut self, cache: &mut OutfitCache, w: &Wardrobe) {
        let (c, c8) = (self.cache_character(), u8::try_from(self.character).unwrap_or(0));
        let record = w.states(c8).to_vec();
        if !self.flag {
            for &(id, state) in &record {
                if state & 0x10 == 0
                    && let Some(e) = self.part_files.remove(&id)
                {
                    cache.release(c, e);
                }
            }
        }
        let size = |n: &str| w.size_of(n);
        for &(id, state) in &record {
            if self.part_files.contains_key(&id) || !(self.flag || state & 0x10 != 0) {
                continue;
            }
            let Some(file) = w.bolt.as_ref().and_then(|b| b.item(c8, id)).map(|i| i.model_path.clone()).filter(|p| !p.is_empty()) else { continue };
            if let Some(e) = cache.request(c, &file, 8, true, true, &size) {
                self.part_files.insert(id, e);
            }
            self.stages.models = false;
            self.stages.anims = false;
        }
        cache.queue(c, 8, &size);
    }

    /// The textures asked for of the record's items, by their names with
    /// the worn items' filled in (`bolt_texture_name`), kind 0xB:
    /// with `all` every board texture (kind 6;
    /// `rider_view_ask_all_textures` `0x19E828`), else the worn ones
    /// (`rider_view_ask_worn_textures` `0x19FC18`).
    fn ask_textures(&mut self, cache: &mut OutfitCache, w: &Wardrobe, all: bool) {
        let (c, c8) = (self.cache_character(), u8::try_from(self.character).unwrap_or(0));
        let Some(bolt) = w.bolt.clone() else { return };
        let record = w.states(c8);
        let worn = |id: i16| record.iter().any(|&(i, s)| i == id && s & 0x10 != 0);
        let size = |n: &str| w.size_of(n);
        for item in bolt.items_of(c8) {
            if self.texture_files.contains_key(&item.id) || !record.iter().any(|&(i, _)| i == item.id) {
                continue;
            }
            let wanted = if all { item.texture_type == 6 } else { worn(item.id) };
            if !wanted {
                continue;
            }
            if let Some(name) = bolt.texture_name(item, worn)
                && let Some(e) = cache.request(c, &name, 0xB, true, true, &size)
            {
                self.texture_files.insert(item.id, e);
            }
        }
    }

    /// `rider_view_ask_worn_textures` (`0x19FC18`): the textures asked for
    /// before given back but those of kind 6 (`rider_view_drop_models`
    /// `0x19FAB0`), the textures' and the slots' steps cleared, the worn
    /// items' textures asked for and the queue sorted.
    fn ask_worn_textures(&mut self, cache: &mut OutfitCache, w: &Wardrobe) {
        let (c, c8) = (self.cache_character(), u8::try_from(self.character).unwrap_or(0));
        if let Some(bolt) = w.bolt.clone() {
            for item in bolt.items_of(c8) {
                if item.texture_type != 6
                    && let Some(e) = self.texture_files.remove(&item.id)
                {
                    cache.release(c, e);
                }
            }
        }
        self.stages.textures = false;
        self.stages.slots = false;
        self.ask_textures(cache, w, false);
        cache.queue(c, 0xB, &|n| w.size_of(n));
    }

    /// `rider_view_load` (`0x19E998`): nothing for the character and flag
    /// in; else the files still asked for given back (`rider_view_reset`),
    /// the view shown once loaded if it was or was to be, the steps
    /// cleared, the model built and its outfit asked for (the part files,
    /// with the flag every owned item's and every board texture, then the
    /// worn textures), then `rider_view_tick` at once (the first step).
    fn load(&mut self, character: i32, flag: bool, cache: &mut OutfitCache, w: &Wardrobe) {
        if self.character == character && self.flag == flag {
            return;
        }
        if self.character >= 0 {
            self.release_files(cache);
        }
        self.want_shown = self.want_shown || self.shown;
        self.shown = false;
        self.posed = false;
        self.stages = Stages::default();
        self.asked = (-1, false);
        self.character = character;
        self.flag = flag;
        self.outfit = u8::try_from(character).map(|c| w.worn_items(c)).unwrap_or_default();
        self.built += 1;
        if (0..10).contains(&self.character) {
            self.ask_models(cache, w);
            if flag {
                self.ask_textures(cache, w, true);
            }
            self.ask_worn_textures(cache, w);
            self.step(cache);
        }
    }

    /// `0x19E570`: hidden (both flags cleared), or shown at once when
    /// loaded and no swap is pending, else once it is.
    pub fn show(&mut self, on: bool) {
        if !on {
            self.want_shown = false;
            self.shown = false;
        } else if self.loaded() && self.swap_at < 0 {
            self.shown = true;
        } else {
            self.want_shown = true;
        }
    }

    /// `0x19F420`, `0x19F580`.
    fn set_place(&mut self, p: Place) {
        self.rider = p;
    }
}

/// The character select's (`+0x54` the anim to start, `+0x58`, `+0x5C`,
/// `+0x60` the zoom, height and turn
/// the right stick gives, `+0x80` the view on) and the character setup's
/// and rider details' (`+0x48` the select anim to play, `+0x4C` the view
/// on) fields the poses read, per player; the uber trick screen's `+0x48`
/// (the view set up).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScreenFlags {
    pub select_anim: bool,
    pub select_turn: f32,
    /// `+0x58`, `+0x5C`: the select's zoom and height, which the right
    /// stick and the shoulders move (`fe_charselect_input`) but its pose
    /// doesn't read.
    pub select_zoom: f32,
    pub select_height: f32,
    pub select_on: bool,
    pub setup_play: bool,
    pub setup_on: bool,
    pub uber_ready: bool,
}

/// The outfit shop's view fields (`cFEStateCharEquip` `+0xAA4`…`+0xAE0`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EquipPose {
    /// `+0xAA4`, `+0xAA8`: the zoom and height the right stick gives
    /// (`fe_charequip_input`; the setup's 0 and −1); `+0xAAC` its turn.
    pub zoom: f32,
    pub height: f32,
    pub turn: f32,
    /// `+0xAB0`: the board's spin (degrees, a degree a tick).
    pub spin: f32,
    /// `+0xAC0` the rider's place, `+0xAD0` the board's.
    pub rider: [f32; 3],
    pub board: [f32; 3],
    /// `+0xAE0`: 1 at home, 3 the board coming in (the boards' folder
    /// opened), 2 in, 4 going back.
    pub mode: u32,
}

/// The board's place at home (gp−0x59B0, gp−0x59AC; `0x49D0D0`, `0x49D0E4`).
const EQUIP_BOARD: [f32; 3] = [265.75, -1073.5, -232.0];
/// The rider's and the board's places with the boards' folder open
/// (`0x49D0D8`, `0x49D0DC`).
const EQUIP_RIDER_OUT: [f32; 3] = [-250.0, -650.0, -215.0];
const EQUIP_BOARD_IN: [f32; 3] = [-100.0, 45.0, 15.0];
/// The share of the way gone a tick (`0x49D0E0`, `0x49D0EC`), which is also
/// the squared distance that counts as there.
const EQUIP_RATE: f32 = 0.2;
/// The board's turns about Z and Y (half angles, `0x49D0F4`, `0x49D0F8`).
const EQUIP_BOARD_Z: f32 = 2.138_028_6;
const EQUIP_BOARD_Y: f32 = 2.792_527_2;

impl Default for EquipPose {
    /// `fe_charequip_new` (`0x198DF0`).
    fn default() -> EquipPose {
        EquipPose { zoom: 0.0, height: -1.0, turn: 0.0, spin: 0.0, rider: [-105.0, -100.0, -80.0], board: EQUIP_BOARD, mode: 1 }
    }
}

/// The two views, the camera and the screens' fields.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Views {
    pub views: [View; 2],
    pub camera: Camera,
    /// The graphics manager's frame counter (`+0x394`), a frame a tick.
    pub frame: i32,
    pub flags: [ScreenFlags; 2],
    pub equip: [EquipPose; 2],
    /// The riders' front-end lines asked for (`rider_view_speak`): the
    /// character and whether Equip Gear's (`0x2A14A0`, else `0x2A13D8`),
    /// for the sound to take.
    pub lines: Vec<(i32, bool)>,
}

impl Default for Views {
    fn default() -> Views {
        Views {
            views: [View::default(), View::default()],
            camera: Camera { eye: [0.0, 0.0, -195.0], target: None, fov: FOV },
            frame: 0,
            flags: [ScreenFlags::default(); 2],
            equip: [EquipPose::default(); 2],
            lines: Vec::new(),
        }
    }
}

/// `p + (to − p) × f` each axis, and whether `p` was within the squared
/// distance `f` of `to` before the step (the shop's tests).
fn approach(p: &mut [f32; 3], to: [f32; 3], f: f32) -> bool {
    let d = [to[0] - p[0], to[1] - p[1], to[2] - p[2]];
    for k in 0..3 {
        p[k] += d[k] * f;
    }
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < f
}

impl Views {
    fn view(&mut self, player: u8) -> &mut View {
        &mut self.views[usize::from(player.min(1))]
    }

    /// `cam_object_look_at` and the fov after it.
    fn look(&mut self, eye: [f32; 3], at: [f32; 3], fov: f32) {
        self.camera = Camera { eye, target: Some(at), fov };
    }

    /// `fe_views_set_character` (`0x1A0540` → `0x19E5C0`): the character
    /// asked for; another than the one in is swapped in four frames on
    /// (or with the swap already pending, when it comes), the view hidden
    /// till then and shown again once loaded if it was; the same one asked
    /// again, when ready, cancels a pending swap and is shown if it was to
    /// be.
    pub fn set_character(&mut self, player: u8, character: i32, flag: bool) {
        let frame = self.frame;
        let v = self.view(player);
        v.asked = (character, flag);
        // The same character: kept, unless asked with the flag where it
        // was in without (that reloads it, as another character).
        if v.character == character && (v.flag || !flag) {
            if v.ready() {
                v.swap_at = -1;
                v.shown = v.shown || v.want_shown;
                v.want_shown = false;
            }
        } else if v.swap_at < 0 {
            v.swap_at = frame + 4;
            v.want_shown = v.shown;
            v.shown = false;
        }
    }

    /// `0x1A05A8`: a player's view shown or hidden.
    pub fn show(&mut self, player: u8, on: bool) {
        self.view(player).show(on);
    }

    /// `rider_views_tick` (`0x1A0640`) for both, after the UI's tick and
    /// the outfit cache's (`rider_view_tick` each), over the records and
    /// the cache.
    pub fn tick(&mut self, cache: &mut OutfitCache, w: &Wardrobe) {
        self.frame += 1;
        let frame = self.frame;
        for v in &mut self.views {
            v.tick(frame, cache, w);
        }
    }

    /// The anims asked for and the steps, since last taken.
    pub fn take_anims(&mut self, player: u8) -> (Vec<AnimCmd>, u32) {
        let v = self.view(player);
        (std::mem::take(&mut v.anims), std::mem::take(&mut v.steps))
    }

    // The character select.

    /// `fe_charselect_new` (`0x181100`) and `fe_charselect_setup`
    /// (`0x1811B8`): the anim to start; the camera from (0, 200, 0) at the
    /// origin; the view hidden, `+0x80` on, the turn and zoom 0, the height
    /// −1.
    pub fn select_setup(&mut self, player: u8, made: bool) {
        let f = &mut self.flags[usize::from(player.min(1))];
        if made {
            f.select_anim = true;
        }
        f.select_on = true;
        (f.select_turn, f.select_zoom, f.select_height) = (0.0, 0.0, -1.0);
        self.look([0.0, 200.0, 0.0], [0.0; 3], FOV);
        self.show(player, false);
    }

    /// `fe_charselect_start` (`0x181378`): the view on the menu's first
    /// character (the code reads the table's first entry, `0x440B68`,
    /// whichever it found), the preview off, the pose.
    pub fn select_start(&mut self, player: u8, first: i32) {
        self.set_character(player, first, false);
        self.view(player).preview = false;
        self.select_update(player);
    }

    /// `fe_charselect_input` (`0x1814C0`, the state's `+0x44`): the turn,
    /// zoom and height ([`crate::ui::Cam::apply`]); whether it took the
    /// input.
    pub fn select_input(&mut self, player: u8, cam: &crate::ui::Cam) -> bool {
        let f = &mut self.flags[usize::from(player.min(1))];
        cam.apply(&mut f.select_turn, &mut f.select_zoom, &mut f.select_height)
    }

    /// `fe_charequip_input` (`0x199A70`, the state's `+0x44`): while
    /// equipping (`+0xC8` not 1) with the view at home or going back
    /// (`+0xAE0` 1 or 4), the turn, zoom and height
    /// ([`crate::ui::Cam::apply`]); whether it took the input.
    pub fn equip_input(&mut self, player: u8, buy: bool, cam: &crate::ui::Cam) -> bool {
        let e = &mut self.equip[usize::from(player.min(1))];
        if buy || !matches!(e.mode, 1 | 4) {
            return false;
        }
        cam.apply(&mut e.turn, &mut e.zoom, &mut e.height)
    }

    /// `fe_charselect_view_update` (`0x181F60`), each update while `+0x80`
    /// and the view is ready: the rider at (136, −250, −82) turned by the
    /// turn + 100° about Z, the board out of sight at (0, 10000, 0) with the
    /// same quaternion; anim 0x1B2 started when asked; shown.
    pub fn select_update(&mut self, player: u8) {
        let p = usize::from(player.min(1));
        if !self.views[p].ready() || !self.flags[p].select_on {
            return;
        }
        let q = xyz(0.0, 0.0, (self.flags[p].select_turn + 100.0) * DEG * 0.5);
        let v = &mut self.views[p];
        v.set_place(([136.0, -250.0, -82.0], q));
        if std::mem::take(&mut self.flags[p].select_anim) {
            v.restart(GEAR);
            v.preview = false;
        }
        // gp−0x5A10.
        v.board = ([0.0, 10000.0, 0.0], q);
        v.show(true);
    }

    /// `fe_charselect_event` (`0x181858`) on a choice (select, back, the
    /// options, the profiles): the view hidden, `+0x80` off; and
    /// `fe_charselect_exit` (`0x1812A8`) in World Circuit.
    pub fn select_leave(&mut self, player: u8) {
        self.show(player, false);
        self.flags[usize::from(player.min(1))].select_on = false;
    }

    // The character setup and the rider details.

    /// A character chosen (`fe_charselect_event` 5) or Equip Gear left from
    /// its top (`fe_charequip_event` 6): the view's line to say, the
    /// other's dropped.
    pub fn ask_line(&mut self, player: u8, equip: bool) {
        let v = &mut self.views[usize::from(player.min(1))];
        (v.line_equip, v.line_chosen) = (equip, !equip);
    }

    /// `fe_charsetup_show_rider` (`0x182E28`), from both setups: the
    /// camera from (0, 200, 0) at the origin, the view on (`0x183240(…,
    /// 1)`), its select anim to play, the pose; then (`fe_charsetup_setup`
    /// `0x182998`, `0x183318`) the view hidden and the slot's character
    /// asked for.
    pub fn setup_show(&mut self, player: u8, character: i32) {
        self.look([0.0, 200.0, 0.0], [0.0; 3], FOV);
        let f = &mut self.flags[usize::from(player.min(1))];
        f.setup_on = true;
        f.setup_play = true;
        self.setup_update(player);
        self.show(player, false);
        self.set_character(player, character, false);
    }

    /// `0x182F30`, each update while `+0x4C` and the view is ready: the
    /// rider at (136, −250, −82) turned 100° about Z (gp−0x5A08, a half
    /// angle), the board at (0, 10000, 0); anim 0x1B3 played once asked
    /// (its end crossfades to 0x1B2); shown.
    pub fn setup_update(&mut self, player: u8) {
        let p = usize::from(player.min(1));
        if !self.views[p].ready() || !self.flags[p].setup_on {
            return;
        }
        let v = &mut self.views[p];
        let q = xyz(0.0, 0.0, 0.872_664_7);
        v.set_place(([136.0, -250.0, -82.0], q));
        // gp−0x5A04.
        v.board = ([0.0, 10000.0, 0.0], q);
        if std::mem::take(&mut self.flags[p].setup_play) {
            v.restart(SELECT);
            v.preview = false;
            // `rider_view_speak` (`0x1A0390`): Equip Gear's line first.
            if std::mem::take(&mut v.line_equip) {
                self.lines.push((v.character, true));
            } else if std::mem::take(&mut v.line_chosen) {
                self.lines.push((v.character, false));
            }
        }
        v.show(true);
    }

    /// `0x183240(…, 0)`: the view hidden, off, its select anim to play
    /// next time (the setup's choices and exit, the rider details').
    pub fn setup_leave(&mut self, player: u8) {
        self.show(player, false);
        let f = &mut self.flags[usize::from(player.min(1))];
        f.setup_on = false;
        f.setup_play = true;
    }

    /// `0x183240(…, 1)`: the view on (the rider details' child closed).
    pub fn setup_resume(&mut self, player: u8) {
        self.flags[usize::from(player.min(1))].setup_on = true;
    }

    // The outfit shop.

    /// `fe_charequip_new` (`0x198DF0`): its fields, the view asked for the
    /// character with the flag set.
    pub fn equip_new(&mut self, player: u8, character: i32) {
        self.equip[usize::from(player.min(1))] = EquipPose::default();
        self.set_character(player, character, true);
    }

    /// `fe_charequip_setup` (`0x199278`): the view's layer 17, the preview
    /// off, anim 0x1B2 started (ready), the stick's fields, the pose.
    pub fn equip_setup(&mut self, player: u8) {
        let p = usize::from(player.min(1));
        let v = &mut self.views[p];
        v.layer = 0x11;
        v.preview = false;
        if v.ready() {
            v.restart(GEAR);
        }
        let e = &mut self.equip[p];
        (e.zoom, e.turn, e.height) = (0.0, 0.0, -1.0);
        self.equip_update(player);
    }

    /// `fe_charequip_start_equip` (`0x19A270`) and `_start_buy`: shown, at
    /// home; `fe_charequip_end` (`0x199458`): hidden.
    pub fn equip_start(&mut self, player: u8) {
        self.show(player, true);
        self.equip[usize::from(player.min(1))].mode = 1;
    }

    pub fn equip_end(&mut self, player: u8) {
        self.show(player, false);
    }

    /// `fe_charequip_event` (`0x199C60`): the boards' folder opened
    /// (mode 3) or left (4).
    pub fn equip_boards(&mut self, player: u8, open: bool) {
        self.equip[usize::from(player.min(1))].mode = if open { 3 } else { 4 };
    }

    /// `0x19ACD8`: an item put on or off: the model dressed again from the
    /// record (`0x19FC18`).
    pub fn redress(&mut self, player: u8, cache: &mut OutfitCache, w: &Wardrobe) {
        let v = self.view(player);
        v.outfit = u8::try_from(v.character).map(|c| w.worn_items(c)).unwrap_or_default();
        v.dressed += 1;
        // `rider_view_ask_worn_textures` clears `+0xCB8` and `+0xCC0`: the
        // textures and the slots are done again over the next ticks.
        v.ask_worn_textures(cache, w);
    }

    /// `0x19C020`, from the setup and each update: with the view ready,
    /// the rider and the board by the mode (at home: the rider at (−105,
    /// zoom × 320 − 100, height × zoom × 65 − 80), the board at (265.75,
    /// −1073.5, −232); the boards' folder: both a fifth of the way a tick
    /// to (−250, −650, −215) and (−100, 45, 15), in once the board is; back
    /// the same way home, there once the rider is), the rider turned by the
    /// turn + 80° about Z, the board spun a degree a tick about its length
    /// after its turns about Z and Y; then the camera from (−110, 394, 0)
    /// at (−35, 0, 0).
    pub fn equip_update(&mut self, player: u8) {
        let p = usize::from(player.min(1));
        if self.views[p].ready() {
            let e = &mut self.equip[p];
            let x = e.zoom * 320.0;
            let y = e.height * e.zoom * 65.0;
            let home = [-105.0, x - 100.0, y - 80.0];
            match e.mode {
                1 => (e.rider, e.board) = (home, EQUIP_BOARD),
                2 => (e.rider, e.board) = (EQUIP_RIDER_OUT, EQUIP_BOARD_IN),
                3 => {
                    approach(&mut e.rider, EQUIP_RIDER_OUT, EQUIP_RATE);
                    if approach(&mut e.board, EQUIP_BOARD_IN, EQUIP_RATE) {
                        e.mode = 2;
                    }
                }
                4 => {
                    let there = approach(&mut e.rider, home, EQUIP_RATE);
                    approach(&mut e.board, EQUIP_BOARD, EQUIP_RATE);
                    if there {
                        e.mode = 1;
                    }
                }
                _ => {}
            }
            let rider = (e.rider, xyz(0.0, 0.0, (e.turn + 80.0) * DEG * 0.5));
            e.spin += 1.0;
            if e.spin >= 360.0 {
                e.spin -= 360.0;
            }
            let q = qmul(qmul(qmul(IDENTITY, turn(Z, EQUIP_BOARD_Z)), turn(Y, EQUIP_BOARD_Y)), turn(X, (e.spin + 90.0) * DEG * 0.5));
            let board = (e.board, q);
            let v = &mut self.views[p];
            v.set_place(rider);
            v.board = board;
        }
        self.look([-110.0, 394.0, 0.0], [-35.0, 0.0, 0.0], FOV);
    }

    // The uber tricks.

    /// `fe_ubertrick_setup` (`0x184A20`): the view hidden and asked for the
    /// slot's character; the camera from (0, 660, 80) at (0, 0, 80); the
    /// view not yet set up.
    pub fn uber_setup(&mut self, player: u8, character: i32) {
        self.show(player, false);
        self.set_character(player, character, false);
        self.look([0.0, 660.0, 80.0], [0.0, 0.0, 80.0], FOV);
        self.flags[usize::from(player.min(1))].uber_ready = false;
    }

    /// `fe_ubertrick_update` (`0x184CD0`): once the view is ready, its
    /// preview on (the board on the rider), anim 0x1B4, the rider at (−228,
    /// −205, 63) turned 62° about Z (gp−0x59F0, a half angle), shown.
    pub fn uber_update(&mut self, player: u8) {
        let p = usize::from(player.min(1));
        if self.flags[p].uber_ready || !self.views[p].ready() {
            return;
        }
        self.flags[p].uber_ready = true;
        let v = &mut self.views[p];
        v.preview = true;
        v.restart(IDLE);
        v.set_place(([-228.0, -205.0, 63.0], xyz(0.0, 0.0, 0.541_052_1)));
        v.show(true);
    }

    /// `fe_ubertrick_event` (`0x1852D8`): a trick focused (1) or not (2),
    /// and 7 on a trick with the view set up: its anim played over what
    /// plays (`anim_play_id(−1, …)`, no reset).
    pub fn uber_focus(&mut self, player: u8, on: bool) {
        self.view(player).trick_focus = on;
    }

    pub fn uber_preview(&mut self, player: u8, anim: u16) {
        if self.flags[usize::from(player.min(1))].uber_ready {
            self.view(player).anims.push(AnimCmd::Play(anim));
        }
    }

    /// `0x184BE0`, the uber screen's exit: hidden.
    pub fn uber_exit(&mut self, player: u8) {
        self.show(player, false);
    }
}

/// A view's light set's name in `irr.dat` (`rider_view_draw`, `0x19EEC0`,
/// the names at `0x4A0FA0`…`0x4A1318`): the character's, except that 7 and
/// 8 (Nate, Psymon) take 6's (Elise's) and, while a trick is focused
/// (`+0xCD0`), 0 (Moby) does too: the code's test sends them there, so
/// `nate` and `psymon` are never used. Any other character, `fe_map`.
pub fn light_set(character: i32, trick_focus: bool) -> &'static str {
    let c = if trick_focus && character == 0 { 6 } else { character };
    let c = if (7..9).contains(&c) { 6 } else { c };
    match c {
        0 => "moby",
        1 => "kaori",
        2 => "allegra",
        3 => "mac",
        4 => "zoe",
        5 => "griff",
        6 => "elise",
        9 => "viggo",
        _ => "fe_map",
    }
}

/// The view's light: the light set plus the rim lobe toward the bone named
/// here (`0x4A12F8`), seen from the eye (`lightset_add_rotated` × 1).
pub const LIGHT_BONE: &str = "hips";

/// An anim id's record (`anim_record`, `0x446590` + id × 28).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AnimRecord {
    /// `+4` the update kind (0–2 play a clip, 2 looping).
    pub update: u32,
    /// `+8` the end behaviour (`rider_anim_end`).
    pub end: u32,
    /// `+0x10` the default blend (s), `+0x14` a fade-in.
    pub blend: f32,
    pub fade_in: bool,
}

/// The anims' tables from the executable: the records, each id's variants
/// (`0x449560`: anim index, weight, style mask, by the sorted ids at
/// `0x4896D0`) and the anim indices' names (`0x48C930`, 0x206 of them), by
/// whose hashes a bank's clips are found (`animindex_find`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AnimTable {
    pub records: Vec<AnimRecord>,
    pub variants: Vec<Vec<(u32, u32, u32)>>,
    pub names: Vec<String>,
}

/// The ids (`0x1B6` is none).
const IDS: u32 = 0x1B6;
const VARIANTS: u32 = 472;
const INDICES: u32 = 0x206;

impl AnimTable {
    pub fn read(exe: &ssx3_formats::elf::Image) -> Option<AnimTable> {
        let f32_at = |a: u32| exe.fixed_u32(a).map(f32::from_bits);
        let mut records = Vec::new();
        for id in 0..IDS {
            let r = 0x446590 + id * 28;
            records.push(AnimRecord { update: exe.fixed_u32(r + 4)?, end: exe.fixed_u32(r + 8)?, blend: f32_at(r + 0x10)?, fade_in: exe.fixed_u32(r + 0x14)? != 0 });
        }
        let mut variants = vec![Vec::new(); IDS as usize];
        for k in 0..VARIANTS {
            let id = exe.fixed_u32(0x4896D0 + 4 * k)?;
            let r = 0x449560 + 12 * k;
            if let Some(v) = variants.get_mut(id as usize) {
                v.push((exe.fixed_u32(r)?, exe.fixed_u32(r + 4)?, exe.fixed_u32(r + 8)?));
            }
        }
        let mut names = Vec::new();
        for i in 0..INDICES {
            let mut a = exe.fixed_u32(0x48C930 + 4 * i)?;
            let mut s = Vec::new();
            while let Some(&[c]) = exe.read(a, 1) {
                if c == 0 || s.len() > 64 {
                    break;
                }
                s.push(c);
                a += 1;
            }
            names.push(String::from_utf8_lossy(&s).into_owned());
        }
        Some(AnimTable { records, variants, names })
    }

    /// The anim index an id plays for a style (`rider_anim_index`,
    /// `anim_pick_variant` `0x311438`): its one variant as it is; of
    /// several, one `rand` drawn (`draw`) even when one alone covers the
    /// style (the front end's 0x1B2 and 0x1B3 have one per character): r =
    /// the draw % the summed weight of those covering it (unsigned), then
    /// each covering record in turn takes its weight off and the first
    /// leaving r below 1 is the one (else the last).
    pub fn index(&self, id: u16, style: u32, draw: impl FnOnce() -> u32) -> Option<u32> {
        let v = self.variants.get(usize::from(id))?;
        match v.as_slice() {
            [] => None,
            [one] => Some(one.0),
            many => {
                let covers = |m: u32| m & style == style;
                let total: u32 = many.iter().filter(|r| covers(r.2)).map(|r| r.1).sum();
                let mut r = i64::from(draw() % total.max(1));
                for &(index, weight, mask) in many {
                    if covers(mask) {
                        r -= i64::from(weight);
                        if r < 1 {
                            return Some(index);
                        }
                    }
                }
                many.last().map(|l| l.0)
            }
        }
    }

    /// The name of the clip an id plays for a style (a draw as
    /// [`AnimTable::index`]).
    pub fn clip_name(&self, id: u16, style: u32, draw: impl FnOnce() -> u32) -> Option<&str> {
        self.names.get(self.index(id, style, draw)? as usize).map(String::as_str)
    }

    pub fn record(&self, id: u16) -> Option<&AnimRecord> {
        self.records.get(usize::from(id))
    }
}

/// A character's style bit (`0x19E998`'s switch into `+0xCD8`, as
/// `rider_setup`'s).
pub fn style(character: i32) -> u32 {
    match character {
        0 => 1,
        1 => 4,
        2 => 0x20,
        3 => 2,
        4 => 8,
        5 => 0x100,
        6 => 0x200,
        7 => 0x80,
        8 => 0x10,
        9 => 0x40,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3)
    }

    /// The quaternions read in PCSX2: the character select's rider 100°
    /// about Z, Equip Gear's 80° and its board's at a spin of 67°.
    #[test]
    fn poses_match_pcsx2() {
        let mut v = Views::default();
        v.views[0].character = 4;
        v.views[0].stages = Stages { models: true, textures: true, anims: true, slots: true };
        v.select_setup(0, true);
        v.select_update(0);
        assert_eq!(v.views[0].rider.0, [136.0, -250.0, -82.0]);
        assert!(close(v.views[0].rider.1, [0.0, 0.0, 0.766, 0.643]));
        assert!(v.views[0].shown);
        assert_eq!(v.views[0].anims, vec![AnimCmd::Reset, AnimCmd::Play(GEAR)]);
        v.equip_new(0, 4);
        v.equip[0].spin = 66.0;
        v.equip_update(0);
        assert_eq!(v.views[0].rider.0, [-105.0, -100.0, -80.0]);
        assert!(close(v.views[0].rider.1, [0.0, 0.0, 0.643, 0.766]));
        assert_eq!(v.views[0].board.0, EQUIP_BOARD);
        assert!(close(v.views[0].board.1, [0.437, -0.813, 0.022, 0.383]));
        assert_eq!(v.camera.eye, [-110.0, 394.0, 0.0]);
    }

    /// A new character comes in after four frames; asked again meanwhile
    /// the swap keeps its time and takes the last asked.
    #[test]
    fn swap_waits_four_frames() {
        let mut v = Views::default();
        let (mut cache, w) = (OutfitCache::default(), Wardrobe::default());
        v.set_character(0, 2, false);
        v.set_character(0, 3, false);
        for _ in 0..4 {
            v.tick(&mut cache, &w);
            assert_eq!(v.views[0].character, -1);
        }
        v.tick(&mut cache, &w);
        assert_eq!(v.views[0].character, 3);
        v.show(0, true);
        assert!(!v.views[0].shown);
        // The swap's tick loads the models; the next the textures and the
        // anims; the next dresses the slots and shows it.
        v.tick(&mut cache, &w);
        assert!(v.views[0].ready() && !v.views[0].shown);
        assert_eq!(v.views[0].anims, vec![AnimCmd::Reset, AnimCmd::Play(GEAR)]);
        v.tick(&mut cache, &w);
        assert!(v.views[0].shown && v.views[0].steps == 1);
    }

    /// The executable's tables: 0x1B2 for Zoe's style is her gear cycle,
    /// 0x1B3 her select anim, 0x1B4 the uber screen's idle; the records'
    /// update kinds and end behaviours as read.
    #[test]
    fn retail_anim_table() {
        let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(std::path::PathBuf::from) else { return };
        let Ok(data) = std::fs::read(root.join("SLES_516.97")) else { return };
        let exe = ssx3_formats::elf::Image::parse(&data).unwrap();
        let t = AnimTable::read(&exe).unwrap();
        assert_eq!(t.clip_name(GEAR, style(4), || 0), Some("FE_GEAR_ZOE_CYC"));
        assert_eq!(t.clip_name(SELECT, style(4), || 7), Some("FE_CHARSEL_ZOE"));
        assert_eq!(t.clip_name(GEAR, style(2), || 12345), Some("FE_GEAR_ARIELLE_CYC"));
        assert_eq!(t.clip_name(IDLE, 0, || 0), Some("FE_A_CYC"));
        assert_eq!(t.clip_name(0x71, 8, || 0), Some("UBER_INDY_1_L1"));
        let (gear, select, trick) = (t.record(GEAR).unwrap(), t.record(SELECT).unwrap(), t.record(0x71).unwrap());
        assert_eq!((gear.update, gear.end, select.update, select.end, trick.end), (2, 0, 0, 10, 5));
        assert!((gear.blend - 0.23).abs() < 1e-6 && !gear.fade_in);
    }

    #[test]
    fn light_sets() {
        assert_eq!(light_set(7, false), "elise");
        assert_eq!(light_set(0, false), "moby");
        assert_eq!(light_set(0, true), "elise");
        assert_eq!(light_set(2, false), "allegra");
        assert_eq!(light_set(12, false), "fe_map");
    }
}
