//! SSX 3 in Bevy. Phase 2: a fly-through viewer of the mountain (PLAN.md §4):
//! terrain, models and race lines.
//!
//! ```text
//! ssx3-game [--world <bam.ssb>] [--tracks 6,8] [--subdiv 6]
//!           [--follow <track>] [--at x,y,z] [--look x,y,z] [--screenshot out.png] [--plain] [--no-models]
//!           [--rider arielle] [--clip 0] [--bones]
//! ```
//! Coordinates for `--at`/`--look` are Bevy metres (Y up). Controls: hold the
//! right mouse button to look, WASD to move, Q/E down/up, Shift ×10, Ctrl ×0.1;
//! 1, 2 and 3 toggle race lines (red), AI lines (yellow) and other splines;
//! with a rider, Left/Right step through animation clips, Space pauses, B shows bones.

mod flycam;
mod rider;
mod world;

use bevy::image::{ImageAddressMode, ImageSamplerDescriptor};
use bevy::prelude::*;

const DEFAULT_WORLD: &str = "extracted/DATA/WORLDS/BAM.BIG/data/worlds/bam.ssb";

#[derive(Resource, Clone, Debug)]
pub struct Args {
    pub world: String,
    pub tracks: Option<Vec<u8>>,
    pub subdiv: usize,
    pub at: Option<Vec3>,
    pub look: Option<Vec3>,
    pub screenshot: Option<String>,
    /// Untextured grey terrain, for checking geometry.
    pub plain: bool,
    /// Start the camera on the longest spline of this location.
    pub follow: Option<u8>,
    /// Terrain only: skip models and instances.
    pub no_models: bool,
    /// Place this rider (file-name prefix: arielle, zoe, mac, …) at the follow view.
    pub rider: Option<String>,
    /// The animation clip to start with.
    pub clip: usize,
    /// Start with the skeleton overlay on.
    pub bones: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args { world: DEFAULT_WORLD.into(), tracks: None, subdiv: 6, at: None, look: None, screenshot: None, plain: false, follow: None, no_models: false, rider: None, clip: 0, bones: false };
    let vec3 = |s: &str| -> Result<Vec3, String> {
        let v: Vec<f32> = s.split(',').map(|x| x.trim().parse::<f32>()).collect::<Result<_, _>>().map_err(|e| format!("{s}: {e}"))?;
        match v[..] {
            [x, y, z] => Ok(Vec3::new(x, y, z)),
            _ => Err(format!("{s}: expected x,y,z")),
        }
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--plain" => {
                args.plain = true;
                continue;
            }
            "--no-models" => {
                args.no_models = true;
                continue;
            }
            "--bones" => {
                args.bones = true;
                continue;
            }
            _ => {}
        }
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--world" => args.world = value,
            "--tracks" => {
                args.tracks = Some(value.split(',').map(|t| t.trim().parse()).collect::<Result<_, _>>().map_err(|e| format!("--tracks: {e}"))?)
            }
            "--subdiv" => args.subdiv = value.parse().map_err(|e| format!("--subdiv: {e}"))?,
            "--at" => args.at = Some(vec3(&value)?),
            "--look" => args.look = Some(vec3(&value)?),
            "--screenshot" => args.screenshot = Some(value),
            "--rider" => args.rider = Some(value),
            "--clip" => args.clip = value.parse().map_err(|e| format!("--clip: {e}"))?,
            "--follow" => args.follow = Some(value.parse().map_err(|e| format!("--follow: {e}"))?),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    Ok(args)
}

fn repeating_sampler() -> ImageSamplerDescriptor {
    let mut s = ImageSamplerDescriptor::linear();
    s.set_address_mode(ImageAddressMode::Repeat);
    s
}

fn main() -> AppExit {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return AppExit::from_code(2);
        }
    };
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window { title: "SSX 3 — mountain viewer".into(), resolution: (1600, 900).into(), ..default() }),
                    ..default()
                })
                // Patch UVs run past 0..1: the terrain textures tile.
                .set(ImagePlugin { default_sampler: repeating_sampler() }),
        )
        .insert_resource(ClearColor(Color::srgb(0.55, 0.7, 0.9)))
        .insert_resource(args)
        .add_plugins((world::WorldPlugin, flycam::FlyCamPlugin))
        .run()
}
