//! The `online` mod's pause in the free ride together (`docs/online.md`,
//! *Pausing in the free ride*; the controls are `ssx3_online::pause`): in a
//! room, riding free, the game's pause (the pause menu, the online map, the
//! settings overlay's pause) and photo mode don't hold the riders' tick
//! (`GameHud::riders_held`), and our rider takes the paused controls, the
//! brake held, in `crate::ride::step` (`GameHud::rides_paused`). Our status
//! tells the room, whose name tags mark us "paused" and who don't bump us.
//! In a race together, an event or offline nothing changes: the flag stays
//! false and the pause is the game's.

use bevy::prelude::*;

use super::online::Online;

/// What the frame keeps for the log and the tools' pictures.
#[derive(Default)]
pub(crate) struct Watch {
    /// When the speeds were last logged (ms on the session's clock).
    logged: f64,
    /// A paused player seen last frame (ours, or any other's).
    ours: bool,
    theirs: bool,
    /// The tools' pictures (`SSX3_ONLINE_SHOTS`) still to take: when, and
    /// the name.
    shots: Vec<(f64, String)>,
}

/// Each frame, after the free ride's state (`online_invite::invitations`)
/// and before bumping (`online_bump::frame`, which leaves a paused rider
/// alone): whether the pause rides through, and our status's mark. While
/// any player is paused, its rider's speed is logged twice a second (ours
/// from the race, another's from its newest snapshot); with
/// `SSX3_ONLINE_SHOTS` a paused player's ghost is pictured as the pause
/// begins and each second for 3 s (`<prefix>-paused0.png` to `-paused3`),
/// 3 s after it ends (`-unpaused.png`), and our own screen 1 s into our
/// pause (`-mypause.png`).
pub(crate) fn frame(
    mut commands: Commands,
    mut online: ResMut<Online>,
    hud: Option<ResMut<crate::ui::hud::GameHud>>,
    photo: Option<Res<super::camera::Photo>>,
    ride: Option<Res<crate::ride::Ride>>,
    mut watch: Local<Watch>,
) {
    let online = &mut *online;
    let now = online.now();
    let paused = match hud {
        Some(mut hud) => {
            let photo = photo.is_some_and(|p| p.on);
            if (hud.online_free, hud.photo) != (online.free_now, photo) {
                (hud.online_free, hud.photo) = (online.free_now, photo);
            }
            hud.rides_paused()
        }
        None => false,
    };
    let outs = online.lobby.set_paused(paused, now);
    if !outs.is_empty() {
        info!("online: {}", if paused { "paused in the free ride: our rider brakes, the room told" } else { "unpaused: our rider is ours again" });
    }
    online.send(outs);
    // The log and the tools' pictures.
    let theirs: Vec<(String, f32)> = online.lobby.accepted().filter(|(_, p)| p.paused).map(|(_, p)| (p.name().to_string(), p.timeline.newest().map_or(0.0, |s| s.vel.length()))).collect();
    let shots = std::env::var("SSX3_ONLINE_SHOTS").ok();
    if shots.is_some() {
        if !theirs.is_empty() && !watch.theirs {
            watch.shots.extend((0..4).map(|k| (now + 1000.0 * f64::from(k), format!("paused{k}"))));
        }
        if theirs.is_empty() && watch.theirs {
            watch.shots.push((now + 3000.0, "unpaused".into()));
        }
        if paused && !watch.ours {
            watch.shots.push((now + 1000.0, "mypause".into()));
        }
    }
    if theirs.is_empty() == watch.theirs {
        let who = theirs.iter().map(|t| t.0.as_str()).collect::<Vec<_>>().join(", ");
        info!("online: {}", if theirs.is_empty() { "nobody paused now".to_string() } else { format!("{who} paused") });
    }
    (watch.ours, watch.theirs) = (paused, !theirs.is_empty());
    if (paused || !theirs.is_empty()) && now - watch.logged >= 500.0 {
        watch.logged = now;
        let mut line: Vec<String> = theirs.iter().map(|(n, v)| format!("{n} {v:.2} m/s")).collect();
        if paused && let Some(r) = ride.as_deref().and_then(|r| r.race.racers.get(r.you)) {
            line.insert(0, format!("our rider {:.2} m/s", r.board.vel.length() / 100.0));
        }
        info!("online: paused riders: {}", line.join(", "));
    }
    if let Some(prefix) = shots {
        let due: Vec<String> = watch.shots.iter().filter(|(t, _)| now >= *t).map(|(_, n)| n.clone()).collect();
        watch.shots.retain(|(t, _)| now < *t);
        for name in due {
            let path = format!("{prefix}-{name}.png");
            info!("online: picture {path}");
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path));
        }
    }
}

/// The mod off (or left): the pause is the game's.
pub(crate) fn off(hud: Option<ResMut<crate::ui::hud::GameHud>>) {
    if let Some(mut hud) = hud
        && (hud.online_free || hud.photo)
    {
        (hud.online_free, hud.photo) = (false, false);
    }
}

/// The name tag of a player whose game is paused: its name, marked.
pub(crate) fn tag_name(name: &str, paused: bool) -> String {
    if paused { format!("{name} (paused)") } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paused_players_tag_is_marked() {
        assert_eq!(tag_name("Bob", true), "Bob (paused)");
        assert_eq!(tag_name("Bob", false), "Bob");
    }
}
