//! The window's icon (the taskbar's and the title bar's). Explorer and the
//! volume mixer read the icon the build embeds in the executable
//! (`build.rs`), but the taskbar and the title bar show the window's own,
//! which winit leaves blank unless it's set: on Windows it's set here from
//! that embedded resource (id 1, as `winresource` writes it), once the
//! primary window exists. Other platforms take their icon from the
//! package (a `.desktop` file, the app bundle), so nothing is done there.

use bevy::prelude::*;

pub struct WindowIconPlugin;

impl Plugin for WindowIconPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(windows)]
        app.add_systems(Update, set_icon);
        #[cfg(not(windows))]
        let _ = app;
    }
}

/// Sets the primary window's icon from the executable's resource, once.
#[cfg(windows)]
fn set_icon(
    _main_thread: bevy::ecs::system::NonSendMarker,
    primary: Query<Entity, With<bevy::window::PrimaryWindow>>,
    mut done: Local<bool>,
) {
    use winit::platform::windows::IconExtWindows;
    if *done {
        return;
    }
    let Ok(entity) = primary.single() else { return };
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let Some(window) = windows.get_window(entity) else { return };
        match winit::window::Icon::from_resource(1, None) {
            Ok(icon) => window.set_window_icon(Some(icon)),
            // A build without the SDK has no icon resource: the blank one stays.
            Err(e) => info!("window icon: none in the executable ({e})"),
        }
        *done = true;
    });
}
