//! The `hd-textures` mod (`docs/mods.md`, *hd-textures*): a third-party HD
//! texture pack drawn in place of the PS2 textures its mapping covers
//! (`ssx3_mods::hd_textures`).
//!
//! **The seam.** Each place the port uploads a PS2 texture adds it through
//! [`add`] with the texture's key (`docs/mods.md`, *The key*) and how the
//! site draws it ([`Use`]). With the mod off that is `images.add` and one
//! flag read: nothing is kept, keyed or read. With it on the PS2 image is
//! added as always and noted (a copy of it, the key, the use); a texture the
//! mapping has gets a [`Slot`].
//!
//! **Loading.** A slot's HD image is made only once something drawing it
//! has been in view ([`seen`]: the visible meshes' materials, sprites and 2D
//! shapes; the effects' textures, drawn by passes of their own, always), on
//! the async compute pool, off the frame: the DDS read, and either handed
//! over block-compressed or decoded and changed as the mapping says
//! (`hd_textures::prepare`). The PS2 image shows until it is ready; a few
//! MB of finished images go in each frame (`UPLOAD_PER_FRAME`) and replace
//! the PS2 image under the same handle, so every material, sprite and pass
//! drawing it draws the HD one. The materials holding it are touched (Bevy
//! binds a material's images when it prepares it) and, where the shader
//! picks the level by the GS's formula, given the level offset of the
//! larger image (`lod.z`, `lod.w` of the world's materials).
//!
//! **Memory.** The HD images' bytes are counted against the mod's budget:
//! past it, the images longest out of view go back to the PS2's (kept, so
//! they come back at once), and an image that doesn't fit waits. A
//! texture whose PS2 image is dropped (another race, another screen) is
//! forgotten with it. The mod switched off puts every PS2 image back.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};

use bevy::image::{CompressedImageFormatSupport, CompressedImageFormats, ImageFilterMode, ImageSampler};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use ssx3_mods::hd_textures::{self, Entry, Format, Mapping, Overrides, Prepared};

use crate::mods::Mod;

/// How a site draws its PS2 texture: what its values mean to the shader,
/// and how the level is picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// The GS's values (alpha 0x80 is 1.0, `decode_raw`). `gs_lod`: the
    /// shader picks the level by the GS's formula from the texture's K (the
    /// world's textures in `gs_model`, `gs_terrain`, `gs_layer7`), so the HD
    /// image keeps no level below the PS2's smallest and the material is
    /// told the level offset.
    Raw { gs_lod: bool },
    /// Alpha 255 is 1.0 (`decode`): the HUD, the front end, the loading
    /// screens.
    Decoded,
}

/// A site's texture drawn by a pass of its own, which no material or
/// sprite shows ([`seen`]): its HD image is made as soon as it's noted.
const ALWAYS: bool = true;

/// The mod's flag for [`add`]: on while the run has the mod.
static ON: AtomicBool = AtomicBool::new(false);
/// The extracted dump's root, for the keys ([`key`]).
static ROOT: OnceLock<PathBuf> = OnceLock::new();
/// The run's world file, for its textures' keys ([`world_key`]).
static WORLD: OnceLock<PathBuf> = OnceLock::new();
/// Textures noted since the last frame.
static NOTED: Mutex<Vec<Noted>> = Mutex::new(Vec::new());
/// The HD images in place, as their size over the PS2 image's (the HUD's
/// and the front end's sprites give their rectangles in texels).
static SCALES: LazyLock<RwLock<HashMap<AssetId<Image>, Vec2>>> = LazyLock::new(Default::default);

struct Noted {
    id: AssetId<Image>,
    key: String,
    ps2: Image,
    use_: Use,
    always: bool,
}

/// Adds a PS2 texture's image, as `images.add`; with the mod on, also
/// notes it under the key `key` gives (none: not a pack's texture).
pub fn add(images: &mut Assets<Image>, image: Image, key: impl FnOnce() -> Option<String>, use_: Use) -> Handle<Image> {
    add_as(images, image, key, use_, false)
}

/// [`add`] for a texture drawn by a pass of its own (the effects').
pub fn add_effect(images: &mut Assets<Image>, image: Image, key: impl FnOnce() -> Option<String>) -> Handle<Image> {
    add_as(images, image, key, Use::Raw { gs_lod: false }, ALWAYS)
}

fn add_as(images: &mut Assets<Image>, image: Image, key: impl FnOnce() -> Option<String>, use_: Use, always: bool) -> Handle<Image> {
    if !ON.load(Ordering::Relaxed) {
        return images.add(image);
    }
    let noted = key().map(|k| (k, image.clone()));
    let handle = images.add(image);
    if let Some((key, ps2)) = noted {
        NOTED.lock().unwrap_or_else(|e| e.into_inner()).push(Noted { id: handle.id(), key, ps2, use_, always });
    }
    handle
}

/// A PS2 texture's key: `path` under the extracted dump, lower case, `#`,
/// `what` (`docs/mods.md`, *The key*). None with the mod off, so a site
/// builds no key then.
pub fn key(path: &Path, what: impl std::fmt::Display) -> Option<String> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    hd_textures::key(ROOT.get()?, path, what)
}

/// A world texture's key (`#tex/<id>`) or lightmap's (`#lm/<id>`), in
/// the run's world file.
pub fn world_key(lightmap: bool, id: i16) -> Option<String> {
    key(WORLD.get()?, format!("{}/{id}", if lightmap { "lm" } else { "tex" }))
}

/// A texture's key in `DATA/TEXTURES/<file>` (the effects' shape files),
/// image `k`.
pub fn texture_key(file: &str, k: usize) -> Option<String> {
    key(&ROOT.get()?.join("DATA/TEXTURES").join(file), k)
}

/// The texels of the image under `id` per the PS2 image's: 1 unless an HD
/// image is in place (a sprite's rectangle, given in the PS2 image's
/// texels, scales by it).
pub fn texel_scale(id: AssetId<Image>) -> Vec2 {
    if !ON.load(Ordering::Relaxed) {
        return Vec2::ONE;
    }
    SCALES.read().map(|s| s.get(&id).copied()).ok().flatten().unwrap_or(Vec2::ONE)
}

pub struct HdPlugin;

impl Plugin for HdPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hd>().init_resource::<Touched>().add_systems(Startup, setup).add_systems(
            PreUpdate,
            (
                track,
                (seen_by::<crate::render::gs::ModelMaterial>, seen_by::<crate::render::gs::TerrainMaterial>, seen_by::<crate::render::gs::RiderMaterial>, seen_by::<crate::render::gs::SkyMaterial>, seen_by::<crate::render::gs::UnlitMaterial>, seen_2d, seen_layer7),
                load,
                (touch::<crate::render::gs::ModelMaterial>, touch::<crate::render::gs::TerrainMaterial>, touch::<crate::render::gs::TerrainShadowMaterial>, touch::<crate::render::gs::RiderMaterial>, touch::<crate::render::gs::SkyMaterial>, touch::<crate::render::gs::UnlitMaterial>, touch::<ColorMaterial>),
                spent,
            )
                .chain()
                .in_set(HdSet)
                .run_if(active),
        );
    }
}

/// The mod's systems: after them the frame's swaps are in place
/// ([`Touched::swapped`]; the `soft-seams` mod follows them).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct HdSet;

/// The mod's systems' time (`SSX3_HD=1` logs it): when this frame's began,
/// their total since the last log and the longest frame of it, in µs.
static T0: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static SPENT_US: AtomicU64 = AtomicU64::new(0);
static SPENT_MAX: AtomicU64 = AtomicU64::new(0);

fn spent() {
    if let Some(t) = T0.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let us = t.elapsed().as_micros() as u64;
        SPENT_US.fetch_add(us, Ordering::Relaxed);
        SPENT_MAX.fetch_max(us, Ordering::Relaxed);
    }
}

fn setup(args: Res<crate::Args>) {
    // Before the first-run screen has the data, its paths aren't known:
    // `crate::setup` sets them once it has.
    if args.setup.is_none() {
        set_paths(&args);
    }
    // On from the start, so the first loads are noted.
    ON.store(crate::mods::on(&args, Mod::HdTextures), Ordering::Relaxed);
}

/// The data's root and the world's file, for the keys.
pub fn set_paths(args: &crate::Args) {
    let _ = ROOT.set(crate::audio::extracted(args).to_path_buf());
    let _ = WORLD.set(PathBuf::from(&args.world));
}

/// The mod on, or slots still to put back.
fn active(args: Res<crate::Args>, hd: Res<Hd>, touched: Res<Touched>) -> bool {
    crate::mods::on(&args, Mod::HdTextures) || !hd.slots.is_empty() || ON.load(Ordering::Relaxed) || !touched.now.is_empty() || touched.queued > 0
}

/// Materials touched a frame at most ([`touch`]).
const TOUCH_PER_FRAME: usize = 64;
/// Frames a slot counts as in view after it was last seen, for loading.
const SEEN_FOR: u64 = 2;
/// Frames out of view before an HD image may give way to another.
const EVICT_AFTER: u64 = 120;
/// Images being made at once.
const IN_FLIGHT: usize = 6;
/// Bytes of finished HD images put in place a frame at most (a texture's
/// upload happens in the frame that takes it).
const UPLOAD_PER_FRAME: u64 = 8 << 20;
/// Frames an image that didn't fit the budget waits before it's tried again.
const RETRY_AFTER: u64 = 120;

enum State {
    /// The PS2 image shows.
    Idle,
    Loading(Task<Result<Prepared, String>>),
    /// Made, waiting for its frame.
    Ready(Prepared),
    /// The HD image shows: its bytes.
    Hd { bytes: u64 },
    /// Didn't fit the budget: tried again after this frame.
    Waiting(u64),
    /// The DDS couldn't be read or made.
    Failed,
}

struct Slot {
    key: String,
    entry: Entry,
    ps2: Image,
    use_: Use,
    always: bool,
    /// The frame it was last in view.
    seen: u64,
    state: State,
}

impl Slot {
    fn showing_hd(&self) -> bool {
        matches!(self.state, State::Hd { .. })
    }
}

#[derive(Resource, Default)]
struct Hd {
    frame: u64,
    /// The pack's folder and its mapping, once read (None: unreadable).
    pack: Option<(PathBuf, Option<Arc<Mapping>>)>,
    /// The player's overrides' folder and its files.
    overrides: Option<(PathBuf, Arc<Overrides>)>,
    /// The options `use_pack`, `ambiguous` and `snow` (the entries they
    /// leave out).
    use_pack: bool,
    ambiguous: bool,
    snow: bool,
    budget: u64,
    slots: HashMap<AssetId<Image>, Slot>,
    /// The HD images' bytes in place.
    resident: u64,
    /// Counts for the log: images put in place, put back, failed.
    made: usize,
    evicted: usize,
    failed: usize,
    logged: f64,
}

/// The images put in place or back this frame, by their level offset, for
/// [`touch`], and the materials waiting for it.
#[derive(Resource, Default)]
pub(crate) struct Touched {
    now: HashMap<AssetId<Image>, f32>,
    queued: usize,
}

impl Touched {
    /// The images put in place or back this frame.
    pub(crate) fn swapped(&self) -> impl Iterator<Item = AssetId<Image>> + '_ {
        self.now.keys().copied()
    }
}

pub(crate) fn log_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SSX3_HD").is_some())
}

/// A folder from its option: as given when absolute or found from the
/// working directory (holding `marker`, when given), else beside the
/// extracted dump.
fn folder(option: &str, marker: Option<&str>) -> PathBuf {
    let p = PathBuf::from(option);
    let found = |d: &Path| marker.map_or_else(|| d.is_dir(), |m| d.join(m).exists());
    if p.is_absolute() || found(&p) {
        return p;
    }
    ROOT.get().and_then(|r| std::path::absolute(r).ok()).and_then(|r| r.parent().map(|d| d.join(&p))).filter(|d| found(d)).unwrap_or(p)
}

/// The name of image `k` of the shape file at `rel` (a key's path, lower
/// case) under the extracted dump, for the overrides named by it.
fn ssh_name(rel: &str, k: usize) -> Option<String> {
    let data = ssx3_formats::data::read(ROOT.get()?.join(rel)).ok()?;
    let images = ssx3_formats::ssh::decode_raw(&data).ok()?;
    Some(images.get(k)?.name().to_string())
}

/// The run's mod and options, the textures noted, the PS2 images dropped.
fn track(args: Res<crate::Args>, mut hd: ResMut<Hd>, mut touched: ResMut<Touched>, mut images: ResMut<Assets<Image>>, mut events: MessageReader<AssetEvent<Image>>, time: Res<Time<Real>>) {
    *T0.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
    let hd = &mut *hd;
    hd.frame += 1;
    touched.now.clear();
    if log_on() && time.delta_secs() > 0.020 {
        info!("hd-textures: frame {} took {:.1} ms", hd.frame - 1, time.delta_secs() * 1e3);
    }
    let on = crate::mods::on(&args, Mod::HdTextures);
    ON.store(on, Ordering::Relaxed);
    for e in events.read() {
        if let AssetEvent::Removed { id } = e
            && let Some(s) = hd.slots.remove(id)
        {
            if let State::Hd { bytes, .. } = s.state {
                hd.resident -= bytes;
            }
            SCALES.write().unwrap_or_else(|e| e.into_inner()).remove(id);
        }
    }
    if !on {
        // Off: every PS2 image back, nothing kept.
        NOTED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        for (id, s) in hd.slots.drain() {
            if s.showing_hd() {
                let _ = images.insert(id, s.ps2);
                touched.now.insert(id, 0.0);
            }
        }
        SCALES.write().unwrap_or_else(|e| e.into_inner()).clear();
        hd.resident = 0;
        hd.pack = None;
        hd.overrides = None;
        return;
    }
    let o = &args.mod_options;
    hd.budget = (o.get(Mod::HdTextures, "budget") as u64) << 20;
    let use_pack = o.get(Mod::HdTextures, "use_pack") != 0.0;
    let ambiguous = o.get(Mod::HdTextures, "ambiguous") != 0.0;
    let snow = o.get(Mod::HdTextures, "snow") != 0.0;
    let dir = folder(o.text(Mod::HdTextures, "pack"), Some(hd_textures::MAPPING));
    let own = folder(o.text(Mod::HdTextures, "overrides"), None);
    if hd.overrides.as_ref().is_none_or(|(d, _)| *d != own) {
        let t = std::time::Instant::now();
        let found = Overrides::read(&own);
        if !found.is_empty() {
            info!("hd-textures: {} overrides in {} ({:.0} ms)", found.len(), own.display(), t.elapsed().as_secs_f64() * 1e3);
        }
        hd.overrides = Some((own, Arc::new(found)));
    }
    if hd.pack.as_ref().is_none_or(|(d, _)| *d != dir) {
        let t = std::time::Instant::now();
        let mapping = match Mapping::read(&dir) {
            Ok(m) => {
                info!("hd-textures: {} textures mapped in {} ({:.0} ms)", m.entries.len(), dir.display(), t.elapsed().as_secs_f64() * 1e3);
                Some(Arc::new(m))
            }
            Err(e) => {
                warn!("hd-textures: no pack: {e}");
                None
            }
        };
        hd.pack = Some((dir, mapping));
    }
    // The pack, the ambiguous matches or the snow switched off: theirs back
    // to the PS2's.
    if (use_pack, ambiguous, snow) != (hd.use_pack, hd.ambiguous, hd.snow) {
        (hd.use_pack, hd.ambiguous, hd.snow) = (use_pack, ambiguous, snow);
        for (id, s) in hd.slots.iter_mut().filter(|(_, s)| !s.entry.used(use_pack, ambiguous, snow)) {
            if let State::Hd { bytes, .. } = s.state {
                hd.resident -= bytes;
                let _ = images.insert(*id, s.ps2.clone());
                touched.now.insert(*id, 0.0);
                SCALES.write().unwrap_or_else(|e| e.into_inner()).remove(id);
            }
            s.state = State::Idle;
        }
    }
    let noted = std::mem::take(&mut *NOTED.lock().unwrap_or_else(|e| e.into_inner()));
    let mapping = hd.pack.as_ref().and_then(|(_, m)| m.clone());
    let overrides = hd.overrides.as_ref().map(|(_, o)| o.clone()).filter(|o| !o.is_empty());
    for n in noted {
        // The player's own file first, then the pack's.
        let own = overrides.as_ref().and_then(|o| {
            let (rel, k) = n.key.rsplit_once('#')?;
            o.find(&n.key, || ssh_name(rel, k.parse().ok()?))
        });
        let entry = match own {
            // Absolute: the pack's folder is joined to it.
            Some(file) => Entry::own(std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf()).to_string_lossy().into_owned()),
            None => match mapping.as_ref().and_then(|m| m.get(&n.key, true)) {
                Some(e) => e.clone(),
                None => continue,
            },
        };
        hd.slots.insert(n.id, Slot { key: n.key, entry, ps2: n.ps2, use_: n.use_, always: n.always, seen: 0, state: State::Idle });
    }
    if log_on() && time.elapsed_secs_f64() - hd.logged >= 2.0 {
        hd.logged = time.elapsed_secs_f64();
        let loading = hd.slots.values().filter(|s| matches!(s.state, State::Loading(_) | State::Ready(_))).count();
        let shown = hd.slots.values().filter(|s| s.showing_hd()).count();
        info!("hd-textures: its systems {} µs in 2 s, {} µs in a frame at most; {} materials to touch", SPENT_US.swap(0, Ordering::Relaxed), SPENT_MAX.swap(0, Ordering::Relaxed), touched.queued);
        info!("hd-textures: {} slots, {shown} HD ({:.0} MB of {:.0}), {loading} loading; {} made, {} put back, {} failed", hd.slots.len(), hd.resident as f64 / 1048576.0, hd.budget as f64 / 1048576.0, hd.made, hd.evicted, hd.failed);
    }
}

/// The images a material draws with, and its level offsets' places.
pub trait HdUses: Asset {
    fn textures(&self) -> [Option<AssetId<Image>>; 2];
    /// Sets texture `k`'s level offset (the world's materials: `lod.z`,
    /// `lod.w`, added to the GS's level in the shader).
    fn set_offset(&mut self, _k: usize, _offset: f32) {}
}

fn id(h: &Option<Handle<Image>>) -> Option<AssetId<Image>> {
    h.as_ref().map(Handle::id)
}

impl HdUses for crate::render::gs::ModelMaterial {
    fn textures(&self) -> [Option<AssetId<Image>>; 2] {
        [id(&self.texture), id(&self.env)]
    }
    fn set_offset(&mut self, k: usize, offset: f32) {
        self.params.lod[2 + k] = offset;
    }
}

impl HdUses for crate::render::gs::SkyMaterial {
    fn textures(&self) -> [Option<AssetId<Image>>; 2] {
        [id(&self.texture), None]
    }
    fn set_offset(&mut self, k: usize, offset: f32) {
        self.params.lod[2 + k] = offset;
    }
}

impl HdUses for crate::render::gs::TerrainMaterial {
    fn textures(&self) -> [Option<AssetId<Image>>; 2] {
        [Some(self.texture.id()), id(&self.env)]
    }
    fn set_offset(&mut self, k: usize, offset: f32) {
        self.params.lod[2 + k] = offset;
    }
}

impl HdUses for crate::render::gs::TerrainShadowMaterial {
    fn textures(&self) -> [Option<AssetId<Image>>; 2] {
        [Some(self.texture.id()), id(&self.env)]
    }
    fn set_offset(&mut self, k: usize, offset: f32) {
        self.params.lod[2 + k] = offset;
    }
}

impl HdUses for crate::render::gs::RiderMaterial {
    fn textures(&self) -> [Option<AssetId<Image>>; 2] {
        [id(&self.texture), None]
    }
}

impl HdUses for crate::render::gs::UnlitMaterial {
    fn textures(&self) -> [Option<AssetId<Image>>; 2] {
        [id(&self.texture), None]
    }
}

impl HdUses for ColorMaterial {
    fn textures(&self) -> [Option<AssetId<Image>>; 2] {
        [id(&self.texture), None]
    }
}

fn mark(hd: &mut Hd, textures: [Option<AssetId<Image>>; 2]) {
    let frame = hd.frame;
    for t in textures.into_iter().flatten() {
        if let Some(s) = hd.slots.get_mut(&t) {
            s.seen = frame;
        }
    }
}

/// The textures of the meshes in view drawn with material `M`.
fn seen_by<M: HdUses + Material>(meshes: Query<(&MeshMaterial3d<M>, &ViewVisibility)>, materials: Res<Assets<M>>, mut hd: ResMut<Hd>) {
    if hd.slots.is_empty() {
        return;
    }
    for (m, v) in &meshes {
        if v.get()
            && let Some(m) = materials.get(&m.0)
        {
            mark(&mut hd, m.textures());
        }
    }
}

/// The flag-8 meshes' textures (`crate::render::gs_layer7`, drawn by its own pass:
/// shown is as near to in view as they get).
fn seen_layer7(meshes: Query<(&MeshMaterial3d<crate::render::gs::ModelMaterial>, &InheritedVisibility), With<crate::render::gs_layer7::Layer7Piece>>, materials: Res<Assets<crate::render::gs::ModelMaterial>>, mut hd: ResMut<Hd>) {
    if hd.slots.is_empty() {
        return;
    }
    for (m, v) in &meshes {
        if v.get()
            && let Some(m) = materials.get(&m.0)
        {
            mark(&mut hd, m.textures());
        }
    }
}

/// The sprites' and 2D shapes' textures in view (the HUD, the front end,
/// the loading screens).
fn seen_2d(sprites: Query<(&Sprite, &ViewVisibility)>, shapes: Query<(&MeshMaterial2d<ColorMaterial>, &ViewVisibility)>, materials: Res<Assets<ColorMaterial>>, mut hd: ResMut<Hd>) {
    if hd.slots.is_empty() {
        return;
    }
    for (s, v) in &sprites {
        if v.get() {
            mark(&mut hd, [Some(s.image.id()), None]);
        }
    }
    for (m, v) in &shapes {
        if v.get()
            && let Some(m) = materials.get(&m.0)
        {
            mark(&mut hd, m.textures());
        }
    }
}

/// The HD images: made for the slots in view, put in place a few MB a
/// frame, held to the budget.
fn load(mut hd: ResMut<Hd>, mut touched: ResMut<Touched>, mut images: ResMut<Assets<Image>>, formats: Option<Res<CompressedImageFormatSupport>>) {
    let hd = &mut *hd;
    let Some((dir, _)) = hd.pack.clone() else { return };
    let bc = formats.is_some_and(|f| f.0.contains(CompressedImageFormats::BC));
    let frame = hd.frame;
    let (use_pack, ambiguous, snow) = (hd.use_pack, hd.ambiguous, hd.snow);
    // Finished images, and new ones to make while there's room.
    let mut in_flight = 0;
    for s in hd.slots.values_mut() {
        if let State::Loading(task) = &mut s.state {
            if task.is_finished() {
                let State::Loading(task) = std::mem::replace(&mut s.state, State::Idle) else { unreachable!() };
                s.state = match block_on(task) {
                    Ok(p) => State::Ready(p),
                    Err(e) => {
                        warn!("hd-textures: {} ({}): {e}", s.key, s.entry.dds);
                        hd.failed += 1;
                        State::Failed
                    }
                };
            } else {
                in_flight += 1;
            }
        }
    }
    let mut wanted: Vec<(u64, AssetId<Image>)> = hd
        .slots
        .iter()
        .filter(|(_, s)| s.entry.used(use_pack, ambiguous, snow) && (s.always || s.seen + SEEN_FOR >= frame && s.seen > 0))
        .filter(|(_, s)| match s.state {
            State::Idle => true,
            State::Waiting(until) => frame >= until,
            _ => false,
        })
        .map(|(id, s)| (u64::MAX - s.seen, *id))
        .collect();
    wanted.sort_unstable();
    let pool = AsyncComputeTaskPool::get();
    for (_, id) in wanted.into_iter().take(IN_FLIGHT.saturating_sub(in_flight)) {
        let s = hd.slots.get_mut(&id).expect("listed");
        let Some(ps2) = ps2_of(&s.ps2, s.use_) else {
            s.state = State::Failed;
            continue;
        };
        let (path, entry) = (dir.join(&s.entry.dds), s.entry.clone());
        s.state = State::Loading(pool.spawn(async move {
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let png = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
            hd_textures::prepare_file(&bytes, png, &entry, &ps2, bc)
        }));
    }
    // Put finished ones in place, most recently seen first, a few MB a frame.
    let mut ready: Vec<(u64, AssetId<Image>)> = hd.slots.iter().filter(|(_, s)| matches!(s.state, State::Ready(_))).map(|(id, s)| (u64::MAX - s.seen, *id)).collect();
    ready.sort_unstable();
    let mut uploaded = 0u64;
    for (_, id) in ready {
        if uploaded >= UPLOAD_PER_FRAME {
            break;
        }
        let bytes = match &hd.slots[&id].state {
            State::Ready(p) => p.data.len() as u64,
            _ => continue,
        };
        if hd.resident + bytes > hd.budget && !evict(hd, &mut images, &mut touched, bytes) {
            let s = hd.slots.get_mut(&id).expect("listed");
            s.state = State::Waiting(frame + RETRY_AFTER);
            continue;
        }
        let s = hd.slots.get_mut(&id).expect("listed");
        let State::Ready(p) = std::mem::replace(&mut s.state, State::Idle) else { unreachable!() };
        let ps2_size = s.ps2.size();
        let scale = Vec2::new(p.width as f32 / ps2_size.x.max(1) as f32, p.height as f32 / ps2_size.y.max(1) as f32);
        let bias = match s.use_ {
            Use::Raw { gs_lod: true } => scale.x.log2(),
            _ => 0.0,
        };
        let image = hd_image(p, &s.ps2);
        if images.insert(id, image).is_err() {
            continue;
        }
        s.state = State::Hd { bytes };
        hd.resident += bytes;
        hd.made += 1;
        uploaded += bytes;
        touched.now.insert(id, bias);
        if log_on() {
            info!("hd-textures: frame {frame} in place {} ({}x{}, {} KB)", s.key, s.ps2.size().x, s.ps2.size().y, bytes >> 10);
        }
        SCALES.write().unwrap_or_else(|e| e.into_inner()).insert(id, scale);
    }
}

/// Puts HD images out of view longest back to the PS2's until `bytes` more
/// fit the budget; false if they can't.
fn evict(hd: &mut Hd, images: &mut Assets<Image>, touched: &mut Touched, bytes: u64) -> bool {
    let frame = hd.frame;
    let mut old: Vec<(u64, AssetId<Image>, u64)> =
        hd.slots.iter().filter_map(|(id, s)| match s.state { State::Hd { bytes, .. } if !s.always && s.seen + EVICT_AFTER < frame => Some((s.seen, *id, bytes)), _ => None }).collect();
    let free: u64 = old.iter().map(|o| o.2).sum();
    if hd.resident + bytes > hd.budget + free {
        return false;
    }
    old.sort_unstable();
    for (_, id, b) in old {
        if hd.resident + bytes <= hd.budget {
            break;
        }
        let s = hd.slots.get_mut(&id).expect("listed");
        let _ = images.insert(id, s.ps2.clone());
        s.state = State::Idle;
        hd.resident -= b;
        hd.evicted += 1;
        touched.now.insert(id, 0.0);
        SCALES.write().unwrap_or_else(|e| e.into_inner()).remove(&id);
    }
    true
}

/// The PS2 image as `prepare` takes it: its first level, how it's drawn.
fn ps2_of(image: &Image, use_: Use) -> Option<hd_textures::Ps2> {
    let size = image.size();
    let (w, h) = (size.x as usize, size.y as usize);
    let rgba = image.data.as_ref()?.get(..w * h * 4)?.to_vec();
    let levels = image.texture_descriptor.mip_level_count.max(1) as usize;
    let smallest = matches!(use_, Use::Raw { gs_lod: true }).then(|| ((w >> (levels - 1)).max(1), (h >> (levels - 1)).max(1)));
    Some(hd_textures::Ps2 { width: w, height: h, rgba, raw: matches!(use_, Use::Raw { .. }), smallest })
}

/// The HD image: the PS2 image's colour space (sRGB for the 2D's) and
/// sampler, trilinear across its levels.
fn hd_image(p: Prepared, ps2: &Image) -> Image {
    let srgb = ps2.texture_descriptor.format.is_srgb();
    let format = match (p.format, srgb) {
        (Format::Bc1, false) => TextureFormat::Bc1RgbaUnorm,
        (Format::Bc1, true) => TextureFormat::Bc1RgbaUnormSrgb,
        (Format::Bc2, false) => TextureFormat::Bc2RgbaUnorm,
        (Format::Bc2, true) => TextureFormat::Bc2RgbaUnormSrgb,
        (Format::Bc3, false) => TextureFormat::Bc3RgbaUnorm,
        (Format::Bc3, true) => TextureFormat::Bc3RgbaUnormSrgb,
        (Format::Bc7, false) => TextureFormat::Bc7RgbaUnorm,
        (Format::Bc7, true) => TextureFormat::Bc7RgbaUnormSrgb,
        (_, false) => TextureFormat::Rgba8Unorm,
        (_, true) => TextureFormat::Rgba8UnormSrgb,
    };
    let mut image = Image::new_uninit(Extent3d { width: p.width, height: p.height, depth_or_array_layers: 1 }, TextureDimension::D2, format, bevy::asset::RenderAssetUsages::RENDER_WORLD);
    image.texture_descriptor.mip_level_count = p.levels;
    image.data = Some(p.data);
    // The game's address modes; filtered across the larger image's levels.
    // The default sampler (the app's: linear, repeating, trilinear) stays
    // the default: a sampler per image, hundreds, once kept the terrain
    // from drawing (`gs::raw_image`).
    image.sampler = match &ps2.sampler {
        ImageSampler::Default => ImageSampler::Default,
        ImageSampler::Descriptor(d) => {
            let mut d = d.clone();
            (d.mag_filter, d.min_filter, d.mipmap_filter) = (ImageFilterMode::Linear, ImageFilterMode::Linear, bevy::image::ImageFilterMode::Linear);
            ImageSampler::Descriptor(d)
        }
    };
    image
}

/// A material to touch, with its textures' level offsets (none: unchanged).
type Touch<M> = (AssetId<M>, [Option<f32>; 2]);

/// Touches the materials of type `M` drawing an image put in place or back
/// (Bevy binds a material's images when it prepares it), with the image's
/// level offset: a few a frame ([`TOUCH_PER_FRAME`]), as preparing hundreds
/// at once (a terrain texture's cells) takes a frame's time; the rest
/// draw the PS2 image until their turn (the old binding holds it). All at
/// once when the mod goes off.
fn touch<M: HdUses>(mut touched: ResMut<Touched>, mut materials: ResMut<Assets<M>>, mut queue: Local<Vec<Touch<M>>>) {
    let before = queue.len();
    if !touched.now.is_empty() {
        let now = &touched.now;
        let hits: Vec<Touch<M>> = materials
            .iter()
            .filter_map(|(id, m)| {
                let t = m.textures().map(|t| t.and_then(|t| now.get(&t).copied()));
                (t[0].is_some() || t[1].is_some()).then_some((id, t))
            })
            .collect();
        queue.extend(hits);
    }
    let n = if ON.load(Ordering::Relaxed) { TOUCH_PER_FRAME } else { queue.len() };
    let take = queue.len().min(n);
    for (id, offsets) in queue.drain(..take) {
        if let Some(mut m) = materials.get_mut(id) {
            for (k, o) in offsets.into_iter().enumerate() {
                if let Some(o) = o {
                    m.set_offset(k, o);
                }
            }
        }
    }
    touched.queued = touched.queued + queue.len() - before;
}
