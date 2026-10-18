//! The `online` mod's bumping, the game's side (`docs/online.md`,
//! *Bumping*; the state is `ssx3_online::bump`): with the option `bumping`
//! on, in the free ride, the other players who have it on too are bodies
//! our rider's contact meets in the race's post-step (the seam
//! `ssx3_race::race::Race::foreign`, filled before each step by
//! [`before_step`] from `crate::ride::step`), our knocks of theirs sent to
//! them, theirs of ours taken there. Without the mod there is no [`Bumps`]
//! and the race's seam stays empty: nothing happens.

use bevy::prelude::*;
use ssx3_online::bump::{Bumping, Hit};
use ssx3_online::lobby::{Out, PeerKey};
use ssx3_online::msg::Message;
use ssx3_rider::rivals::Body;

use super::online::Online;

/// A rider moved further than this in a tick (cm) was placed (a drop, a
/// reset's placing, a checkpoint's return).
const PLACED_JUMP: f32 = 1000.0;

/// The bumping's state between the frame (the network) and the riders'
/// ticks ([module docs](self)).
#[derive(Resource, Default)]
pub struct Bumps {
    state: Bumping,
    /// Our option on and riding free (as last seen by the frame).
    on: bool,
    /// The bodies to meet (each peer's now, and whether immune), the
    /// knocks to take, and the knocks to send.
    candidates: Vec<(PeerKey, Body, bool)>,
    incoming: Vec<(PeerKey, f32, Vec3, bool)>,
    outgoing: Vec<(PeerKey, Message)>,
    /// What happened, for the log (names are the frame's).
    said: Vec<(PeerKey, String)>,
    /// Where our rider was at the last tick, and the race it was in.
    last: Option<Vec3>,
    epoch: Option<u32>,
    /// Our rider knocked since the last frame; the tools' next picture
    /// (`SSX3_ONLINE_SHOTS`) and those taken.
    knocked: bool,
    shoot: Option<f64>,
    shots: u32,
    /// Our punches another player's machine says crashed its rider: the
    /// game's knockdown message (and its meter, its count) for our rider
    /// at the next tick, as for an AI rider knocked down
    /// (`rivalry_punch_crash`; no rivalry tally for a player).
    knockdowns: u32,
    /// The tools' picture of our knockdown's message (`SSX3_ONLINE_SHOTS`:
    /// `-knockdown.png`), 0.3 s after it.
    knocked_down_shot: Option<f64>,
}

impl Bumps {
    /// Whether our rider's contact meets this player's rider now (both
    /// with the option on, riding free on one location): its ghost is
    /// then drawn where the contact takes it (`crate::mods::online`,
    /// `ghosts`).
    pub(crate) fn meets(&self, key: PeerKey) -> bool {
        self.on && self.candidates.iter().any(|(k, ..)| *k == key)
    }

    /// Whether our snapshots carry our body now (`ssx3_online::bump::
    /// Bumping::sends_body`), and immune.
    pub(crate) fn body_of(&self, ride: &crate::ride::Ride) -> Option<(Body, bool)> {
        let r = ride.race.racers.get(ride.you)?;
        self.state.sends_body(self.on, true, r.board.reset.is_some()).then(|| (Body::of(&r.board), self.state.immune()))
    }
}

/// Each frame: our option told to the room, the bodies of the players we
/// may bump (their newest snapshots' carried on to now), the knocks heard
/// (each taken once, [`Bumping::receive`]) and ours sent.
pub(crate) fn frame(mut commands: Commands, mut online: ResMut<Online>, bumps: Option<ResMut<Bumps>>, args: Res<crate::Args>, ride: Option<Res<crate::ride::Ride>>) {
    let Some(mut bumps) = bumps else {
        commands.insert_resource(Bumps::default());
        return;
    };
    let online = &mut *online;
    let now = online.now();
    let ours = ssx3_mods::online::bumping(&args.mod_options);
    let mut outs = online.lobby.set_bumping(ours, now);
    // Paused in the free ride (`super::online_pause`) our rider neither
    // knocks nor is knocked: no test, no body sent.
    let free = online.lobby.free && ride.is_some() && !online.lobby.paused;
    let location = ride.as_deref().map_or(0, |r| r.location);
    bumps.on = ours && free;
    let may = |p: &ssx3_online::lobby::Peer| ssx3_online::bump::may_bump(ours, free, location, p, now);
    bumps.candidates = online
        .lobby
        .accepted()
        .filter(|(_, p)| may(p))
        .filter_map(|(k, p)| {
            let s = p.timeline.newest()?;
            Some((k, ssx3_online::bump::body_now(s, p.timeline.newest_age(now)?)?, s.immune))
        })
        .collect();
    for (from, k) in std::mem::take(&mut online.lobby.bumps) {
        let name = online.lobby.peers.get(&from).map_or("?", |p| p.name()).to_string();
        let allowed = online.lobby.peers.get(&from).is_some_and(may);
        match bumps.state.receive(from, k, allowed) {
            Ok(knock) => {
                info!("online: bump: {name}'s {} reached us (impulse {:.0} along {:.2}): taking it", if k.punch { "punch" } else { "bump" }, k.impulse, k.dir);
                bumps.incoming.push(knock);
            }
            Err(why) => info!("online: bump: {name}'s {} not taken: {why}", if k.punch { "punch" } else { "bump" }),
        }
    }
    // Our punches that crashed another player's rider, as its machine
    // tells it.
    for (from, id) in std::mem::take(&mut online.lobby.knocked_down) {
        let name = online.lobby.peers.get(&from).map_or("?", |p| p.name()).to_string();
        if bumps.on && bumps.state.knocked_down(from, id) {
            info!("online: bump: our punch knocked {name} down");
            bumps.knockdowns += 1;
            bumps.knocked_down_shot = Some(now + 300.0);
        }
    }
    if !bumps.on {
        bumps.incoming.clear();
        bumps.knockdowns = 0;
    }
    for (k, line) in std::mem::take(&mut bumps.said) {
        let name = online.lobby.peers.get(&k).map_or("?", |p| p.name());
        info!("online: bump: {}", line.replace("{name}", name));
    }
    // The tools' pictures (`SSX3_ONLINE_SHOTS`): our rider knocked, a
    // quarter of a second on (the wobble or the crash under way), three.
    if std::mem::take(&mut bumps.knocked) && bumps.shoot.is_none() {
        bumps.shoot = Some(now + 250.0);
    }
    if bumps.knocked_down_shot.is_some_and(|t| now >= t) {
        bumps.knocked_down_shot = None;
        if let Ok(prefix) = std::env::var("SSX3_ONLINE_SHOTS") {
            let path = format!("{prefix}-knockdown.png");
            info!("online: picture {path}");
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path));
        }
    }
    if bumps.shoot.is_some_and(|t| now >= t) {
        bumps.shoot = None;
        if let Ok(prefix) = std::env::var("SSX3_ONLINE_SHOTS")
            && bumps.shots < 3
        {
            bumps.shots += 1;
            let path = format!("{prefix}-bump{}.png", bumps.shots);
            info!("online: picture {path}");
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path));
        }
    }
    outs.extend(std::mem::take(&mut bumps.outgoing).into_iter().map(|(k, m)| Out::to(k, m)));
    online.send(outs);
}

/// With the mod off (or left): no [`Bumps`].
pub(crate) fn off(mut commands: Commands) {
    commands.remove_resource::<Bumps>();
}

/// Before a riders' tick (`crate::ride::step`): the race's seam filled
/// for our rider, or emptied (bumping off, not riding free).
pub(crate) fn before_step(bumps: Option<&mut Bumps>, ride: &mut crate::ride::Ride, epoch: u32) {
    let Some(b) = bumps else { return };
    let f = &mut ride.race.foreign;
    f.rider = ride.you;
    if b.epoch != Some(epoch) {
        (b.epoch, b.last) = (Some(epoch), None);
        b.state.immunize();
    }
    if !b.on {
        f.bodies.clear();
        f.incoming.clear();
        return;
    }
    f.bodies = b.state.bodies(b.candidates.clone());
    f.incoming = std::mem::take(&mut b.incoming);
    // A punch of ours that knocked a player down: the game's message, as
    // the race gives the puncher of an AI rider (`Race::step`'s
    // `rivalry_punch_crash`).
    if let Some(r) = ride.race.racers.get_mut(ride.you) {
        for _ in 0..std::mem::take(&mut b.knockdowns) {
            r.tricks.knockdown();
        }
    }
}

/// After it: the contacts' cooldowns kept, our knocks of theirs to send,
/// what happened logged, and our rider's place (placed: immune again).
pub(crate) fn after_step(bumps: Option<&mut Bumps>, ride: &crate::ride::Ride, ev: &ssx3_race::race::RaceEvents) {
    let Some(b) = bumps else { return };
    let you = ride.you;
    let hits: Vec<Hit> = ev.foreign.iter().map(|f| Hit { with: f.with, ours: f.hit.ours, theirs: f.hit.theirs, punch: f.hit.punch }).collect();
    let sent = b.state.after_step(&ride.race.foreign.bodies, &hits);
    for h in hits.iter().filter(|h| h.ours.is_some() || h.theirs.is_some()) {
        let what = if h.punch { "punch" } else { "bump" };
        let ours = match h.ours {
            Some(true) => "our rider crashed",
            Some(false) => "our rider wobbled",
            None => "our rider not knocked",
        };
        let theirs = h.theirs.map_or(String::new(), |(i, d)| format!(", {{name}}'s knock sent (impulse {i:.0} along {d:.2})"));
        let at = ride.race.racers.get(you).map_or(Vec3::ZERO, |r| r.board.pos);
        b.said.push((h.with, format!("{what} with {{name}} at {at:.0}: {ours}{theirs}")));
    }
    b.outgoing.extend(sent);
    b.knocked |= hits.iter().any(|h| h.ours.is_some());
    let Some(r) = ride.race.racers.get(you) else { return };
    let jumped = b.last.is_some_and(|p| p.distance(r.board.pos) > PLACED_JUMP);
    let placed = jumped || r.board.reset.is_some() || ride.transition.is_some() || ev.reset.contains(&you) || ev.placed.contains(&you);
    b.state.tick(r.board.pos, placed);
    b.last = Some(r.board.pos);
}
