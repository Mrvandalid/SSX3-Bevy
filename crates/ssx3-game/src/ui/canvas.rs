//! A UI engine's screens on screen (`ui_engine_draw`): the glyphs and
//! textured quads as sprites, the icons and vectors as meshes, each at its
//! layer, in the 640 × 480 space over the display (`crate::render::screen`). The
//! front end (`crate::ui::frontend`) and the loading modes
//! (`crate::ui::loadscreen`) each draw through one.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use ssx3_hud::ui::{self, Item};
use ssx3_hud::{FontId, Quad, Source};

/// An image as the game uploads it: linear filtering.
pub fn image(images: &mut Assets<Image>, width: u32, height: u32, rgba: Vec<u8>) -> (Handle<Image>, UVec2) {
    image_keyed(images, width, height, rgba, || None)
}

/// [`image`], a PS2 texture with its key for the hd-textures mod
/// (`crate::mods::hd`; `key` is asked only with the mod on).
pub fn image_keyed(images: &mut Assets<Image>, width: u32, height: u32, rgba: Vec<u8>, key: impl FnOnce() -> Option<String>) -> (Handle<Image>, UVec2) {
    let mut image = Image::new(Extent3d { width, height, depth_or_array_layers: 1 }, TextureDimension::D2, rgba, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    (crate::mods::hd::add(images, image, key, crate::mods::hd::Use::Decoded), UVec2::new(width, height))
}

/// A shape file's images uploaded, each keyed by its file and index.
pub fn ssh_images(images: &mut Assets<Image>, path: &std::path::Path, decoded: Vec<ssx3_formats::ssh::Image>) -> Vec<(Handle<Image>, UVec2)> {
    decoded.into_iter().enumerate().map(|(k, i)| image_keyed(images, i.width, i.height, i.rgba, || crate::mods::hd::key(path, k))).collect()
}

/// A sprite's rectangle in its image's texels from the quad's coordinates
/// in the PS2 image's (`dims`): the HD image's when the hd-textures mod has
/// put one in place (`crate::mods::hd::texel_scale`).
pub fn texel_rect(handle: &Handle<Image>, dims: UVec2, uv: [f32; 4]) -> Rect {
    let s = crate::mods::hd::texel_scale(handle.id());
    let (w, h) = (dims.x as f32 * s.x, dims.y as f32 * s.y);
    Rect::new(uv[0] * w, uv[1] * h, uv[2] * w, uv[3] * h)
}

/// A font's atlas as the game uploads it (`0x391598`; `crate::ui::hud`).
pub fn font_atlas(images: &mut Assets<Image>, font: &ssx3_formats::sfn::Font) -> (Handle<Image>, UVec2) {
    let rgba = font
        .coverage
        .iter()
        .flat_map(|&c| {
            let alpha = (u32::from(c / 17) * 128 / 15) as f32 / 128.0;
            [255, 255, 255, (alpha * 255.0).round() as u8]
        })
        .collect();
    image(images, font.atlas_width, font.atlas_height, rgba)
}

/// The first image of a `.ssh` file, uploaded; none when it can't be read.
pub fn ssh_image(images: &mut Assets<Image>, path: &std::path::Path) -> Option<(Handle<Image>, UVec2)> {
    let data = ssx3_formats::data::read(path).ok()?;
    let i = ssx3_formats::ssh::decode(&data).ok()?.into_iter().next()?;
    Some(image_keyed(images, i.width, i.height, i.rgba, || crate::mods::hd::key(path, 0)))
}

/// A canvas's sprites and meshes.
#[derive(Component)]
pub struct CanvasItem;

/// What a canvas draws with, and what it has spawned.
#[derive(Default)]
pub struct Canvas {
    /// The `.LUI`'s shape file's images by index and the fonts' atlases.
    pub images: Vec<(Handle<Image>, UVec2)>,
    pub atlases: Vec<(Handle<Image>, UVec2)>,
    /// Textures uploaded outside the `.LUI` (`Source::Loaded`), by id.
    pub loaded: Vec<(u16, (Handle<Image>, UVec2))>,
    /// The render layers its items and camera are on.
    pub layers: RenderLayers,
    pub sprites: Vec<Entity>,
    pub meshes: Vec<(Entity, Handle<Mesh>, Option<ssx3_hud::Prim>)>,
    pub materials: Vec<(Source, Handle<ColorMaterial>)>,
    /// The `crisp-ui` mod's runs (nothing with it off); its `ui` the
    /// `.LUI`'s name.
    pub crisp: crate::mods::crisp_ui::Crisp,
}

pub type Sprites<'w, 's> = Query<'w, 's, (&'static mut Sprite, &'static mut Transform, &'static mut Visibility), (With<CanvasItem>, Without<Mesh2d>)>;
pub type Shapes<'w, 's> = Query<'w, 's, (&'static mut MeshMaterial2d<ColorMaterial>, &'static mut Transform, &'static mut Visibility), (With<CanvasItem>, With<Mesh2d>)>;

impl Canvas {
    /// Its sprites and meshes forgotten (despawned by the caller, or with
    /// the mode).
    pub fn clear(&mut self) {
        self.sprites.clear();
        self.meshes.clear();
        self.crisp.clear();
    }

    /// The entities it spawned.
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.sprites.iter().copied().chain(self.meshes.iter().map(|m| m.0)).chain(self.crisp.entities())
    }

    /// A texture uploaded under an id dropped.
    pub fn drop_loaded(&mut self, id: u16) {
        self.loaded.retain(|(k, _)| *k != id);
        self.materials.retain(|(s, _)| *s != Source::Loaded(id));
    }

    /// The output drawn: a sprite per quad, a mesh per primitive, the rest
    /// hidden; first what the `crisp-ui` mod draws (nothing with it off).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, out: &ui::Output, commands: &mut Commands, sprites: &mut Sprites, shapes: &mut Shapes, meshes: &mut Assets<Mesh>, materials: &mut Assets<ColorMaterial>, crisp: &mut crate::mods::crisp_ui::CrispDraw) {
        let taken = self.crisp.draw(crisp, commands, meshes, &out.items, &self.images, Some(&self.layers));
        let mut quads = Vec::new();
        let mut prims = Vec::new();
        for (k, item) in out.items.iter().enumerate() {
            if taken.get(k) == Some(&true) {
                continue;
            }
            match item {
                Item::Quad(q) => quads.push((k, q)),
                Item::Prim(p) => prims.push((k, p)),
            }
        }
        while self.sprites.len() < quads.len() {
            let e = commands.spawn((Sprite::default(), Anchor::TOP_LEFT, Transform::default(), Visibility::Hidden, CanvasItem, self.layers.clone())).id();
            self.sprites.push(e);
        }
        while self.meshes.len() < prims.len() {
            let Some(&(_, first)) = prims.get(self.meshes.len()) else { break };
            let mesh = meshes.add(prim_mesh(first));
            let e = commands.spawn((Mesh2d(mesh.clone()), MeshMaterial2d(Handle::<ColorMaterial>::default()), Transform::default(), Visibility::Hidden, CanvasItem, self.layers.clone(), crate::render::mesh_changes::DynamicMesh)).id();
            self.meshes.push((e, mesh, Some(first.clone())));
        }
        for i in 0..self.sprites.len() {
            let e = self.sprites[i];
            let Ok((mut sprite, mut transform, mut visibility)) = sprites.get_mut(e) else { continue };
            let Some(&(order, q)) = quads.get(i) else {
                *visibility = Visibility::Hidden;
                continue;
            };
            if !self.sprite_quad(q, &mut sprite) {
                *visibility = Visibility::Hidden;
                continue;
            }
            transform.translation = Vec3::new(q.pos[0] - 320.0, 240.0 - q.pos[1], q.layer as f32 + order as f32 * 1e-5);
            *visibility = Visibility::Visible;
        }
        for i in 0..self.meshes.len() {
            let (e, handle) = (self.meshes[i].0, self.meshes[i].1.clone());
            let Ok((mut material, mut transform, mut visibility)) = shapes.get_mut(e) else { continue };
            let Some(&(order, prim)) = prims.get(i) else {
                *visibility = Visibility::Hidden;
                continue;
            };
            let Some(m) = self.material_for(materials, prim.source) else {
                *visibility = Visibility::Hidden;
                continue;
            };
            material.0 = m;
            if self.meshes[i].2.as_ref() != Some(prim) {
                let _ = meshes.insert(&handle, prim_mesh(prim));
                self.meshes[i].2 = Some(prim.clone());
            }
            transform.translation = Vec3::new(0.0, 0.0, prim.layer as f32 + order as f32 * 1e-5);
            *visibility = Visibility::Visible;
        }
    }

    /// A screen's image (by its index in the shape file), a font's atlas or
    /// a loaded texture.
    fn texture(&self, source: Source) -> Option<&(Handle<Image>, UVec2)> {
        match source {
            Source::Overlay(k) => self.images.get(usize::from(k)),
            Source::Font(FontId::Fe) => self.atlases.first(),
            Source::Font(FontId::Hud) => self.atlases.get(1),
            Source::Loaded(id) => self.loaded.iter().find(|(k, _)| *k == id).map(|(_, t)| t),
            Source::Particle(_) | Source::Solid | Source::Glyph(_) => None,
        }
    }

    fn sprite_quad(&self, q: &Quad, sprite: &mut Sprite) -> bool {
        match self.texture(q.source) {
            Some((handle, dims)) => {
                sprite.image = handle.clone();
                sprite.rect = Some(texel_rect(handle, *dims, q.uv));
                sprite.flip_x = q.uv[0] > q.uv[2];
                sprite.flip_y = q.uv[1] > q.uv[3];
            }
            None if q.source == Source::Solid => {
                sprite.image = Handle::default();
                sprite.rect = None;
            }
            None => return false,
        }
        sprite.custom_size = Some(Vec2::new(q.size[0], q.size[1]));
        let [cr, cg, cb, ca] = q.rgba;
        sprite.color = Color::srgba(cr.min(1.0), cg.min(1.0), cb.min(1.0), ca.max(0.0));
        true
    }

    fn material_for(&mut self, materials: &mut Assets<ColorMaterial>, source: Source) -> Option<Handle<ColorMaterial>> {
        if let Some((_, m)) = self.materials.iter().find(|(s, _)| *s == source) {
            return Some(m.clone());
        }
        let tex = match source {
            Source::Solid => None,
            s => Some(self.texture(s)?.0.clone()),
        };
        let m = materials.add(ColorMaterial { color: Color::WHITE, alpha_mode: bevy::sprite_render::AlphaMode2d::Blend, texture: tex, ..default() });
        self.materials.push((source, m.clone()));
        Some(m)
    }
}

fn prim_mesh(prim: &ssx3_hud::Prim) -> Mesh {
    let mut pos: Vec<[f32; 3]> = prim.verts.iter().map(|v| [v.pos[0] - 320.0, 240.0 - v.pos[1], 0.0]).collect();
    let mut uv: Vec<[f32; 2]> = prim.verts.iter().map(|v| v.uv).collect();
    let mut rgba: Vec<[f32; 4]> = prim.verts.iter().map(|v| Color::srgba(v.rgba[0].min(1.0), v.rgba[1].min(1.0), v.rgba[2].min(1.0), v.rgba[3].clamp(0.0, 1.0)).to_linear().to_f32_array()).collect();
    if pos.is_empty() {
        (pos, uv, rgba) = (vec![[0.0; 3]; 3], vec![[0.0; 2]; 3], vec![[0.0; 4]; 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, rgba)
}
