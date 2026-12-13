//! Mods: optional changes to the port, for experiments and improvements, off
//! by default (`docs/mods.md`). The port itself is the game's behaviour; a
//! mod is anything that knowingly differs, named here, switched on by
//! `ssx3-game --mod <name,…>` and never by default, so the faithful build
//! and its checks (the reference traces, the literals) stay the game's.
//!
//! This crate holds what doesn't need Bevy: the catalogue ([`Mod`]), the
//! set a run asks for ([`ModSet`]) and the gameplay mods' changes to the
//! riding crate's constants ([`ModSet::tuning`]). The game's own seams for
//! mods (drawing, the camera, the HUD) are in `ssx3-game`'s `mods/mod.rs`.

use std::collections::BTreeSet;
use std::fmt;

use ssx3_rider::board::Tuning;

pub mod ambient_occlusion;
pub mod autosave;
pub mod camera;
pub mod bloom;
pub mod carve;
pub mod cheats;
pub mod clean_edges;
pub mod crisp_ui;
pub mod far_detail;
pub mod fast_loads;
pub mod fine_terrain;
pub mod hd_textures;
pub mod hi_fi_audio;
pub mod input_remap;
pub mod logic_rate;
pub mod map_edit;
pub mod online;
pub mod positional_audio;
pub mod rail_magnet;
pub mod coyote_time;
pub mod checkpoint;
pub mod reflections;
pub mod sharp_shadows;
pub mod shop_preview;
pub mod sharp_textures;
pub mod smooth_lightmaps;
pub mod vector_font;
pub mod smooth_riders;
pub mod soft_seams;
pub mod snow_spray;
pub mod ultrawide_hud;
pub mod unlocks;
mod options;

pub use options::{ModOption, OptionKind, Options, is_secret, masked};

/// What a mod may change, which decides where it may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// What is drawn or heard, never what a tick does: a race with it rides
    /// as one without, so it may run beside a trace replay.
    Presentation,
    /// What a tick does (the physics, the rules, the AI): the race parts
    /// from the game's, so it never runs with a trace replay and its rides
    /// aren't evidence about the game.
    Gameplay,
}

/// The mods there are. Each is one entry here, its name on the command
/// line, a line of what it does, and its kind; its code is where its kind
/// puts it (`docs/mods.md`, *Adding a mod*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mod {
    /// The race HUD not drawn (the clock, the place, the meter, the trick
    /// names), for clean pictures of the riders and their effects; the
    /// menus and the screens before and after the race still show.
    NoHud,
    /// Half the gravity in the air, rising and falling alike: longer, higher
    /// jumps.
    LowGravity,
    /// Every boot movie may be skipped (the EA logo and THX too, which the
    /// game plays to the end; it lets only the intro be skipped).
    SkipMovies,
    /// The 3D fills the whole window whatever its shape and the Widescreen
    /// option, the view widened or narrowed at the mode's vertical angle
    /// (Hor+), with no black bars; the HUD's 640 × 480 stretched across it,
    /// as the widescreen modes stretch it.
    FillWindow,
    /// The terrain's patches tessellated finer near the camera than the
    /// game's grids: the same surfaces, closer to them (smoother outlines,
    /// and the board trails' grooves on concave snow, which the game's
    /// coarse triangles hide).
    FineTerrain,
    /// A third-party HD texture pack drawn in place of the PS2 textures
    /// where its mapping (`ssx3-extract hd-match`) has one: the same
    /// pictures, sharper, each brought to the values the PS2's draw expects.
    HdTextures,
    /// Where two terrain patches with different textures meet, each fades
    /// into the other's texture over a band along the edge (and the
    /// diagonal neighbour's at a corner): a gradient instead of a hard line.
    SoftSeams,
    /// Each texel's mipmap level from the screen-space rate of its texture
    /// coordinates, with anisotropic filtering, instead of the GS's level
    /// by depth: distant and grazing textures as sharp as the frame allows.
    SharpTextures,
    /// The terrain's lightmaps sampled bicubically instead of bilinearly:
    /// the same light without the texels' diamonds and stairs.
    SmoothLightmaps,
    /// The level-of-detail distances scaled: the terrain's finer grids and
    /// the riders' detailed models kept farther out, the switches deeper in
    /// the fog.
    FarDetail,
    /// The pad's buttons remapped to the game's actions, per pad, and the
    /// sticks' dead zone and response curve.
    InputRemap,
    /// The voices and streams resampled straight to the output's rate with
    /// a windowed-sinc filter instead of the hardware's (and the EE's)
    /// linear interpolation, and the mix kept in floating point to the end,
    /// a peak limiter in place of the hard clip.
    HiFiAudio,
    /// The alpha test made per sample under MSAA (alpha to coverage), so
    /// cut-out edges are anti-aliased; and the MSAA's samples an option.
    CleanEdges,
    /// The riders' shadows filled into a larger texture, their shape and
    /// softness the game's, without the stairs.
    SharpShadows,
    /// The riding turn's grip raised straight down the fall line and for
    /// small leans, so the board lines up with less lean (rails); options:
    /// the floor and the lean's multiplier.
    Carve,
    /// The riders' motion sampled finer than the 60 Hz tick: the flight
    /// and the ground's move and probe at the rate, the rest of the tick
    /// the game's; option: the rate.
    LogicRate,
    /// The memory card written by itself when the career changes in a way
    /// the game would save, at a safe point (not mid-race), several
    /// changes in one write; options: when, and the save question.
    Autosave,
    /// The fixed waits around the loads and the memory card's cut (the
    /// load indicator's and the loading screens' fades, the card's
    /// waits), a loading screen shown only for a load that takes a while.
    FastLoads,
    /// Everything the career unlocks open (riders, boards, outfits, peaks,
    /// events), kept out of the save unless an option says so.
    Unlocks,
    /// The game's cheat codes as switches (the front end's codes and the
    /// riding's button code).
    Cheats,
    /// With `fill-window`, the HUD's edge pieces within a centred area of a
    /// chosen shape and a safe-area margin, instead of at the window's
    /// edges.
    UltrawideHud,
    /// The gameplay cameras' field of view scaled or widened (the chase
    /// camera's and the trigger cameras'; the cinematics' if asked); only
    /// the projection drawn, never the camera the game keeps.
    FieldOfView,
    /// The game frozen and a free camera flown about it, the HUD hidden,
    /// with depth of field, a field of view and a roll; a key saves the
    /// picture.
    PhotoMode,
    /// In the game's replays, an orbit camera about a rider of your choice
    /// or a free camera in place of the replay's cameras.
    ReplayCamera,
    /// A bloom over the game's picture: what is brighter than a threshold
    /// (the lights, the flares, the glows; not the snow) spread into a halo.
    Bloom,
    /// Screen-space ambient occlusion from the views' depth: corners and
    /// contacts darkened, the sky and the 2D left alone.
    AmbientOcclusion,
    /// Online: a lobby over the network (Matchbox's WebRTC), players free
    /// riding together, each seeing the others as ghosts, and the host's
    /// score events started together with shared results
    /// (`docs/online.md`).
    Online,
    /// The riders' (and boards') meshes refined at load into curved PN
    /// triangles: rounder outlines, the corners, seams and hard edges kept.
    SmoothRiders,
    /// The surfaces the game draws with an environment map (glass, ice,
    /// icicles, the groomers) reflect the scene, by screen-space rays, in
    /// place of the fixed map.
    Reflections,
    /// The boards' snow spray as more, smaller flakes, lit by the course's light (`snow_spray`).
    SnowSpray,
    /// The sounds the game places in the world heard from their direction
    /// as today's audio does: binaural through a head model for
    /// headphones, or panned across 5.1 or 7.1 speakers, from the game's
    /// listener, azimuths and levels; options: the output, the head
    /// model's strength, the distance model.
    PositionalAudio,
    /// The rail catch made easier, for the player (the AI too if asked):
    /// a larger reach, every rail in range tried, the reach whole off a
    /// rail, spheres at the rails' starts, low rails caught from the snow.
    RailMagnet,
    /// A jump let go just after the board left the ground without an
    /// ollie still kicks as if on time, for the player (the AI too if
    /// asked); options: the window, a buffer before touchdowns.
    CoyoteTime,
    /// A respawn point the player sets and returns to, to retry a line:
    /// the rider's state kept and put back behind the reset's fade; free
    /// ride only unless asked.
    Checkpoint,
    /// The world's placed models moved, copied or taken out as it loads,
    /// from a file of edits; option: the file.
    MapEdit,
    /// The 2D UI sharp at any resolution: the fonts drawn from distance
    /// fields made from their glyphs, the flat pictures traced into shapes,
    /// the pad's buttons from the port's own vector glyphs.
    CrispUi,
    /// Buy Gear shows the rider wearing the focused item (the game shows
    /// only the item's picture), and asks whether to put a purchase on.
    ShopPreview,
}

impl Mod {
    /// Every mod, in the catalogue's order.
    pub const ALL: [Mod; 37] = [Mod::NoHud, Mod::LowGravity, Mod::SkipMovies, Mod::FillWindow, Mod::FineTerrain, Mod::HdTextures, Mod::SoftSeams, Mod::SharpTextures, Mod::SmoothLightmaps, Mod::FarDetail, Mod::InputRemap, Mod::HiFiAudio, Mod::CleanEdges, Mod::SharpShadows, Mod::Carve, Mod::Autosave, Mod::FastLoads, Mod::Unlocks, Mod::Cheats, Mod::UltrawideHud, Mod::FieldOfView, Mod::PhotoMode, Mod::ReplayCamera, Mod::Bloom, Mod::AmbientOcclusion, Mod::Online, Mod::SmoothRiders, Mod::Reflections, Mod::SnowSpray, Mod::LogicRate, Mod::PositionalAudio, Mod::RailMagnet, Mod::CoyoteTime, Mod::Checkpoint, Mod::CrispUi, Mod::MapEdit, Mod::ShopPreview];

    /// Its name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Mod::NoHud => "no-hud",
            Mod::LowGravity => "low-gravity",
            Mod::SkipMovies => "skip-movies",
            Mod::FillWindow => "fill-window",
            Mod::FineTerrain => "fine-terrain",
            Mod::HdTextures => "hd-textures",
            Mod::SoftSeams => "soft-seams",
            Mod::SharpTextures => "sharp-textures",
            Mod::SmoothLightmaps => "smooth-lightmaps",
            Mod::FarDetail => "far-detail",
            Mod::InputRemap => "input-remap",
            Mod::HiFiAudio => "hi-fi-audio",
            Mod::CleanEdges => "clean-edges",
            Mod::SharpShadows => "sharp-shadows",
            Mod::Carve => "carve",
            Mod::LogicRate => "logic-rate",
            Mod::Autosave => "autosave",
            Mod::FastLoads => "fast-loads",
            Mod::Unlocks => "unlocks",
            Mod::Cheats => "cheats",
            Mod::UltrawideHud => "ultrawide-hud",
            Mod::FieldOfView => "field-of-view",
            Mod::PhotoMode => "photo-mode",
            Mod::ReplayCamera => "replay-camera",
            Mod::Bloom => "bloom",
            Mod::AmbientOcclusion => "ambient-occlusion",
            Mod::Online => "online",
            Mod::SmoothRiders => "smooth-riders",
            Mod::Reflections => "reflections",
            Mod::SnowSpray => "snow-spray",
            Mod::PositionalAudio => "positional-audio",
            Mod::RailMagnet => "rail-magnet",
            Mod::CoyoteTime => "coyote-time",
            Mod::Checkpoint => "checkpoint",
            Mod::MapEdit => "map-edit",
            Mod::ShopPreview => "shop-preview",
            Mod::CrispUi => "crisp-ui",
        }
    }

    /// One line of what it does.
    pub fn summary(self) -> &'static str {
        match self {
            Mod::NoHud => "the race HUD hidden (menus still shown), for clean pictures",
            Mod::LowGravity => "half the gravity in the air: longer, higher jumps",
            Mod::SkipMovies => "every boot movie skippable (the game lets only the intro be skipped)",
            Mod::FillWindow => "the 3D fills the window, any shape, no bars (Hor+); the HUD unstretched, its elements at the window's edges; the 2D screens 4:3 in the middle",
            Mod::FineTerrain => "the terrain tessellated finer near the camera: the same surfaces, smoother, and the trails' grooves shown on concave snow",
            Mod::HdTextures => "an HD texture pack (ssx3-hd-textures/, matched by ssx3-extract hd-match) in place of the PS2 textures it covers, loaded as they come into view",
            Mod::SoftSeams => "the terrain's texture changes between patches faded into each other over a band, instead of a hard line",
            Mod::SharpTextures => "each texel's mipmap level from the screen (as a PC picks it) with anisotropic filtering, instead of the GS's by depth: sharp distant and grazing textures",
            Mod::SmoothLightmaps => "the terrain's lightmaps filtered bicubically instead of bilinearly: the same light without the texels' diamonds and stairs",
            Mod::FarDetail => "the level-of-detail distances scaled: the terrain's finer grids and the riders' detailed models kept farther out, pop-in moved into the fog",
            Mod::InputRemap => "the pad's buttons remapped to the game's actions (per pad), and the sticks' dead zone and response curve",
            Mod::HiFiAudio => "the voices and streams resampled with a windowed-sinc filter straight to the output's rate, the mix in floating point to the end with a limiter: the game's sounds without the interpolation's aliasing and the 16-bit holds",
            Mod::CleanEdges => "the alpha test made per sample under MSAA (alpha to coverage): trees', fences' and crowds' cut-out edges anti-aliased instead of crawling; MSAA 1x-8x",
            Mod::SharpShadows => "the riders' shadows drawn into a texture 2x or 4x the game's, their shape and softness the game's, without the stairs",
            Mod::LogicRate => "the riders' motion sampled at 90-240 Hz instead of the 60 Hz tick: the flight and the ground's probe finer, the rest of the tick the game's",
            Mod::Carve => "the turn grips more straight down the fall line and for small leans: easier to line up with rails",
            Mod::Autosave => "the memory card written by itself when the career changes, back in the front end, after the results or in free ride",
            Mod::FastLoads => "the fixed waits around loads and the memory card cut or skipped; a loading screen (its tip, its music) only for a load that takes a while",
            Mod::Unlocks => "every rider, board, outfit, peak and event open (a switch each), granted as the game grants them and kept out of the save unless asked",
            Mod::Cheats => "the game's cheat codes as switches: the front end's 26 (five whose texts are unknown) and the riding's button code",
            Mod::UltrawideHud => "with fill-window, the HUD's edge pieces at the edges of a centred 21:9, 16:9, 16:10 or 4:3 area, in by a safe-area margin",
            Mod::FieldOfView => "the gameplay cameras' field of view scaled or widened (only the projection drawn: the game's camera, its LOD and culling for the ticks, unchanged)",
            Mod::PhotoMode => "` or Select + R3 freezes the game for a free camera, the HUD hidden: depth of field, field of view, roll; Enter or Cross saves the picture to screenshots/",
            Mod::ReplayCamera => "in the game's replays, 0 or Select switches the replay's cameras, an orbit about a rider (8/9 or the D-pad pick) and a free camera",
            Mod::Bloom => "a bloom over the picture: the lamps, windows, lens flares and glows that stand out of their surroundings spread into a halo; the snowfields left alone",
            Mod::AmbientOcclusion => "screen-space ambient occlusion from the depth: corners, contacts and the ground under trees darkened; the sky and the HUD left alone",
            Mod::Online => "online lobby (--online <room>): free ride together, the others as ghosts; the host's score events started together, shared results",
            Mod::SmoothRiders => "the riders' and boards' meshes refined at load into curved triangles (PN triangles): rounder outlines, the corners, UV seams and hard edges kept",
            Mod::Reflections => "what the game draws with an environment map (glass, ice, icicles, the groomers) reflects the scene along screen-space rays in place of the fixed map, as strong as the map and under its mask",
            Mod::SnowSpray => "the boards' snow spray drawn as more, smaller flakes, shaded by the course's light, softened against the snow and stretched along their motion; when and how much the game sprays unchanged",
            Mod::RailMagnet => "rails easier to catch: a larger reach, every rail in range tried (no nearer rail masking it), spheres at the rails' starts, low rails from the snow; the player's only unless asked",
            Mod::CoyoteTime => "a jump let go just after riding off a lip still gives the ollie, as if let go on the snow (and, with its buffer, one let go just before landing kicks off the landing); the player's only unless asked",
            Mod::Checkpoint => "a respawn point to retry a line: Select + Down (;) sets it where you ride, Select + Up (') takes you back behind the reset's fade, Select + Left/Right (\\) picks the slot; free ride only unless asked",
            Mod::MapEdit => "the world's placed models moved, copied or taken out as it loads, from a file of edits (map-edits.toml)",
            Mod::ShopPreview => "Buy Gear shows the rider wearing the focused item, and asks whether to put a purchase on",
            Mod::CrispUi => "the 2D UI sharp at any resolution: the text drawn from distance fields of the game's own glyphs (or, by its font option, a bundled vector typeface like them), the flat-coloured pictures traced into shapes, the pad's buttons as the port's vector glyphs; made from your disc at first use and cached",
            Mod::PositionalAudio => "the sounds the game places (boards, impacts, voices, the world's emitters and crowds) heard from their direction: binaural (a head model) for headphones, or across 5.1/7.1 speakers; the game's listener, levels and mix",
        }
    }

    pub fn kind(self) -> Kind {
        match self {
            Mod::NoHud => Kind::Presentation,
            Mod::LowGravity => Kind::Gameplay,
            Mod::SkipMovies => Kind::Presentation,
            Mod::FillWindow => Kind::Presentation,
            Mod::FineTerrain => Kind::Presentation,
            Mod::HdTextures => Kind::Presentation,
            Mod::SoftSeams => Kind::Presentation,
            Mod::SharpTextures => Kind::Presentation,
            Mod::SmoothLightmaps => Kind::Presentation,
            Mod::FarDetail => Kind::Presentation,
            // Which buttons make the pad word, as another controller would:
            // a tick does with the word what it always does.
            Mod::InputRemap => Kind::Presentation,
            Mod::HiFiAudio => Kind::Presentation,
            Mod::CleanEdges => Kind::Presentation,
            Mod::SharpShadows => Kind::Presentation,
            Mod::Carve => Kind::Gameplay,
            Mod::LogicRate => Kind::Gameplay,
            // When the card file is written: no tick reads the file, and
            // the career in memory is the same with it or without.
            Mod::Autosave => Kind::Presentation,
            // How long the screens between modes and the card's states
            // wait: no race tick runs during them.
            Mod::FastLoads => Kind::Presentation,
            // What the career offers, which the races read (the map's
            // events, the challenges a race keeps; the button code the
            // riding itself).
            Mod::Unlocks => Kind::Gameplay,
            Mod::Cheats => Kind::Gameplay,
            Mod::UltrawideHud => Kind::Presentation,
            // The cameras: what is drawn, never what a tick reads (the
            // riders' level of detail stays the game camera's).
            Mod::FieldOfView => Kind::Presentation,
            Mod::PhotoMode => Kind::Presentation,
            Mod::ReplayCamera => Kind::Presentation,
            Mod::Bloom => Kind::Presentation,
            Mod::AmbientOcclusion => Kind::Presentation,
            // It starts the host's events and their runs (the screen before
            // the race's Continue at the shared moment): the flow isn't the
            // player's alone. The ghosts touch nothing of a tick.
            Mod::Online => Kind::Gameplay,
            Mod::SmoothRiders => Kind::Presentation,
            Mod::Reflections => Kind::Presentation,
            Mod::SnowSpray => Kind::Presentation,
            // How the mixer renders a voice's direction and (as an option)
            // its distance: no tick reads either.
            Mod::PositionalAudio => Kind::Presentation,
            Mod::RailMagnet => Kind::Gameplay,
            Mod::CoyoteTime => Kind::Gameplay,
            Mod::Checkpoint => Kind::Gameplay,
            Mod::MapEdit => Kind::Gameplay,
            Mod::ShopPreview => Kind::Presentation,
            Mod::CrispUi => Kind::Presentation,
        }
    }

    /// Its options ([`Options`]), none for most.
    pub fn options(self) -> &'static [ModOption] {
        match self {
            Mod::FineTerrain => &fine_terrain::OPTIONS,
            Mod::HdTextures => &hd_textures::OPTIONS,
            Mod::SoftSeams => &soft_seams::OPTIONS,
            Mod::SharpTextures => &sharp_textures::OPTIONS,
            Mod::SmoothLightmaps => &smooth_lightmaps::OPTIONS,
            Mod::FarDetail => &far_detail::OPTIONS,
            Mod::InputRemap => &input_remap::OPTIONS,
            Mod::HiFiAudio => &hi_fi_audio::OPTIONS,
            Mod::CleanEdges => &clean_edges::OPTIONS,
            Mod::SharpShadows => &sharp_shadows::OPTIONS,
            Mod::Carve => &carve::OPTIONS,
            Mod::LogicRate => &logic_rate::OPTIONS,
            Mod::Autosave => &autosave::OPTIONS,
            Mod::FastLoads => &fast_loads::OPTIONS,
            Mod::Unlocks => &unlocks::OPTIONS,
            Mod::Cheats => &cheats::OPTIONS,
            Mod::UltrawideHud => &ultrawide_hud::OPTIONS,
            Mod::FieldOfView => &camera::FOV_OPTIONS,
            Mod::PhotoMode => &camera::PHOTO_OPTIONS,
            Mod::ReplayCamera => &camera::REPLAY_OPTIONS,
            Mod::Bloom => &bloom::OPTIONS,
            Mod::AmbientOcclusion => &ambient_occlusion::OPTIONS,
            Mod::Online => &online::OPTIONS,
            Mod::SmoothRiders => &smooth_riders::OPTIONS,
            Mod::Reflections => &reflections::OPTIONS,
            Mod::SnowSpray => &snow_spray::OPTIONS,
            Mod::PositionalAudio => &positional_audio::OPTIONS,
            Mod::RailMagnet => &rail_magnet::OPTIONS,
            Mod::CoyoteTime => &coyote_time::OPTIONS,
            Mod::Checkpoint => &checkpoint::OPTIONS,
            Mod::MapEdit => &map_edit::OPTIONS,
            Mod::ShopPreview => &shop_preview::OPTIONS,
            Mod::CrispUi => &crisp_ui::OPTIONS,
            _ => &[],
        }
    }

    /// Its option `key`.
    pub fn option(self, key: &str) -> Option<&'static ModOption> {
        self.options().iter().find(|o| o.key == key)
    }

    /// The mod named `name`, as [`Mod::name`] gives it.
    pub fn from_name(name: &str) -> Option<Mod> {
        Mod::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// A pack: a named list of mods and other packs, switched on together by
/// its name in `--mod` (`--mod qol`). A pack is only a shorthand: each mod
/// it reaches is on as if named, with its own kind, so a pack holding a
/// gameplay mod is refused wherever that mod would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    /// Quality of life: conveniences that leave the riding and the rules alone.
    Qol,
    /// Resolution: the picture made for any window and display.
    Res,
    /// Visual: the game's pictures drawn more finely, nothing new in them.
    Visual,
    /// Sound: the game's sounds heard with today's resampling and mixing,
    /// nothing new in them.
    Sound,
    /// Gameplay: changes to the riding and the rules (the gameplay mods,
    /// [`Kind::Gameplay`]).
    Gameplay,
    /// Camera: other ways of looking at the game's state, never changing it.
    Camera,
    /// Post-processing: today's effects over the game's picture.
    Post,
    /// Remaster: the game's own models reshaped, new shapes from its data.
    Remaster,
}

/// What a pack holds: a mod, or another pack (all of its mods).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Member {
    Mod(Mod),
    Pack(Pack),
}

impl Pack {
    /// Every pack, in the catalogue's order.
    pub const ALL: [Pack; 8] = [Pack::Qol, Pack::Res, Pack::Visual, Pack::Sound, Pack::Gameplay, Pack::Camera, Pack::Post, Pack::Remaster];

    /// Its name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Pack::Qol => "qol",
            Pack::Res => "res",
            Pack::Visual => "visual",
            Pack::Sound => "sound",
            Pack::Gameplay => "gameplay",
            Pack::Camera => "camera",
            Pack::Post => "post",
            Pack::Remaster => "remaster",
        }
    }

    /// One line of what it is for.
    pub fn summary(self) -> &'static str {
        match self {
            Pack::Qol => "quality of life: conveniences that leave the riding and the rules alone",
            Pack::Res => "resolution: the picture made for any window and display",
            Pack::Visual => "visual: the game's pictures drawn more finely, nothing new in them",
            Pack::Sound => "sound: the game's sounds heard with today's resampling, mixing and placing, nothing new in them",
            Pack::Gameplay => "gameplay: changes to the riding and the rules, each its own experiment",
            Pack::Camera => "camera: other ways of looking at the game (field of view, photo mode, replay cameras), the game's state unchanged",
            Pack::Post => "post-processing: today's effects over the game's picture",
            Pack::Remaster => "remaster: the game's own models reshaped (smoother riders), new shapes made from its data",
        }
    }

    /// What it holds, as written: mods and packs.
    pub fn members(self) -> &'static [Member] {
        match self {
            Pack::Qol => &[Member::Mod(Mod::SkipMovies), Member::Mod(Mod::InputRemap), Member::Mod(Mod::Autosave), Member::Mod(Mod::FastLoads)],
            Pack::Res => &[Member::Mod(Mod::FillWindow), Member::Mod(Mod::UltrawideHud)],
            Pack::Visual => &[Member::Mod(Mod::FineTerrain), Member::Mod(Mod::HdTextures), Member::Mod(Mod::SharpTextures), Member::Mod(Mod::SmoothLightmaps), Member::Mod(Mod::FarDetail), Member::Mod(Mod::CleanEdges), Member::Mod(Mod::SharpShadows), Member::Mod(Mod::CrispUi)],
            Pack::Sound => &[Member::Mod(Mod::HiFiAudio), Member::Mod(Mod::PositionalAudio)],
            Pack::Gameplay => &[Member::Mod(Mod::LowGravity), Member::Mod(Mod::Carve), Member::Mod(Mod::RailMagnet), Member::Mod(Mod::CoyoteTime), Member::Mod(Mod::LogicRate), Member::Mod(Mod::Unlocks), Member::Mod(Mod::Cheats), Member::Mod(Mod::Online), Member::Mod(Mod::Checkpoint), Member::Mod(Mod::MapEdit)],
            Pack::Camera => &[Member::Mod(Mod::FieldOfView), Member::Mod(Mod::PhotoMode), Member::Mod(Mod::ReplayCamera)],
            Pack::Post => &[Member::Mod(Mod::Bloom), Member::Mod(Mod::AmbientOcclusion), Member::Mod(Mod::Reflections), Member::Mod(Mod::SnowSpray)],
            Pack::Remaster => &[Member::Mod(Mod::SmoothRiders)],
        }
    }

    /// Every mod it switches on, through the packs it holds.
    pub fn mods(self) -> BTreeSet<Mod> {
        let mut out = BTreeSet::new();
        self.collect(&mut out, 0);
        out
    }

    fn collect(self, out: &mut BTreeSet<Mod>, depth: usize) {
        // A pack holding itself, through others, would never end; the test
        // `packs_are_their_mods` keeps the catalogue free of such loops.
        assert!(depth < Pack::ALL.len(), "pack {} holds itself", self.name());
        for m in self.members() {
            match *m {
                Member::Mod(m) => {
                    out.insert(m);
                }
                Member::Pack(p) => p.collect(out, depth + 1),
            }
        }
    }

    /// The pack named `name`, as [`Pack::name`] gives it.
    pub fn from_name(name: &str) -> Option<Pack> {
        Pack::ALL.into_iter().find(|p| p.name() == name)
    }
}

impl fmt::Display for Mod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The mods a run has on. The default is none: the port as the game is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModSet(BTreeSet<Mod>);

impl ModSet {
    /// A comma-separated list of mods' or packs' names (`no-hud,low-gravity`,
    /// `qol`), or an error naming the unknown one and the catalogue.
    pub fn parse(list: &str) -> Result<ModSet, String> {
        let mut set = ModSet::default();
        for name in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if let Some(pack) = Pack::from_name(name) {
                set.0.extend(pack.mods());
                continue;
            }
            let m = Mod::from_name(name).ok_or_else(|| format!("no mod or pack named {name:?}; there are:\n{}", catalogue()))?;
            set.0.insert(m);
        }
        Ok(set)
    }

    /// The mods of `other` too (`--mod` given more than once).
    pub fn extend(&mut self, other: ModSet) {
        self.0.extend(other.0);
    }

    pub fn insert(&mut self, m: Mod) {
        self.0.insert(m);
    }

    pub fn on(&self, m: Mod) -> bool {
        self.0.contains(&m)
    }

    /// No mod on: the port as the game is.
    pub fn is_faithful(&self) -> bool {
        self.0.is_empty()
    }

    /// The mods on that change what a tick does ([`Kind::Gameplay`]).
    pub fn gameplay(&self) -> impl Iterator<Item = Mod> + '_ {
        self.0.iter().copied().filter(|m| m.kind() == Kind::Gameplay)
    }

    pub fn iter(&self) -> impl Iterator<Item = Mod> + '_ {
        self.0.iter().copied()
    }

    /// The board's constants with the gameplay mods' changes, at the run's
    /// `options`: the game's ([`Tuning::default`]) with none on.
    pub fn tuning(&self, options: &Options) -> Tuning {
        let mut t = Tuning::default();
        if self.on(Mod::LowGravity) {
            t.gravity_rise *= 0.5;
            t.gravity_fall *= 0.5;
        }
        if self.on(Mod::Carve) {
            carve::apply(&mut t, options);
        }
        if self.on(Mod::LogicRate) {
            logic_rate::apply(&mut t, options);
        }
        if self.on(Mod::RailMagnet) {
            t.rail_magnet = Some(rail_magnet::magnet(options));
        }
        if self.on(Mod::CoyoteTime) {
            t.coyote = Some(coyote_time::coyote(options));
        }
        t
    }
}

impl fmt::Display for ModSet {
    /// The names, comma-separated (`none` for none).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("none");
        }
        let names: Vec<&str> = self.0.iter().map(|m| m.name()).collect();
        f.write_str(&names.join(","))
    }
}

/// The catalogue, a line a mod (its name, its kind and what it does), then
/// a line a pack (its name, its mods and what it is for).
pub fn catalogue() -> String {
    let packs: String = Pack::ALL
        .into_iter()
        .map(|p| {
            let members: Vec<&str> = p
                .members()
                .iter()
                .map(|m| match *m {
                    Member::Mod(m) => m.name(),
                    Member::Pack(p) => p.name(),
                })
                .collect();
            format!("  {:<14} pack: {:<12} {}
", p.name(), members.join(","), p.summary())
        })
        .collect();
    let mods: String = Mod::ALL
        .into_iter()
        .map(|m| {
            let kind = match m.kind() {
                Kind::Presentation => "presentation",
                Kind::Gameplay => "gameplay",
            };
            format!("  {:<14} {kind:<13} {}\n", m.name(), m.summary())
        })
        .collect();
    mods + &packs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pack's name is no mod's, no pack holds itself (through others),
    /// and naming a pack turns on every mod it reaches.
    #[test]
    fn packs_are_their_mods() {
        for p in Pack::ALL {
            assert!(Mod::from_name(p.name()).is_none());
            let mods = p.mods(); // panics on a loop
            assert!(!mods.is_empty());
            let set = ModSet::parse(p.name()).unwrap();
            assert_eq!(set.iter().collect::<BTreeSet<_>>(), mods);
        }
        let set = ModSet::parse("qol,no-hud").unwrap();
        assert!(set.on(Mod::SkipMovies) && set.on(Mod::NoHud));
    }

    /// The guard: with no `--mod` the port is the game's, every constant
    /// the riding crate's own.
    #[test]
    fn no_mod_is_the_game() {
        let none = ModSet::default();
        assert!(none.is_faithful() && none.iter().next().is_none());
        assert_eq!(none.tuning(&Options::default()), Tuning::default());
        assert_eq!(ModSet::parse("").unwrap(), none);
        assert_eq!(none.to_string(), "none");
    }

    #[test]
    fn names_go_both_ways_and_are_unique() {
        for m in Mod::ALL {
            assert_eq!(Mod::from_name(m.name()), Some(m));
            assert!(!m.summary().is_empty());
            assert!(catalogue().contains(m.name()));
        }
        let names: BTreeSet<&str> = Mod::ALL.iter().map(|m| m.name()).collect();
        assert_eq!(names.len(), Mod::ALL.len());
    }

    #[test]
    fn a_list_parses_and_an_unknown_name_says_what_there_is() {
        let set = ModSet::parse(" low-gravity , no-hud ").unwrap();
        assert!(set.on(Mod::LowGravity) && set.on(Mod::NoHud) && !set.is_faithful());
        assert_eq!(set.to_string(), "no-hud,low-gravity");
        assert_eq!(set.gameplay().collect::<Vec<_>>(), [Mod::LowGravity]);
        let e = ModSet::parse("no-hud,moon").unwrap_err();
        assert!(e.contains("\"moon\"") && e.contains("low-gravity"), "{e}");
    }

    #[test]
    fn a_presentation_mod_leaves_the_constants_alone() {
        assert_eq!(ModSet::parse("no-hud").unwrap().tuning(&Options::default()), Tuning::default());
        assert!(ModSet::parse("no-hud").unwrap().gameplay().next().is_none());
    }

    #[test]
    fn low_gravity_halves_only_the_gravity() {
        let (t, d) = (ModSet::parse("low-gravity").unwrap().tuning(&Options::default()), Tuning::default());
        assert_eq!((t.gravity_rise, t.gravity_fall), (d.gravity_rise * 0.5, d.gravity_fall * 0.5));
        assert_eq!(Tuning { gravity_rise: d.gravity_rise, gravity_fall: d.gravity_fall, ..t }, d);
    }

    /// `carve`: off, the game's turn grip (straight down the fall line a
    /// 0.2 lean gets 0.9 × 0.2); on, the downhill floor and the lean's bite
    /// held to 1; only the turn's two fields change.
    #[test]
    fn carve_grips_downhill() {
        use ssx3_rider::board::turn_grip;
        let snow = [1.1, 0.1];
        let d = Tuning::default();
        let (t, opts) = (ModSet::parse("carve").unwrap().tuning(&Options::default()), Options::default());
        assert_eq!(Tuning { turn_grip_floor: None, turn_lean_bite: d.turn_lean_bite, ..t.clone() }, d);
        // Straight down (lined 1), fast, rate 1.
        assert_eq!(turn_grip(&d, snow, 1000.0, 1.0, 0.2, 1.0), 0.9 * 0.2);
        assert_eq!(turn_grip(&d, snow, 1000.0, 1.0, 0.0, 1.0), 0.1);
        assert_eq!(turn_grip(&t, snow, 1000.0, 1.0, 0.0, 1.0), 0.6);
        assert_eq!(turn_grip(&t, snow, 1000.0, 1.0, 0.2, 1.0), 0.6);
        assert!((turn_grip(&t, snow, 1000.0, 1.0, 0.6, 1.0) - 0.81).abs() < 1e-6);
        assert_eq!(turn_grip(&t, snow, 1000.0, 1.0, 0.9, 1.0), 1.0);
        // Across the slope the grip is 1 either way.
        assert_eq!(turn_grip(&d, snow, 1000.0, 0.0, 0.2, 1.0), 1.0);
        assert_eq!(turn_grip(&t, snow, 1000.0, 0.0, 0.2, 1.0), 1.0);
        // The options reach it.
        let mut o = opts;
        o.set(Mod::Carve, "downhill_grip", 0.3).unwrap();
        o.set(Mod::Carve, "small_lean", 1.0).unwrap();
        let t = ModSet::parse("carve").unwrap().tuning(&o);
        assert_eq!((t.turn_grip_floor, t.turn_lean_bite), (Some(0.3), 0.9));
        // And a carve off with options set is still the game's.
        assert_eq!(ModSet::default().tuning(&o), d);
    }

    /// `logic-rate`: off, the game's 60 (the flight's step the game's
    /// constants, one ground piece a tick); on, only the rate changes, the
    /// flight's per-step factors rescaled to its step (over a 60th as the
    /// game's) and the ground's pieces the rate's steps in each tick.
    #[test]
    fn logic_rate_rescales_the_steps() {
        use ssx3_rider::board::FlightStep;
        let d = Tuning::default();
        assert_eq!((d.logic_rate, d.flight_step(), d.ground_substeps(7)), (60, FlightStep::GAME, 1));
        let t = ModSet::parse("logic-rate").unwrap().tuning(&Options::default());
        assert_eq!(Tuning { logic_rate: 60, ..t.clone() }, d);
        assert_eq!(t.logic_rate, 120);
        let (f, g) = (t.flight_step(), FlightStep::GAME);
        assert!((f.step * 2.0 - g.step).abs() < 1e-7 && (f.rise * 2.0 - g.rise).abs() < 1e-4);
        // Two steps' drag is one game step's.
        assert!(((1.0 + f.drag) * (1.0 + f.drag) - (1.0 + g.drag)).abs() < 1e-7);
        assert_eq!((t.ground_substeps(0), t.ground_substeps(1)), (2, 2));
        let mut o = Options::default();
        o.set(Mod::LogicRate, "rate", 90.0).unwrap();
        let t = ModSet::parse("logic-rate").unwrap().tuning(&o);
        assert_eq!((0..4).map(|k| t.ground_substeps(k)).collect::<Vec<_>>(), [1, 2, 1, 2]);
        assert!(o.set(Mod::LogicRate, "rate", 100.0).is_err());
        assert_eq!(ModSet::default().tuning(&o), d);
    }
}
