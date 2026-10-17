//! The settings overlay (`docs/settings.md`, *The settings overlay*): the
//! port's own menu over everything (the game's UI and movies too), apart
//! from the game's menus, for the settings file (`crate::settings`): the
//! display settings (`crate::display`), the mods (`docs/mods.md`) and the
//! port's debug drawings (`crate::ui::debug`).

//!
//! F1, or L3 + Select on a pad (Minus on the Pro Controller), opens and
//! closes it. While it's open it has the keyboard, the mouse and the pads
//! ([`gate`]); a race underneath pauses through the game's own pause
//! (`crate::ui::hud::pause`, as Start would, where the game allows a pause)
//! and otherwise runs on without input (the front end, the countdown, the
//! results; a `--trace` replay; `--overlay`'s, open from the start). A change is written to the file at once
//! (`Settings::save`) and put on the window (`display::apply`) or the run's
//! mods (`Args::mods`).
//!
//! Drawn with `bevy_immediate` ([`ui`]) on a camera of its own, after every
//! other. A `--trace`, `--screenshot` or `--frames` run never opens it
//! unless `--overlay <tab>` (open from the start, for pictures of it) or
//! `SSX3_OVERLAY_KEYS` (a script of presses, `frame:key,…`: `open`,
//! `close`, `up`, `down`, `left`, `right`, `confirm`, `back`, `tab`,
//! `prevtab`) asks for it.
//!
//! The mods tab is three columns, as a file browser's: the packs, the
//! picked pack's mods, the picked mod's details and options
//! (`model::columns`, `model::mods_press`). Right moves the focus right,
//! Left (or Back) left; Cross switches the focused row. On one of
//! `input-remap`'s button rows Cross instead waits for the next button
//! pressed on that table's pads ([`Overlay::capture`], read by the gate
//! from the true state, before the remap) and binds it.

mod gate;
pub mod model;
pub mod online_tab;
pub mod osk;
mod ui;

use bevy::camera::visibility::RenderLayers;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy_immediate::BevyImmediatePlugin;
use bevy_immediate::ui::CapsUi;
use ssx3_mods::input_remap::{Capture, Captured};

pub use model::Tab;

/// The overlay's look, for the port's other panels (the `online` mod's:
/// `crate::mods::online_view`): its colours and text sizes (hundredths of
/// the window's smaller side).
pub mod style {
    pub(crate) use super::ui::{ACCENT, BIG, EDGE, LATER, MUTED, NORMAL, SMALL, TEXT};
}

/// The overlay's camera's layer: nothing else is drawn on it.
const LAYER: usize = 30;
/// After every other camera (the screen's mask is 1000).
const ORDER: isize = 2000;

/// What the overlay asks of the frame's UI build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    /// Circle, Backspace: on the mods tab, the focus one column left;
    /// at its first column, and on the other tabs, the overlay closes
    /// ([`Overlay::back_closes`]).
    Back,
    Close,
    Tab(i32),
    /// F2, R3: the next [`Shown`].
    Look,
}

/// How the overlay is drawn (F2, R3 switch; kept for the run): the panel,
/// or a strip so the picture behind can be watched while a setting changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shown {
    /// The panel, as opaque as the setting says (`Settings::overlay`).
    #[default]
    Solid,
    /// A strip at the bottom: the tab, the focused setting and its value;
    /// the keys still move and change it.
    Mini,
}

impl Shown {
    pub fn next(self) -> Shown {
        match self {
            Shown::Solid => Shown::Mini,
            Shown::Mini => Shown::Solid,
        }
    }
}

#[derive(Resource, Debug, Default)]
pub struct Overlay {
    pub open: bool,
    /// Whether F1 and the pad's combo open it (`Args::overlay_keys`).
    pub allowed: bool,
    /// The run replays a trace: no pause, no gameplay mod.
    pub trace: bool,
    /// Opened by a press (not `--overlay`'s start, which is for pictures
    /// of it over the game as it goes): a race underneath pauses.
    pub pause: bool,
    /// The game's pause is the overlay's: it opened it (the race wasn't
    /// paused before). Closing the overlay closes it too, through the
    /// pause menu's Back (`crate::ui::hud::pause`); a pause the player took
    /// before opening the overlay stays.
    pub took_pause: bool,
    pub tab: Tab,
    pub look: Shown,
    /// The row picked on each tab (the mods tab's are in `mods`).
    pub row: [usize; 5],
    /// The mods tab's focused column and picks.
    pub mods: model::ModsNav,
    /// The last save's outcome.
    pub status: String,
    /// The frame's presses, for the build.
    pub intents: Vec<Intent>,
    /// The lists and their picked rows as last built (`ui::scroll_to_picked`).
    pub shown: Vec<(Entity, Entity)>,
    /// The lists follow their picked rows (a key or a click); a turn of
    /// the wheel leaves them where it scrolled them.
    pub follow: bool,
    /// `input-remap`'s press-to-bind, waiting for a button (Cross on a
    /// button's row starts it; the gate feeds it the pads' true state).
    pub capture: Option<Capture>,
    /// How it ended this frame, for the build to apply and say.
    pub captured: Option<(Capture, Captured)>,
    /// A text option being typed (Cross on its row, `model::text_row`):
    /// the keyboard's characters go to it (`gate`), Enter keeps it, Esc
    /// drops it; nothing else of the overlay's moves meanwhile.
    pub edit: Option<Edit>,
    /// How a typing ended this frame: kept (Enter) or dropped.
    pub edited: Option<(Edit, bool)>,
    /// The on-screen keyboard's cursor while a text is typed (`osk`):
    /// the pads type with it.
    pub osk: osk::Osk,
    /// Each pad table's first pad's own labels, when its maker's differ
    /// from the PlayStation's (`ssx3_mods::input_remap::labels`).
    pub pad_labels: [Option<&'static [&'static str; ssx3_mods::input_remap::ACTIONS]>; ssx3_mods::input_remap::PADS],
}

/// A text option as typed so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub m: ssx3_mods::Mod,
    pub key: &'static str,
    pub text: String,
}

impl Overlay {
    /// Whether a race underneath should take the game's pause (`crate::ui::hud::pause`).
    pub fn wants_pause(&self) -> bool {
        self.open && self.pause && !self.trace
    }

    /// Whether Back closes the overlay: everywhere but the mods tab's
    /// columns right of the packs.
    pub fn back_closes(&self) -> bool {
        self.tab != Tab::Mods || self.mods.focus == model::PACKS
    }
}

/// The overlay's camera: also the debug readout's and graph's
/// (`crate::ui::debug`), active while the overlay is open or either is on.
#[derive(Component)]
pub(crate) struct OverlayCamera;

/// The keys are read after Bevy's input (the Pro Controller's with it),
/// before anything of the game's reads them.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputGate;

pub struct OverlayPlugin;

impl Plugin for OverlayPlugin {
    fn build(&self, app: &mut App) {
        let args = app.world().resource::<crate::Args>();
        let overlay = Overlay { open: args.overlay.is_some(), allowed: args.overlay_keys, trace: args.trace.is_some(), tab: args.overlay.unwrap_or_default(), ..default() };
        app.insert_resource(overlay)
            .insert_resource(gate::Gate::new())
            .add_plugins(BevyImmediatePlugin::<CapsUi>::new())
            .add_systems(Startup, spawn_camera)
            .add_systems(PreUpdate, gate::restore.before(InputSystems))
            .add_systems(PreUpdate, gate::gate.in_set(InputGate).after(InputSystems))
            .add_observer(ui::one_click)
            .add_observer(ui::wheel)
            .add_systems(Update, ui::build)
            .add_systems(PostUpdate, ui::scroll_to_picked.after(bevy::ui::UiSystems::Layout));
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        OverlayCamera,
        bevy::camera::Hdr,
        // Drawn into a picture of its own (HDR: no other camera's shares
        // it), cleared, and blended over the window. Sharing the game's
        // cameras' picture, the front end's mask camera went on showing
        // the overlay's last picture after it closed. The UI's blending
        // leaves that picture premultiplied (its colour already scaled by
        // its coverage, which its alpha holds), so it goes onto the window
        // premultiplied: plain alpha blending scaled the colour again.
        Camera {
            order: ORDER,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            output_mode: bevy::camera::CameraOutputMode::Write { blend_state: Some(bevy::render::render_resource::BlendState::PREMULTIPLIED_ALPHA_BLENDING), clear_color: ClearColorConfig::None },
            is_active: false,
            ..default()
        },
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        RenderLayers::layer(LAYER),
    ));
}
