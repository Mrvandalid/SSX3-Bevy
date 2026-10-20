//! The `crisp-ui` mod's drawing (`docs/mods.md`; the generation is
//! `ssx3_mods::crisp_ui`'s): the 2D's text, flat pictures and buttons as
//! geometry at the window's resolution.
//!
//! [`CrispStore`] makes, once the mod is first on, the fonts' distance
//! fields, the UI files' traced pictures and the port's glyphs, on a thread
//! of its own (from the cache when made before); until it is ready nothing
//! changes. Each canvas and the HUD then hand their items to their
//! [`Crisp`] first ([`Crisp::draw`]): the runs of text, traced pictures and
//! buttons it can draw become meshes (one per run of items at one layer, in
//! the order drawn), the rest are drawn as before. With the mod off
//! [`Crisp::draw`] takes nothing and spawns nothing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::ecs::system::SystemParam;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use ssx3_hud::ui::Item;
use ssx3_hud::Source;
use ssx3_mods::crisp_ui::{self, Out, Region, Settings, Shape};
use ssx3_mods::crisp_ui::words::{self, TracedWord, WordKind, WordPicture, WordStyle};
use ssx3_mods::vector_font::{self, Fitted, GameFont, Pen, Placed as VPlaced};

pub struct CrispUiPlugin;

impl Plugin for CrispUiPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "crisp_ui.wgsl");
        app.add_plugins(Material2dPlugin::<SdfMaterial>::default()).init_resource::<CrispStore>().init_resource::<CrispMeshes>().add_systems(PreUpdate, prepare);
    }
}

/// The text's distance fields, or plain vertex colours (`params.y` 0),
/// either × `tint` (a piece's colour).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct SdfMaterial {
    /// x: the edge's softness in screen pixels; y: 1 to read the field.
    #[uniform(0)]
    pub params: Vec4,
    /// The vertex colours' multiplier (straight sRGB, as they are).
    #[uniform(3)]
    pub tint: Vec4,
    /// The mesh's x and y to the sprites' space: x' = a·x + b·y + c (the
    /// first's x, y, z), y' the second's (a piece's place; else
    /// [`IDENTITY`]).
    #[uniform(4)]
    pub place_x: Vec4,
    #[uniform(5)]
    pub place_y: Vec4,
    /// A picture of characters' outline colour (straight sRGB, × `tint`;
    /// `params.w` 1 or 2).
    #[uniform(6)]
    pub edge: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub field: Option<Handle<Image>>,
}

impl SdfMaterial {
    /// Vertex colours, in place.
    fn solid() -> SdfMaterial {
        SdfMaterial { params: Vec4::ZERO, tint: Vec4::ONE, place_x: IDENTITY[0], place_y: IDENTITY[1], edge: Vec4::ZERO, field: None }
    }
}

impl Material2d for SdfMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/mods/crisp_ui.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/mods/crisp_ui.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// A UI file's traced pictures and its buttons' glyphs, by image.
#[derive(Default)]
pub struct Pictures {
    /// Each image's traced rectangles: the rectangle (fractions of the
    /// image) and its shape.
    vectors: Vec<Vec<([f32; 4], Arc<Shape>)>>,
    /// The game's pictures of the pad's buttons: image, rectangle, the
    /// port's glyph fitted to it.
    buttons: Vec<Button>,
    /// Its pictures of characters (`ssx3_mods::crisp_ui::words`).
    words: Vec<WordMade>,
}

/// A picture of characters: its image and rectangle (fractions), what it
/// says, its look, and its traced fields when they passed their check
/// (made on the thread, an image once ready).
struct WordMade {
    image: u8,
    uv: [f32; 4],
    /// The record's rectangle as fractions of the picture's whole pixels
    /// (the fields' and the look's box; the record's may start and end
    /// within a pixel).
    inner: [f32; 4],
    word: &'static WordPicture,
    style: WordStyle,
    traced: Option<TracedWord>,
    field: Option<Handle<Image>>,
}

/// A button's picture: its image, its pixels, its rectangle (fractions of
/// the image) and the glyph fitted to it.
type Button = (u8, [u32; 4], [f32; 4], Arc<Shape>);

/// The runs' entities as the draws reach them.
type RunItems<'w, 's> = Query<'w, 's, (&'static mut Mesh2d, &'static mut MeshMaterial2d<SdfMaterial>, &'static mut Transform, &'static mut Visibility), (With<CrispItem>, Without<MeshMaterial2d<ColorMaterial>>)>;

/// What the thread makes.
struct Made {
    fonts: [Option<crisp_ui::Sdf>; 2],
    pictures: HashMap<String, Pictures>,
    glyphs: Vec<Option<Arc<Shape>>>,
    took: std::time::Duration,
}

enum Build {
    Idle,
    Running(std::sync::Mutex<mpsc::Receiver<Made>>),
    Ready,
}

/// The mod's made things and this frame's settings.
#[derive(Resource)]
pub struct CrispStore {
    pub settings: Settings,
    build: Build,
    fonts: [Option<Handle<SdfMaterial>>; 2],
    solid: Option<Handle<SdfMaterial>>,
    pictures: HashMap<String, Pictures>,
    /// [`ssx3_hud::draw::PORT_BUTTONS`]' glyphs, by index.
    port: Vec<Option<Arc<Shape>>>,
    /// The vector faces (the `font` option).
    pub vector: VectorFonts,
}

/// The vector face's state (`font`): its settings, and per game font (0
/// `FEFONT`, 1 `HUDFONT`) the font's metrics, the face fitted to it (made
/// at once, on this thread, when the settings ask for another: a few tens
/// of milliseconds, so a render is the same every run) and its material.
#[derive(Default)]
pub struct VectorFonts {
    settings: Option<vector_font::Settings>,
    game: [Option<Arc<GameFont>>; 2],
    made: [Option<(usize, u32, u32)>; 2],
    fitted: [Option<Arc<Fitted>>; 2],
    materials: [Option<Handle<SdfMaterial>>; 2],
    /// The HUD's pictures of characters' face (fitted to `HUDFONT`, its
    /// fields wider for their outlines): what it was made for, it and its
    /// field.
    words_made: Option<(usize, u32, u32)>,
    words_fitted: Option<Arc<Fitted>>,
    words_field: Option<Handle<Image>>,
}

impl VectorFonts {
    /// On, with a face ready for font `f`.
    fn ready(&self, f: usize) -> bool {
        self.settings.is_some_and(|s| s.on[f]) && self.fitted[f].is_some() && self.materials[f].is_some()
    }

    /// The HUD's pictures of characters may be set in the face.
    fn words(&self) -> bool {
        self.settings.is_some_and(|s| s.words) && self.words_fitted.is_some() && self.words_field.is_some()
    }

    fn any(&self) -> bool {
        self.ready(0) || self.ready(1) || self.words()
    }
}

impl Default for CrispStore {
    fn default() -> Self {
        CrispStore { settings: Settings::OFF, build: Build::Idle, fonts: [None, None], solid: None, pictures: HashMap::new(), port: Vec::new(), vector: VectorFonts::default() }
    }
}

impl CrispStore {
    /// `crisp-ui`'s things made and wanted.
    fn crisp_ready(&self) -> bool {
        self.settings.any() && matches!(self.build, Build::Ready)
    }

    /// Made and wanted (the traced things or the vector face): the draws may take
    /// items.
    pub fn active(&self) -> bool {
        self.crisp_ready() || self.vector.any()
    }

    /// The port's own buttons in the glyph texts (`ssx3_hud::Assets::port_glyphs`).
    pub fn port_glyphs(&self) -> bool {
        self.crisp_ready() && self.settings.glyphs
    }
}

/// The folder the game's data is under (`--world`'s six levels up), as
/// the loaders find it.
fn data_root(args: &crate::Args) -> PathBuf {
    Path::new(&args.world).ancestors().nth(6).unwrap_or(Path::new("extracted")).to_path_buf()
}

/// The mod's settings each frame; the making started the first time it is
/// on, and its results put in place when the thread is done; the text's
/// softness followed.
fn prepare(args: Res<crate::Args>, mut store: ResMut<CrispStore>, mut images: ResMut<Assets<Image>>, mut materials: ResMut<Assets<SdfMaterial>>) {
    let settings = Settings::of(crate::mods::on(&args, crate::mods::Mod::CrispUi), &args.mod_options);
    if store.settings != settings {
        store.settings = settings;
        let soft = settings.softness;
        for h in store.fonts.iter().chain(&store.vector.materials).flatten() {
            if let Some(mut m) = materials.get_mut(h) {
                m.params.x = soft;
            }
        }
    }
    prepare_vector(&args, &mut store, &mut images, &mut materials);
    if !settings.any() {
        return;
    }
    match &store.build {
        Build::Idle => {
            let (tx, rx) = mpsc::channel();
            let root = data_root(&args);
            let cache = crisp_ui::cache_dir();
            std::thread::spawn(move || {
                let _ = tx.send(make(&root, cache.as_deref()));
            });
            store.build = Build::Running(std::sync::Mutex::new(rx));
        }
        Build::Running(rx) => {
            let Some(made) = rx.lock().ok().and_then(|r| r.try_recv().ok()) else { return };
            info!("crisp-ui: made in {:.0} ms (cache {:?})", made.took.as_secs_f32() * 1000.0, crisp_ui::cache_dir());
            let soft = store.settings.softness;
            for (k, f) in made.fonts.into_iter().enumerate() {
                store.fonts[k] = f.map(|sdf| {
                    let mut image = Image::new(Extent3d { width: sdf.width, height: sdf.height, depth_or_array_layers: 1 }, TextureDimension::D2, sdf.data, TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
                    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
                    materials.add(SdfMaterial { params: Vec4::new(soft, 1.0, 0.0, 0.0), field: Some(images.add(image)), ..SdfMaterial::solid() })
                });
            }
            store.solid = Some(materials.add(SdfMaterial::solid()));
            let mut pictures = made.pictures;
            for w in pictures.values_mut().flat_map(|p| p.words.iter_mut()) {
                if let Some(t) = w.traced.take() {
                    let mut image = Image::new(Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 }, TextureDimension::D2, t.data, TextureFormat::Rg8Unorm, RenderAssetUsages::RENDER_WORLD);
                    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
                    w.field = Some(images.add(image));
                }
            }
            store.pictures = pictures;
            store.port = ssx3_hud::draw::PORT_BUTTONS.iter().map(|(_, g, _)| crisp_ui::GLYPHS.iter().position(|(n, _)| n == g).and_then(|i| made.glyphs[i].clone())).collect();
            store.build = Build::Ready;
        }
        Build::Ready => {}
    }
}

/// The vector face's settings (`crisp-ui`'s `font`) followed: a game font's face fitted
/// again (and its field put in a new image) when its face, weight or size
/// changes; the game fonts' metrics read the first time.
fn prepare_vector(args: &crate::Args, store: &mut CrispStore, images: &mut Assets<Image>, materials: &mut Assets<SdfMaterial>) {
    let vs = vector_font::Settings::of(crate::mods::on(args, crate::mods::Mod::CrispUi), &args.mod_options);
    if store.vector.settings == Some(vs) {
        return;
    }
    store.vector.settings = Some(vs);
    let soft = store.settings.softness;
    for (f, name) in ["FEFONT", "HUDFONT"].into_iter().enumerate() {
        let key = vs.fit_key(f);
        if key.is_none() || store.vector.made[f] == key {
            continue;
        }
        if store.vector.game[f].is_none() {
            let root = data_root(args);
            store.vector.game[f] = ssx3_formats::data::read(root.join(format!("DATA/FONTS/{name}.SFN"))).ok().and_then(|d| ssx3_formats::sfn::parse(&d).ok()).map(|font| Arc::new(GameFont::new(&font)));
        }
        let t = std::time::Instant::now();
        let fitted = store.vector.game[f].as_ref().and_then(|g| vs.fit(f, g));
        store.vector.made[f] = key;
        let Some(fitted) = fitted else {
            store.vector.fitted[f] = None;
            continue;
        };
        info!("crisp-ui: the {name} face fitted in {:.0} ms ({} glyphs, {} × {})", t.elapsed().as_secs_f32() * 1000.0, fitted.glyphs.len(), fitted.sdf.width, fitted.sdf.height);
        let mut image = Image::new(Extent3d { width: fitted.sdf.width, height: fitted.sdf.height, depth_or_array_layers: 1 }, TextureDimension::D2, fitted.sdf.data.clone(), TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
        let field = images.add(image);
        if let Some(mut m) = store.vector.materials[f].as_ref().and_then(|h| materials.get_mut(h)) {
            m.field = Some(field);
        } else {
            store.vector.materials[f] = Some(materials.add(SdfMaterial { params: Vec4::new(soft, 1.0, 0.0, 0.0), field: Some(field), ..SdfMaterial::solid() }));
        }
        store.vector.fitted[f] = Some(Arc::new(fitted));
    }
    let key = vs.words_key();
    if key.is_some() && store.vector.words_made != key {
        store.vector.words_made = key;
        if store.vector.game[1].is_none() {
            let root = data_root(args);
            store.vector.game[1] = ssx3_formats::data::read(root.join("DATA/FONTS/HUDFONT.SFN")).ok().and_then(|d| ssx3_formats::sfn::parse(&d).ok()).map(|font| Arc::new(GameFont::new(&font)));
        }
        let t = std::time::Instant::now();
        let fitted = store.vector.game[1].as_ref().and_then(|g| vs.fit_words(g));
        store.vector.words_fitted = fitted.map(|fitted| {
            info!("crisp-ui: the face for the HUD's pictures of characters fitted in {:.0} ms ({} × {})", t.elapsed().as_secs_f32() * 1000.0, fitted.sdf.width, fitted.sdf.height);
            let mut image = Image::new(Extent3d { width: fitted.sdf.width, height: fitted.sdf.height, depth_or_array_layers: 1 }, TextureDimension::D2, fitted.sdf.data.clone(), TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
            image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
            store.vector.words_field = Some(images.add(image));
            Arc::new(fitted)
        });
    }
}

/// The game's pictures of the pad's buttons in the UI files' shape files
/// (the image `helpbutton_ps2` in each): the glyph each shows and its
/// pixels (the screens' records `triangle NML`, `square NML`, `x NML`,
/// `circle NML`, `bsl2`, `bsl1`, `bsr1`, `bsr2`; the rest by place).
const BUTTON_PICTURES: [(&str, [u32; 4]); 11] = [
    ("tri", [12, 123, 33, 143]),
    ("square", [34, 123, 55, 143]),
    ("x", [56, 123, 77, 143]),
    ("circle", [78, 123, 98, 143]),
    ("l1", [151, 157, 179, 173]),
    ("l2", [151, 174, 179, 190]),
    ("r1", [121, 157, 149, 173]),
    ("r2", [121, 174, 149, 190]),
    ("select", [103, 128, 122, 139]),
    ("start", [125, 127, 145, 141]),
    ("dpad", [48, 155, 90, 197]),
];

/// Everything made from the data (the thread's work): the fonts' fields,
/// each UI file's traced pictures, the glyphs.
fn make(root: &Path, cache: Option<&Path>) -> Made {
    let t = std::time::Instant::now();
    let read = |p: &str| ssx3_formats::data::read(root.join(p)).ok();
    let font = |n: &str| read(&format!("DATA/FONTS/{n}.SFN")).and_then(|d| ssx3_formats::sfn::parse(&d).ok()).map(|f| crisp_ui::font_sdf_cached(&f, cache));
    let fonts = [font("FEFONT"), font("HUDFONT")];
    let glyphs: Vec<Option<Arc<Shape>>> = crisp_ui::GLYPHS.iter().map(|(n, _)| crisp_ui::glyph(n).map(|(s, _)| Arc::new(s))).collect();
    let glyph = |name: &str| crisp_ui::GLYPHS.iter().position(|(n, _)| *n == name).and_then(|i| crisp_ui::glyph(crisp_ui::GLYPHS[i].0));
    let mut pictures = HashMap::new();
    for ui in ["FE", "FL", "GL", "SU", "OV"] {
        let (Some(lui), Some(ssh)) = (read(&format!("DATA/UI/{ui}.LUI")).and_then(|d| ssx3_formats::lui::parse(&d).ok()), read(&format!("DATA/UI/{ui}_1.SSH")).and_then(|d| ssx3_formats::ssh::decode(&d).ok())) else { continue };
        let sizes: Vec<(u32, u32)> = ssh.iter().map(|i| (i.width, i.height)).collect();
        let mut p = Pictures { vectors: vec![Vec::new(); ssh.len()], buttons: Vec::new(), words: Vec::new() };
        // The HUD's pictures of characters (its file's only: the HUD draws
        // from `OV`).
        for word in crisp_ui::WORD_PICTURES.iter().filter(|_| ui == "OV") {
            let Some(t) = lui.texture(word.name) else { continue };
            let Some(&(iw, ih)) = sizes.get(usize::from(t.image)) else { continue };
            let Some(r) = Region::of(t.image, t.uv, iw, ih) else { continue };
            let img = &ssh[usize::from(r.image)];
            let (w, h) = r.size();
            let rgba = r.crop(&img.rgba, img.width);
            let Some(style) = words::style(&rgba, w, h, word.text.lines().count()) else { continue };
            let traced = words::trace_cached(&rgba, w, h, &style, cache);
            let uv = bbox(t.uv[0], t.uv[1], t.uv[2], t.uv[3]);
            let (fw, fh) = ((r.px[2] - r.px[0]) as f32, (r.px[3] - r.px[1]) as f32);
            let inner = [(uv[0] * iw as f32 - r.px[0] as f32) / fw, (uv[1] * ih as f32 - r.px[1] as f32) / fh, (uv[2] * iw as f32 - r.px[0] as f32) / fw, (uv[3] * ih as f32 - r.px[1] as f32) / fh];
            p.words.push(WordMade { image: r.image, uv, inner, word, style, traced, field: None });
        }
        for r in crisp_ui::regions(&lui, &sizes) {
            let img = &ssh[usize::from(r.image)];
            let (w, h) = r.size();
            if let Some(shape) = crisp_ui::vectorize_cached(&r.crop(&img.rgba, img.width), w, h, cache).shape() {
                p.vectors[usize::from(r.image)].push((r.uv(img.width, img.height), Arc::new(shape.clone())));
            }
        }
        for (k, img) in ssh.iter().enumerate().filter(|(_, i)| i.name() == "helpbutton_ps2") {
            for (name, px) in BUTTON_PICTURES {
                let Some((shape, aspect)) = glyph(name) else { continue };
                let r = Region { image: k as u8, px };
                let (w, h) = r.size();
                p.buttons.push((k as u8, px, r.uv(img.width, img.height), Arc::new(fit(shape, aspect, w as f32 / h as f32))));
            }
        }
        pictures.insert(ui.to_string(), p);
    }
    Made { fonts, pictures, glyphs, took: t.elapsed() }
}

/// A glyph's shape (over its own box, `aspect` wide for 1 high) fitted
/// within a box `to` wide for 1 high, centred.
fn fit(mut shape: Shape, aspect: f32, to: f32) -> Shape {
    let (sx, sy) = if aspect > to { (1.0, to / aspect) } else { (aspect / to, 1.0) };
    for v in &mut shape.verts {
        v.pos = [(1.0 - sx) * 0.5 + v.pos[0] * sx, (1.0 - sy) * 0.5 + v.pos[1] * sy];
    }
    shape
}

/// A run's or a piece's entity.
#[derive(Component)]
pub struct CrispItem;

/// The traced pictures' and the glyphs' meshes as items show them, each
/// made once: by the shape, its rectangle and the item's texture
/// coordinates. A quad's is over the quad as a unit square, a textured
/// primitive's over its texture coordinates; the entity's material places
/// it (an affine map, [`Place`]) and tints it, so a picture that moves,
/// turns or fades changes no mesh.
#[derive(Resource, Default)]
pub struct CrispMeshes {
    pieces: HashMap<(usize, [u32; 4], u64), Handle<Mesh>>,
    /// The pictures of characters' meshes, by their UI file's pictures,
    /// their index and the face's fit (0 traced), with the outline's
    /// offset in the face's field.
    words: HashMap<(usize, usize, usize), (Handle<Mesh>, f32)>,
}

/// The most piece meshes kept (more are forgotten, all at once: those in
/// use keep theirs).
const MAX_PIECES: usize = 1024;

/// What the draws need.
#[derive(SystemParam)]
pub struct CrispDraw<'w, 's> {
    store: Res<'w, CrispStore>,
    cache: ResMut<'w, CrispMeshes>,
    materials: ResMut<'w, Assets<SdfMaterial>>,
    items: RunItems<'w, 's>,
}

impl CrispDraw<'_, '_> {
    pub fn store(&self) -> &CrispStore {
        &self.store
    }
}

/// How an item is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// A font's field, in runs.
    Font(usize),
    /// The vector face (`font`) for a game font, in runs.
    Vector(usize),
    /// A traced picture or a glyph through a quad.
    Piece,
    /// A traced picture through a textured primitive's triangles.
    Prim,
    /// A picture of characters (its index in the UI file's), traced
    /// (false) or set in the vector face (true).
    Word(usize, bool),
}

/// A piece's mesh, its place (the mesh's x and y to the sprites' space:
/// x' = a·x + b·y + c, y' = d·x + e·y + f), its tint and how its material
/// draws it.
struct Placed {
    mesh: Handle<Mesh>,
    place: [Vec4; 2],
    tint: [f32; 4],
    look: PieceLook,
}

/// A piece's material besides its place and tint: the shader's `params`,
/// the outline's colour and the field (a picture of characters'; none for
/// a traced picture's or a glyph's vertex colours).
#[derive(Clone, PartialEq)]
struct PieceLook {
    params: Vec4,
    edge: Vec4,
    field: Option<Handle<Image>>,
}

impl PieceLook {
    fn solid() -> PieceLook {
        PieceLook { params: Vec4::ZERO, edge: Vec4::ZERO, field: None }
    }
}

/// The place that leaves a run's mesh where it is.
const IDENTITY: [Vec4; 2] = [Vec4::new(1.0, 0.0, 0.0, 0.0), Vec4::new(0.0, 1.0, 0.0, 0.0)];

/// A canvas's or the HUD's runs: which UI file's pictures it draws, its
/// entities and what each drew last.
#[derive(Default)]
pub struct Crisp {
    /// The UI file (`FE`, `OV`, a loading screen's): its pictures.
    pub ui: String,
    slots: Vec<Slot>,
}

struct Slot {
    entity: Entity,
    /// Its own mesh (a run of text's, or a primitive's that [`placed`]
    /// can't take).
    mesh: Handle<Mesh>,
    /// Its own material (a piece's place and tint) and what it holds.
    own: Handle<SdfMaterial>,
    held: ([Vec4; 2], [f32; 4], PieceLook),
    /// What its own mesh holds (with the vector glyphs' places).
    drawn: Option<(Look, Vec<Item>, Vec<Option<VPlaced>>)>,
}

/// A run being gathered (a piece or a primitive is one alone).
struct Run {
    look: Look,
    layer: i32,
    first: usize,
    last: usize,
}

impl Crisp {
    /// For the UI file `ui`'s pictures.
    pub fn of(ui: &str) -> Crisp {
        Crisp { ui: ui.to_string(), slots: Vec::new() }
    }

    /// The entities it spawned.
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.slots.iter().map(|s| s.entity)
    }

    /// Its entities forgotten (despawned by the caller, or with the mode).
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// The items it draws, drawn; which of `items` it took (none with the
    /// mod off: an empty list). `images`: the source images by index (an
    /// image the `hd-textures` mod has replaced stays an image).
    pub fn draw(&mut self, d: &mut CrispDraw, commands: &mut Commands, meshes: &mut Assets<Mesh>, items: &[Item], images: &[(Handle<Image>, UVec2)], layers: Option<&RenderLayers>) -> Vec<bool> {
        if !d.store.active() {
            for s in &mut self.slots {
                if let Ok((_, _, _, mut v)) = d.items.get_mut(s.entity) {
                    *v = Visibility::Hidden;
                }
                s.drawn = None;
            }
            return Vec::new();
        }
        let store = &*d.store;
        let pictures = store.pictures.get(&self.ui);
        let mut taken = vec![false; items.len()];
        let mut runs: Vec<Run> = Vec::new();
        let vplaced = vector_layout(&store.vector, items);
        for (k, item) in items.iter().enumerate() {
            let look = match (&vplaced[k], item) {
                (None, Item::Quad(q)) if let Some(w) = word_look(store, pictures, images, q) => Some(w),
                (Some(_), Item::Quad(q)) => match q.source {
                    Source::Font(f) => Some(Look::Vector(f as usize)),
                    _ => None,
                },
                _ => look_of(store, pictures, images, item),
            };
            let Some(look) = look else { continue };
            let layer = match item {
                Item::Quad(q) => q.layer,
                Item::Prim(p) => p.layer,
            };
            taken[k] = true;
            match runs.last_mut() {
                Some(r) if matches!(look, Look::Font(_) | Look::Vector(_)) && r.look == look && r.layer == layer && r.last + 1 == k => r.last = k,
                _ => runs.push(Run { look, layer, first: k, last: k }),
            }
        }
        while self.slots.len() < runs.len() {
            let mesh = meshes.add(empty_mesh());
            let own = d.materials.add(SdfMaterial::solid());
            // Not culled: a piece's mesh is placed by its material.
            let mut e = commands.spawn((Mesh2d(mesh.clone()), MeshMaterial2d(own.clone()), Transform::default(), Visibility::Hidden, NoFrustumCulling, CrispItem, crate::render::mesh_changes::DynamicMesh));
            if let Some(l) = layers {
                e.insert(l.clone());
            }
            self.slots.push(Slot { entity: e.id(), mesh, own, held: (IDENTITY, [1.0; 4], PieceLook::solid()), drawn: None });
        }
        if d.cache.pieces.len() > MAX_PIECES {
            d.cache.pieces.clear();
        }
        if d.cache.words.len() > MAX_PIECES {
            d.cache.words.clear();
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Ok((mut mesh2d, mut material, mut transform, mut visibility)) = d.items.get_mut(slot.entity) else { continue };
            let Some(run) = runs.get(i) else {
                if *visibility != Visibility::Hidden {
                    *visibility = Visibility::Hidden;
                }
                continue;
            };
            // Where its first item would be among the sprites.
            let t = Transform::from_xyz(0.0, 0.0, run.layer as f32 + run.first as f32 * 1e-5);
            if *transform != t {
                *transform = t;
            }
            let placed = match (run.look, &items[run.first]) {
                (Look::Piece, Item::Quad(q)) => quad_piece(store, pictures, &mut d.cache, meshes, q),
                (Look::Prim, Item::Prim(p)) => prim_piece(store, pictures, &mut d.cache, meshes, p),
                (Look::Word(w, font), Item::Quad(q)) => word_piece(store, pictures, &mut d.cache, meshes, q, w, font),
                _ => None,
            };
            if let Some(p) = placed {
                if mesh2d.0 != p.mesh {
                    mesh2d.0 = p.mesh;
                }
                if material.0 != slot.own {
                    material.0 = slot.own.clone();
                }
                if (slot.held.0, slot.held.1, &slot.held.2) != (p.place, p.tint, &p.look)
                    && let Some(mut m) = d.materials.get_mut(&slot.own)
                {
                    [m.place_x, m.place_y] = p.place;
                    m.tint = Vec4::from_array(p.tint);
                    m.params = p.look.params;
                    m.edge = p.look.edge;
                    m.field = p.look.field.clone();
                    slot.held = (p.place, p.tint, p.look);
                }
                slot.drawn = None;
            } else {
                // Text, or a primitive whose texture coordinates don't map
                // to its places by one affine map (or not in one colour):
                // its own mesh, made again when its items change.
                let handle = match run.look {
                    Look::Font(f) => store.fonts[f].clone(),
                    Look::Vector(f) => store.vector.materials[f].clone(),
                    _ => store.solid.clone(),
                };
                let Some(handle) = handle else { continue };
                if material.0 != handle {
                    material.0 = handle;
                }
                if mesh2d.0 != slot.mesh {
                    mesh2d.0 = slot.mesh.clone();
                }
                let run_items = &items[run.first..=run.last];
                let run_placed: Vec<Option<VPlaced>> = vplaced[run.first..=run.last].iter().map(|v| v.flatten()).collect();
                if slot.drawn.as_ref().is_none_or(|(l, it, vp)| *l != run.look || it.as_slice() != run_items || *vp != run_placed) {
                    let mut verts: Vec<(Out, [f32; 2])> = Vec::new();
                    for (item, v) in run_items.iter().zip(&run_placed) {
                        match (run.look, item, v) {
                            (Look::Vector(_), Item::Quad(q), Some(v)) => glyph_quad(v.pos, v.size, v.uv, q.rgba, &mut verts),
                            (Look::Vector(_), ..) => {}
                            _ => geometry(store, pictures, item, &mut verts),
                        }
                    }
                    let _ = meshes.insert(&slot.mesh, run_mesh(&verts));
                    slot.drawn = Some((run.look, run_items.to_vec(), run_placed));
                }
            }
            if *visibility != Visibility::Visible {
                *visibility = Visibility::Visible;
            }
        }
        taken
    }
}

/// FNV-1a over floats' bits: a piece's texture coordinates in its key.
fn hash_floats(v: impl Iterator<Item = f32>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for f in v {
        for b in f.to_bits().to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

/// A colour as drawn: its RGB at most 1, its alpha at least 0 (past 1
/// kept, as the sprites').
fn colour(c: [f32; 4]) -> [f32; 4] {
    [c[0].min(1.0), c[1].min(1.0), c[2].min(1.0), c[3].max(0.0)]
}

/// A quad's traced picture or glyph: its mesh over the quad as a unit
/// square (made at its first use, [`CrispMeshes`]), the quad's place and
/// its colour.
fn quad_piece(store: &CrispStore, pictures: Option<&Pictures>, cache: &mut CrispMeshes, meshes: &mut Assets<Mesh>, q: &ssx3_hud::draw::Quad) -> Option<Placed> {
    const UNIT: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
    let (shape, rect, uv) = match q.source {
        Source::Glyph(k) => (store.port.get(usize::from(k))?.as_ref()?, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]),
        Source::Overlay(k) => {
            let [u0, v0, u1, v1] = q.uv;
            let (rect, shape) = find(store.settings, pictures?, k, bbox(u0, v0, u1, v1), store.settings.images)?;
            (shape, rect, q.uv)
        }
        _ => return None,
    };
    let key = (Arc::as_ptr(shape) as usize, rect.map(f32::to_bits), hash_floats(uv.into_iter()));
    let mesh = cache
        .pieces
        .entry(key)
        .or_insert_with(|| {
            let [u0, v0, u1, v1] = uv;
            let mut out = Vec::new();
            quad_through(shape, rect, [[u0, v0], [u1, v0], [u0, v1], [u1, v1]], UNIT, [1.0; 4], &mut out);
            meshes.add(mesh_of(&out.into_iter().map(|o| (o, [0.0, 0.0])).collect::<Vec<_>>(), |p| [p[0], p[1], 0.0]))
        })
        .clone();
    let ([x, y], [w, h]) = (q.pos, q.size);
    Some(Placed { mesh, place: [Vec4::new(w, 0.0, x - 320.0, 0.0), Vec4::new(0.0, -h, 240.0 - y, 0.0)], tint: colour(q.rgba), look: PieceLook::solid() })
}

/// Whether a quad shows one of the UI file's pictures of characters, and
/// how the settings draw it: set in the vector face (with a face, and for
/// a stylised word only with `stylised = font`), else traced (with the
/// pictures on, its tracing kept and the image not replaced by
/// `hd-textures`), else none (drawn as any other picture).
fn word_look(store: &CrispStore, pictures: Option<&Pictures>, images: &[(Handle<Image>, UVec2)], q: &ssx3_hud::draw::Quad) -> Option<Look> {
    const E: f32 = 1e-3;
    let Source::Overlay(k) = q.source else { return None };
    let uv = bbox(q.uv[0], q.uv[1], q.uv[2], q.uv[3]);
    let (i, w) = pictures?.words.iter().enumerate().find(|(_, w)| w.image == k && (0..4).all(|j| (w.uv[j] - uv[j]).abs() <= E))?;
    let v = &store.vector;
    if v.words() && (w.word.kind == WordKind::Plain || v.settings.is_some_and(|s| s.stylised)) {
        return Some(Look::Word(i, true));
    }
    let (handle, _) = images.get(usize::from(k))?;
    (store.crisp_ready() && store.settings.images && w.field.is_some() && crate::mods::hd::texel_scale(handle.id()) == Vec2::ONE).then_some(Look::Word(i, false))
}

/// A picture of characters' mesh over its quad as a unit square (made at
/// its first use): its own traced fields over the square, or its text's
/// glyphs set in the face; the fill's gradient in its vertex colours; the
/// quad's place and colour, and the two-tone material.
fn word_piece(store: &CrispStore, pictures: Option<&Pictures>, cache: &mut CrispMeshes, meshes: &mut Assets<Mesh>, q: &ssx3_hud::draw::Quad, i: usize, font: bool) -> Option<Placed> {
    let pics = pictures?;
    let w = pics.words.get(i)?;
    let soft = store.settings.softness;
    let fill = |y: f32| -> [f32; 4] {
        let t = y.clamp(0.0, 1.0);
        std::array::from_fn(|k| w.style.fill[0][k] + (w.style.fill[1][k] - w.style.fill[0][k]) * t)
    };
    let quad = |pos: [f32; 2], size: [f32; 2], uv: [f32; 4], out: &mut Vec<(Out, [f32; 2])>| {
        let [x, y] = pos;
        let [u0, v0, u1, v1] = uv;
        let ps = [[x, y], [x + size[0], y], [x, y + size[1]], [x + size[0], y + size[1]]];
        let ts = [[u0, v0], [u1, v0], [u0, v1], [u1, v1]];
        for j in [0, 1, 2, 1, 3, 2] {
            // From the picture's pixels' fractions to the quad's square.
            let at = [(ps[j][0] - w.inner[0]) / (w.inner[2] - w.inner[0]), (ps[j][1] - w.inner[1]) / (w.inner[3] - w.inner[1])];
            out.push((Out { pos: at, rgba: fill(ps[j][1]) }, ts[j]));
        }
    };
    let id = pics as *const Pictures as usize;
    let (mesh, look) = if font {
        let fitted = store.vector.words_fitted.as_ref()?;
        let field = store.vector.words_field.clone()?;
        let key = (id, i, Arc::as_ptr(fitted) as usize);
        let (mesh, offset) = match cache.words.get(&key) {
            Some(m) => m.clone(),
            None => {
                let set = words::set(fitted, w.word.text, &w.style)?;
                let mut out = Vec::new();
                for g in &set.glyphs {
                    quad(g.pos, g.size, g.uv, &mut out);
                }
                let made = (meshes.add(mesh_of(&out, |p| [p[0], p[1], 0.0])), set.outline);
                cache.words.insert(key, made.clone());
                made
            }
        };
        (mesh, PieceLook { params: Vec4::new(soft, 1.0, offset, 1.0), edge: Vec4::from_array(w.style.outline), field: Some(field) })
    } else {
        let field = w.field.clone()?;
        let key = (id, i, 0);
        let mesh = match cache.words.get(&key) {
            Some(m) => m.0.clone(),
            None => {
                let mut out = Vec::new();
                let r = w.inner;
                quad([r[0], r[1]], [r[2] - r[0], r[3] - r[1]], r, &mut out);
                let mesh = meshes.add(mesh_of(&out, |p| [p[0], p[1], 0.0]));
                cache.words.insert(key, (mesh.clone(), 0.0));
                mesh
            }
        };
        (mesh, PieceLook { params: Vec4::new(soft, 1.0, 0.0, 2.0), edge: Vec4::from_array(w.style.outline), field: Some(field) })
    };
    // The quad's place; a picture drawn mirrored (its texture coordinates
    // the other way round) mirrors the square.
    let ([mut x, mut y], [mut sw, mut sh]) = (q.pos, q.size);
    if q.uv[0] > q.uv[2] {
        (x, sw) = (x + sw, -sw);
    }
    if q.uv[1] > q.uv[3] {
        (y, sh) = (y + sh, -sh);
    }
    Some(Placed { mesh, place: [Vec4::new(sw, 0.0, x - 320.0, 0.0), Vec4::new(0.0, -sh, 240.0 - y, 0.0)], tint: colour(q.rgba), look })
}


/// A textured primitive's traced picture: its mesh over the texture
/// coordinates (made at its first use), and the affine map from them to
/// its places, when one map takes every vertex there (to a thousandth of
/// a pixel) and its vertices are of one colour; else none.
fn prim_piece(store: &CrispStore, pictures: Option<&Pictures>, cache: &mut CrispMeshes, meshes: &mut Assets<Mesh>, p: &ssx3_hud::draw::Prim) -> Option<Placed> {
    let Source::Overlay(k) = p.source else { return None };
    let first = p.verts.first()?;
    if p.verts.iter().any(|v| v.rgba != first.rgba) {
        return None;
    }
    // The map, from the first triangle that isn't flat in texture space.
    let m = p.verts.chunks_exact(3).find_map(|t| {
        let (du1, du2) = (Vec2::from(t[1].uv) - Vec2::from(t[0].uv), Vec2::from(t[2].uv) - Vec2::from(t[0].uv));
        let det = du1.perp_dot(du2);
        if det.abs() < 1e-9 {
            return None;
        }
        let (dp1, dp2) = (Vec2::from(t[1].pos) - Vec2::from(t[0].pos), Vec2::from(t[2].pos) - Vec2::from(t[0].pos));
        let a = Mat2::from_cols(dp1, dp2) * Mat2::from_cols(du1, du2).inverse();
        Some((a, Vec2::from(t[0].pos) - a * Vec2::from(t[0].uv)))
    })?;
    if p.verts.iter().any(|v| (m.0 * Vec2::from(v.uv) + m.1 - Vec2::from(v.pos)).abs().max_element() > 1e-3) {
        return None;
    }
    let (mut b0, mut b1) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in &p.verts {
        b0 = [b0[0].min(v.uv[0]), b0[1].min(v.uv[1])];
        b1 = [b1[0].max(v.uv[0]), b1[1].max(v.uv[1])];
    }
    let (rect, shape) = find(store.settings, pictures?, k, [b0[0], b0[1], b1[0], b1[1]], store.settings.images)?;
    let key = (Arc::as_ptr(shape) as usize, rect.map(f32::to_bits), hash_floats(p.verts.iter().flat_map(|v| v.uv)));
    let mesh = cache
        .pieces
        .entry(key)
        .or_insert_with(|| {
            let mut out = Vec::new();
            for t in p.verts.chunks_exact(3) {
                let uv = [t[0].uv, t[1].uv, t[2].uv];
                crisp_ui::map_through(shape, rect, uv, uv, [[1.0; 4]; 3], &mut out);
            }
            meshes.add(mesh_of(&out.into_iter().map(|o| (o, [0.0, 0.0])).collect::<Vec<_>>(), |p| [p[0], p[1], 0.0]))
        })
        .clone();
    let (a, c) = m;
    // The sprites' space: x less 320, y up from 240.
    Some(Placed { mesh, place: [Vec4::new(a.x_axis.x, a.y_axis.x, c.x - 320.0, 0.0), Vec4::new(-a.x_axis.y, -a.y_axis.y, 240.0 - c.y, 0.0)], tint: colour(first.rgba), look: PieceLook::solid() })
}

/// How an item is drawn by the mod, none when it isn't.
fn look_of(store: &CrispStore, pictures: Option<&Pictures>, images: &[(Handle<Image>, UVec2)], item: &Item) -> Option<Look> {
    let s = store.settings;
    match item {
        Item::Quad(q) => match q.source {
            Source::Font(f) if s.fonts => store.fonts[f as usize].as_ref().map(|_| Look::Font(f as usize)),
            Source::Glyph(k) if s.glyphs => store.port.get(usize::from(k))?.as_ref().map(|_| Look::Piece),
            Source::Overlay(k) => picture(store, pictures?, images, k, bbox(q.uv[0], q.uv[1], q.uv[2], q.uv[3])).map(|_| Look::Piece),
            _ => None,
        },
        Item::Prim(p) => match p.source {
            Source::Overlay(k) if !p.verts.is_empty() => {
                let (mut b0, mut b1) = ([f32::MAX; 2], [f32::MIN; 2]);
                for v in &p.verts {
                    b0 = [b0[0].min(v.uv[0]), b0[1].min(v.uv[1])];
                    b1 = [b1[0].max(v.uv[0]), b1[1].max(v.uv[1])];
                }
                picture(store, pictures?, images, k, [b0[0], b0[1], b1[0], b1[1]]).map(|_| Look::Prim)
            }
            _ => None,
        },
    }
}

fn bbox(u0: f32, v0: f32, u1: f32, v1: f32) -> [f32; 4] {
    [u0.min(u1), v0.min(v1), u0.max(u1), v0.max(v1)]
}

/// The shape drawn for image `k`'s rectangle `uv` (left, top, right,
/// bottom) and the rectangle it covers: the button's glyph (with the glyphs
/// on) when it is within a button's picture, else (when `vectors`) the
/// smallest traced picture holding it.
fn find(s: Settings, pictures: &Pictures, k: u8, uv: [f32; 4], vectors: bool) -> Option<([f32; 4], &Arc<Shape>)> {
    const E: f32 = 1e-4;
    let within = |r: &[f32; 4]| uv[0] >= r[0] - E && uv[1] >= r[1] - E && uv[2] <= r[2] + E && uv[3] <= r[3] + E;
    if s.glyphs
        && let Some((_, _, rect, shape)) = pictures.buttons.iter().filter(|b| b.0 == k && within(&b.2)).min_by(|a, b| area(&a.2).total_cmp(&area(&b.2)))
    {
        return Some((*rect, shape));
    }
    if !vectors {
        return None;
    }
    pictures.vectors.get(usize::from(k))?.iter().filter(|(r, _)| within(r)).min_by(|a, b| area(&a.0).total_cmp(&area(&b.0))).map(|(r, s)| (*r, s))
}

/// [`find`] for an item of image `k`: the traced pictures only with the
/// pictures on and the image not replaced by `hd-textures`.
fn picture<'a>(store: &CrispStore, pictures: &'a Pictures, images: &[(Handle<Image>, UVec2)], k: u8, uv: [f32; 4]) -> Option<([f32; 4], &'a Arc<Shape>)> {
    let (handle, _) = images.get(usize::from(k))?;
    let vectors = store.settings.images && crate::mods::hd::texel_scale(handle.id()) == Vec2::ONE;
    find(store.settings, pictures, k, uv, vectors)
}

fn area(r: &[f32; 4]) -> f32 {
    (r[2] - r[0]) * (r[3] - r[1])
}

/// A run's triangles (text, or a primitive's traced picture): places in
/// the 640 × 480 space, colours and (for the text) the field's
/// coordinates.
fn geometry(store: &CrispStore, pictures: Option<&Pictures>, item: &Item, out: &mut Vec<(Out, [f32; 2])>) {
    match item {
        Item::Quad(q) => {
            if let Source::Font(_) = q.source {
                glyph_quad(q.pos, q.size, q.uv, q.rgba, out);
            }
        }
        Item::Prim(p) => {
            let (mut b0, mut b1) = ([f32::MAX; 2], [f32::MIN; 2]);
            for v in &p.verts {
                b0 = [b0[0].min(v.uv[0]), b0[1].min(v.uv[1])];
                b1 = [b1[0].max(v.uv[0]), b1[1].max(v.uv[1])];
            }
            if let Source::Overlay(k) = p.source
                && let Some(pics) = pictures
                && let Some((rect, shape)) = find(store.settings, pics, k, [b0[0], b0[1], b1[0], b1[1]], store.settings.images)
            {
                let mut shaped = Vec::new();
                for t in p.verts.chunks_exact(3) {
                    crisp_ui::map_through(shape, rect, [t[0].uv, t[1].uv, t[2].uv], [t[0].pos, t[1].pos, t[2].pos], [colour(t[0].rgba), colour(t[1].rgba), colour(t[2].rgba)], &mut shaped);
                }
                out.extend(shaped.into_iter().map(|o| (o, [0.0, 0.0])));
            }
        }
    }
}

/// A glyph's quad (its top-left and size in the 640 × 480 space, its
/// field's rectangle, its colour) as two triangles.
fn glyph_quad([x, y]: [f32; 2], [w, h]: [f32; 2], [u0, v0, u1, v1]: [f32; 4], rgba: [f32; 4], out: &mut Vec<(Out, [f32; 2])>) {
    let pos = [[x, y], [x + w, y], [x, y + h], [x + w, y + h]];
    let uv = [[u0, v0], [u1, v0], [u0, v1], [u1, v1]];
    let c = colour(rgba);
    for i in [0, 1, 2, 1, 3, 2] {
        out.push((Out { pos: pos[i], rgba: c }, uv[i]));
    }
}

/// A string being gathered: its font, layer, colour, scale and pen's y,
/// where its next glyph's pen would be, and its glyphs (the item's index,
/// none for a space the game drew nothing for).
struct Open {
    font: usize,
    key: [u32; 8],
    next: f32,
    space: f32,
    pens: Vec<(Option<usize>, Pen)>,
}

/// The vector face's glyphs for the items: for each text quad of a
/// game font the mod draws, its box and field (none for one with no ink),
/// or none when the item stays as it was (not text, or in a string with a
/// character the face lacks). The game's strings are found again from the
/// quads: consecutive glyphs of one font, layer, colour and scale on one
/// line, each pen where the last one's advance left it (a gap of up to
/// three spaces taken as spaces); a string's shadow, drawn interleaved or
/// after it, is a string of its own and is laid out the same way.
fn vector_layout(v: &VectorFonts, items: &[Item]) -> Vec<Option<Option<VPlaced>>> {
    let mut out = vec![None; items.len()];
    let Some(settings) = v.settings.filter(|_| v.any()) else { return out };
    let mut open: Vec<Open> = Vec::new();
    let mut done: Vec<Open> = Vec::new();
    for (k, item) in items.iter().enumerate() {
        let Item::Quad(q) = item else { continue };
        let Source::Font(f) = q.source else { continue };
        let f = f as usize;
        if !v.ready(f) {
            continue;
        }
        let Some(game) = v.game[f].as_deref() else { continue };
        let Some(g) = game.by_uv(q.uv) else { continue };
        let [_, _, w, h] = g.rect;
        if w == 0 || h == 0 {
            continue;
        }
        let (sx, sy) = (q.size[0] / f32::from(w), q.size[1] / f32::from(h));
        let pen = Pen { code: g.code, x: q.pos[0] - g.left * sx, y: q.pos[1] - g.top * sy, scale: [sx, sy] };
        // Held to a 1/1024th (the pen's y and scale are worked back from
        // each glyph's quad, so they may differ in the last bits).
        let fine = |x: f32| (x * 1024.0).round() as i32 as u32;
        let key = [f as u32, q.layer as u32, fine(sx), fine(sy), fine(pen.y), q.rgba[0].to_bits(), q.rgba[1].to_bits(), q.rgba[2].to_bits() ^ q.rgba[3].to_bits().rotate_left(7)];
        let advance = g.advance * sx;
        let found = open.iter().position(|o| {
            if o.key != key {
                return false;
            }
            let gap = pen.x - o.next;
            gap.abs() < 0.01 || (o.space > 0.0 && gap > 0.0 && gap <= 3.0 * o.space + 0.01 && ((gap / o.space).round() * o.space - gap).abs() < 0.01)
        });
        match found {
            Some(i) => {
                let o = &mut open[i];
                let gap = pen.x - o.next;
                if gap > 0.01 {
                    for s in 0..(gap / o.space).round() as usize {
                        o.pens.push((None, Pen { code: 0x20, x: o.next + s as f32 * o.space, ..pen }));
                    }
                }
                o.pens.push((Some(k), pen));
                o.next = pen.x + advance;
            }
            None => {
                let space = game.glyphs.get(&0x20).map_or(0.0, |s| s.advance * sx);
                open.push(Open { font: f, key, next: pen.x + advance, space, pens: vec![(Some(k), pen)] });
                // Strings long since left are done.
                if open.len() > 8 {
                    done.push(open.remove(0));
                }
            }
        }
    }
    done.extend(open);
    for o in done {
        let (Some(fit), Some(game)) = (v.fitted[o.font].as_deref(), v.game[o.font].as_deref()) else { continue };
        let pens: Vec<Pen> = o.pens.iter().map(|(_, p)| *p).collect();
        let Some(placed) = fit.layout(game, &pens, settings.spacing) else { continue };
        for ((k, _), p) in o.pens.iter().zip(placed) {
            let Some(k) = *k else { continue };
            let Item::Quad(q) = &items[k] else { continue };
            // The quad's texture the other way round: the field's too.
            out[k] = Some(p.map(|mut p| {
                if q.uv[0] > q.uv[2] {
                    p.uv.swap(0, 2);
                }
                if q.uv[1] > q.uv[3] {
                    p.uv.swap(1, 3);
                }
                p
            }));
        }
    }
    out
}

/// A shape through a quad (its corners' texture coordinates and places:
/// top left, top right, bottom left, bottom right), as two triangles.
fn quad_through(shape: &Shape, rect: [f32; 4], uv: [[f32; 2]; 4], pos: [[f32; 2]; 4], c: [f32; 4], out: &mut Vec<Out>) {
    for t in [[0, 1, 2], [1, 3, 2]] {
        crisp_ui::map_through(shape, rect, t.map(|i| uv[i]), t.map(|i| pos[i]), [c; 3], out);
    }
}

fn empty_mesh() -> Mesh {
    run_mesh(&[])
}

/// A run's mesh: the 640 × 480 space centred as the sprites'.
fn run_mesh(verts: &[(Out, [f32; 2])]) -> Mesh {
    mesh_of(verts, |p| [p[0] - 320.0, 240.0 - p[1], 0.0])
}

/// A mesh of triangles, each vertex's place through `place`, its colour as
/// given (straight sRGB, the GS's in its gamma space as the sprites'
/// colours; an alpha past 1 kept, as theirs): the shader makes it linear
/// after the material's tint.
fn mesh_of(verts: &[(Out, [f32; 2])], place: impl Fn([f32; 2]) -> [f32; 3]) -> Mesh {
    let mut pos: Vec<[f32; 3]> = verts.iter().map(|(o, _)| place(o.pos)).collect();
    let mut uv: Vec<[f32; 2]> = verts.iter().map(|(_, t)| *t).collect();
    let mut rgba: Vec<[f32; 4]> = verts.iter().map(|(o, _)| o.rgba).collect();
    // An empty mesh upsets the render world's allocator.
    if pos.is_empty() {
        (pos, uv, rgba) = (vec![[0.0; 3]; 3], vec![[0.0; 2]; 3], vec![[0.0; 4]; 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, rgba)
}

