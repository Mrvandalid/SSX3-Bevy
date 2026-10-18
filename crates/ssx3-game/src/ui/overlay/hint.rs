//! The first run's hint (`docs/settings.md`, *The first run's hint*): on a
//! machine with no settings file yet, the front end shows one line in the
//! overlay's look at the bottom of the window saying where the settings
//! and online play are (F1, or L3 + Select, then the Online tab). The
//! port's own, as the overlay is: it changes nothing of the game's, and it
//! goes once the overlay has been opened or a setting saved (the file then
//! exists). Never in a run that doesn't open the overlay (`--screenshot`,
//! `--frames`, `--trace`: `Overlay::allowed`).

use bevy::prelude::*;

use super::Overlay;
use super::ui::{ACCENT, EDGE, TEXT};

/// Whether the hint may show this run: a settings file named and not
/// there yet, until the overlay opens.
#[derive(Resource, Default)]
pub struct FirstRun(pub bool);

#[derive(Component)]
pub(crate) struct Hint;

/// At start-up: a first run, when the run reads a settings file that
/// doesn't exist yet.
pub fn first_run(mut commands: Commands, settings: Res<crate::settings::Settings>) {
    commands.insert_resource(FirstRun(settings.path.as_ref().is_some_and(|p| !p.exists())));
}

/// The hint shown in the front end (its screens drawn) while the overlay
/// is shut, on a first run; gone for the run once the overlay opens.
pub fn hint(mut commands: Commands, mut first: ResMut<FirstRun>, overlay: Res<Overlay>, state: Res<State<crate::mode::AppState>>, fe: Option<Res<crate::ui::frontend::Fe>>, shown: Query<Entity, With<Hint>>) {
    if overlay.open {
        first.0 = false;
    }
    let want = first.0 && overlay.allowed && *state.get() == crate::mode::AppState::FrontEnd && fe.is_some_and(|f| f.ui_drawn);
    match (want, shown.iter().next()) {
        (true, None) => {
            commands
                .spawn((
                    Hint,
                    Node {
                        position_type: PositionType::Absolute,
                        bottom: vmin(2.0),
                        left: vmin(2.0),
                        max_width: vw(60.0),
                        padding: UiRect::axes(vmin(1.6), vmin(1.0)),
                        border: UiRect::all(px(2.0)),
                        border_radius: BorderRadius::all(vmin(1.0)),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    BorderColor::all(EDGE),
                    BackgroundColor(Color::srgba(0.06, 0.08, 0.12, 0.88)),
                    GlobalZIndex(i32::MAX - 2),
                ))
                .with_children(|p| {
                    let font = |size: f32| TextFont { font_size: bevy::text::FontSize::VMin(size), ..default() };
                    p.spawn((Text::new("Play online with friends"), font(2.6), TextColor(ACCENT)));
                    p.spawn((Text::new("Press F1 (pad: hold L3, press Select) and open the Online tab: Host a game, or Join with a friend's code."), font(2.1), TextColor(TEXT)));
                });
        }
        (false, Some(e)) => commands.entity(e).despawn(),
        _ => {}
    }
}
