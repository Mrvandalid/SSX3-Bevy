//! Bumping in the free ride (`docs/online.md`, *Bumping*): the `online`
//! mod's option `bumping`, which lets two players who both have it on knock
//! into each other's riders by the game's own contact
//! (`ssx3_rider::rivals::contact_body`, `punch_body`, `take_knock`). Each
//! machine moves and knocks only its own rider: the other's rider is a body
//! (its newest snapshot's, carried on to now) its contact meets, and the
//! knock the other rider takes is sent to it ([`Message::Bump`]). Here,
//! the plain state (who may bump whom, the pairs' cooldowns, the knocks
//! sent and taken once each, the immunity after a drop or reset); the
//! game's side is `ssx3-game`'s `mods/online_bump.rs`.
//!
//! **Once per contact.** Both machines usually see the same contact (each
//! its own rider against the other's body), a few ticks apart. Each takes
//! its own knock from its own test and sends the other's; a knock heard
//! within [`DEDUP_TICKS`] of one counted for that pair (ours, or one heard)
//! is that same contact and dropped; and one heard first counts, so our
//! own test of it in the window that follows only pushes the riders apart
//! (the pair's bump cooldown held to the window). A punch is the attacker's
//! machine's alone to see (the punch's window is its pad's): sent, never
//! tested on the victim's machine, taken there unless its rider blocks.
//!
//! **Lag.** A knock heard counts only if its sender saw our rider within
//! [`MARGIN`] of where ours was in the last [`HISTORY`] ticks; otherwise
//! the two machines disagree too much about the contact and it is dropped.

use std::collections::{BTreeMap, VecDeque};

use glam::Vec3;
use ssx3_rider::rivals::Body;

use crate::lobby::{Peer, PeerKey};
use crate::msg::{Activity, Message, Snapshot};

/// A knock another player's machine sent for our rider ([`Message::Bump`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knock {
    pub id: u32,
    pub impulse: f32,
    pub dir: Vec3,
    pub punch: bool,
    /// Where the sender saw our rider (cm, the game's axes).
    pub at: Vec3,
}

/// One contact counted per pair in this many ticks (0.5 s): the other
/// machine's report of the same contact falls in it.
pub const DEDUP_TICKS: u64 = 30;
/// After our rider is placed (a drop, a reset, a checkpoint's return, the
/// ride begun or joined again) no knock is given or taken for
/// [`IMMUNE_MIN`] ticks (0.25 s), and then until it has been clear of
/// every other rider (none within [`CLEAR`]), at most [`IMMUNE_TICKS`]
/// (2 s): a rider placed on another isn't knocked by it, one dropped
/// behind another can ride into it.
pub const IMMUNE_MIN: u64 = 15;
pub const IMMUNE_TICKS: u64 = 120;
/// Clear of another rider: this far (cm) between the roots.
pub const CLEAR: f32 = 300.0;
/// How far (cm) the sender's view of our rider may be from where it was.
pub const MARGIN: f32 = 300.0;
/// Our rider's places kept (ticks: half a second).
pub const HISTORY: usize = 30;
/// The longest a body is carried on past its snapshot (ms), as a ghost is
/// (`crate::interp::EXTRAPOLATE`).
pub const CARRY: f64 = crate::interp::EXTRAPOLATE;

/// Whether our rider and a peer's may bump: both players have `bumping`
/// on, both ride free (no event, no round of their own) on the same
/// location, and the peer's newest snapshot carries a body (sent only
/// while its rider can be bumped, [`Bumping::sends_body`]), and the peer
/// hasn't its game paused (`crate::pause`: a paused rider is immune; ours
/// paused, the game passes `we_free` false, so we neither test nor send a
/// body).
pub fn may_bump(ours: bool, we_free: bool, location: u8, peer: &Peer, now: f64) -> bool {
    ours && we_free
        && peer.accepted()
        && peer.bumping
        && peer.activity == Activity::FreeRide
        && !peer.paused
        && peer.location == location
        && !peer.timeline.stale(now)
        && peer.timeline.newest().is_some_and(|s| s.location == location && s.shown && s.body.is_some())
}

/// A snapshot's body carried on by its velocity for `age` ms (at most
/// [`CARRY`]): where the other rider is now, as well as we know.
pub fn body_now(s: &Snapshot, age: f64) -> Option<Body> {
    let b = s.body.as_deref()?;
    let t = (age.clamp(0.0, CARRY) / 1000.0) as f32;
    Some(b.carried(b.vel * t))
}

#[derive(Debug, Clone, Default)]
struct Pair {
    /// The bump's and our punch's cooldowns, as the contact left them.
    cool: [u32; 2],
    /// The tick of the last bump counted (ours, or one heard).
    counted: Option<u64>,
    /// The newest knock's id heard from it.
    heard: Option<u32>,
}

/// What a contact of ours did, for [`Bumping::after_step`]: with whom, our
/// knock (whether it crashed), the other's knock to send, a punch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub with: PeerKey,
    pub ours: Option<bool>,
    pub theirs: Option<(f32, Vec3)>,
    pub punch: bool,
}

/// The bumping's state on one machine ([module docs](self)).
#[derive(Debug, Clone, Default)]
pub struct Bumping {
    tick: u64,
    /// When our rider was last placed, and whether it has been clear of
    /// the others since.
    placed: u64,
    clear: bool,
    history: VecDeque<Vec3>,
    pairs: BTreeMap<PeerKey, Pair>,
    next_id: u32,
    /// The bodies offered to the last step, where each was.
    offered: Vec<(PeerKey, Vec3)>,
    /// Our punches sent (to whom, the id, the tick), for their machines'
    /// word that they crashed it ([`Bumping::knocked_down`]); the punches
    /// heard for the next step (from whom, the id), answered when one
    /// crashes our rider.
    punched: Vec<(PeerKey, u32, u64)>,
    punches_heard: Vec<(PeerKey, u32)>,
}

/// How long our punch waits for its knockdown's word (ticks: 2 s).
const KNOCKDOWN_WAIT: u64 = 120;

impl Bumping {
    /// A riders' tick: our rider at `pos`; `placed` (a drop, a reset, the
    /// ride set up) starts the immunity.
    pub fn tick(&mut self, pos: Vec3, placed: bool) {
        self.tick += 1;
        if placed {
            self.immunize();
        }
        self.history.push_back(pos);
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
    }

    /// Our rider placed: immune from now ([`IMMUNE_MIN`]), and our places
    /// forgotten (the rider is somewhere else).
    pub fn immunize(&mut self) {
        (self.placed, self.clear) = (self.tick, false);
        self.history.clear();
    }

    pub fn immune(&self) -> bool {
        let since = self.tick - self.placed;
        since < IMMUNE_MIN || (!self.clear && since < IMMUNE_TICKS)
    }

    /// Whether our snapshots carry our body: `bumping` on, riding free,
    /// and our rider not resetting (`resetting`); immune or not (the
    /// snapshot says, [`Snapshot::immune`]: the others keep clear of an
    /// immune rider too, and see whether theirs is clear of it).
    pub fn sends_body(&self, ours: bool, we_free: bool, resetting: bool) -> bool {
        ours && we_free && !resetting
    }

    /// The bodies for this tick's step ([`ssx3_race::race::Foreign`]):
    /// each peer's (`candidates`, those [`may_bump`] allows, their bodies
    /// now and whether immune) with its pair's cooldowns; the bump's held
    /// while a contact counted lately is in its window. None while we are
    /// immune, and none of an immune rider.
    pub fn bodies(&mut self, candidates: Vec<(PeerKey, Body, bool)>) -> Vec<(PeerKey, Body, [u32; 2])> {
        self.offered.clear();
        if let Some(&at) = self.history.back()
            && candidates.iter().all(|(_, b, _)| b.pos.distance(at) > CLEAR)
        {
            self.clear = true;
        }
        if self.immune() {
            return Vec::new();
        }
        let tick = self.tick;
        candidates
            .into_iter()
            .filter(|(_, _, immune)| !immune)
            .map(|(k, b, _)| {
                let p = self.pairs.entry(k).or_default();
                let mut cool = p.cool;
                if let Some(t) = p.counted.filter(|&t| tick < t + DEDUP_TICKS) {
                    // `contact_body` counts it down once first.
                    cool[0] = cool[0].max((t + DEDUP_TICKS - tick + 1) as u32);
                }
                self.offered.push((k, b.pos));
                (k, b, cool)
            })
            .collect()
    }

    /// After the step: the cooldowns the contact left (`bodies`, the step's
    /// own list back) and its hits; the knocks to send (to whom, the
    /// message). A bump ours counts for its pair.
    pub fn after_step(&mut self, bodies: &[(PeerKey, Body, [u32; 2])], hits: &[Hit]) -> Vec<(PeerKey, Message)> {
        for (k, _, cool) in bodies {
            if let Some(p) = self.pairs.get_mut(k) {
                p.cool = *cool;
            }
        }
        let mut out = Vec::new();
        // A punch heard that crashed our rider: its sender told, so its
        // machine shows the game's knockdown message.
        let heard = std::mem::take(&mut self.punches_heard);
        for h in hits.iter().filter(|h| h.punch && h.theirs.is_none() && h.ours == Some(true)) {
            if let Some(&(_, id)) = heard.iter().rev().find(|(k, _)| *k == h.with) {
                out.push((h.with, Message::KnockedDown { id }));
            }
        }
        let tick = self.tick;
        self.punched.retain(|(_, _, t)| tick < t + KNOCKDOWN_WAIT);
        for h in hits {
            let Some((impulse, dir)) = h.theirs else { continue };
            if !h.punch {
                self.pairs.entry(h.with).or_default().counted = Some(self.tick);
            }
            let at = self.offered.iter().find(|(k, _)| *k == h.with).map_or(Vec3::ZERO, |(_, at)| *at);
            self.next_id = self.next_id.wrapping_add(1);
            if h.punch {
                self.punched.push((h.with, self.next_id, self.tick));
            }
            out.push((h.with, Message::Bump { id: self.next_id, impulse, dir, punch: h.punch, at }));
        }
        out
    }

    /// A knock heard from `from`: the knock our rider takes (from whom, the
    /// impulse, its direction, a punch), or why not.
    pub fn receive(&mut self, from: PeerKey, k: Knock, allowed: bool) -> Result<(PeerKey, f32, Vec3, bool), &'static str> {
        if !allowed {
            return Err("not bumping with that player");
        }
        if self.immune() {
            return Err("immune (just placed)");
        }
        let tick = self.tick;
        let p = self.pairs.entry(from).or_default();
        if p.heard.is_some_and(|h| h.wrapping_sub(k.id) < u32::MAX / 2) {
            return Err("heard already");
        }
        p.heard = Some(k.id);
        if !self.history.iter().any(|h| h.distance(k.at) <= MARGIN) {
            return Err("its view of our rider is too far off");
        }
        if !k.punch {
            if p.counted.is_some_and(|t| tick < t + DEDUP_TICKS) {
                return Err("the same contact, counted already");
            }
            p.counted = Some(tick);
        }
        if k.punch {
            self.punches_heard.push((from, k.id));
        }
        Ok((from, k.impulse, k.dir, k.punch))
    }

    /// `from`'s word that our punch `id` crashed its rider: true once, for
    /// a punch of ours to it still waiting (then the game's knockdown
    /// message is ours, as for an AI rider knocked down).
    pub fn knocked_down(&mut self, from: PeerKey, id: u32) -> bool {
        let Some(at) = self.punched.iter().position(|&(k, i, _)| k == from && i == id) else { return false };
        self.punched.remove(at);
        true
    }

    /// A player gone (or not bumping now): its pair forgotten.
    pub fn forget(&mut self, key: PeerKey) {
        self.pairs.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::Hello;

    fn body(x: f32) -> Body {
        Body { pos: Vec3::new(x, 0.0, 0.0), tree: Vec::new(), size: 0.85, normal: Vec3::Z, vel: Vec3::new(1000.0, 0.0, 0.0), mass: 65.0 }
    }

    fn peer(bumping: bool, location: u8, activity: Activity, with_body: bool) -> Peer {
        let mut p = Peer { hello: Some(Hello::default()), bumping, location, activity, ..Default::default() };
        let s = Snapshot { seq: 1, time: 0, location, body: with_body.then(|| Box::new(body(0.0))), ..Default::default() };
        p.timeline.push(s, 0.0);
        p
    }

    fn knock(id: u32, punch: bool) -> Knock {
        Knock { id, impulse: 300.0, dir: Vec3::X, punch, at: Vec3::ZERO }
    }

    #[test]
    fn only_two_players_both_opted_in_riding_free_together_bump() {
        let p = peer(true, 3, Activity::FreeRide, true);
        assert!(may_bump(true, true, 3, &p, 10.0));
        // Ours off, theirs off, we in an event, another location.
        assert!(!may_bump(false, true, 3, &p, 10.0));
        assert!(!may_bump(true, true, 3, &peer(false, 3, Activity::FreeRide, true), 10.0));
        assert!(!may_bump(true, false, 3, &p, 10.0));
        assert!(!may_bump(true, true, 4, &p, 10.0));
        // They're in an event, their rider can't be bumped now (no body),
        // their news is stale.
        assert!(!may_bump(true, true, 3, &peer(true, 3, Activity::Running { event: 1, round: 1 }, true), 10.0));
        assert!(!may_bump(true, true, 3, &peer(true, 3, Activity::FreeRide, false), 10.0));
        assert!(!may_bump(true, true, 3, &p, 10_000.0));
    }

    #[test]
    fn a_paused_rider_neither_knocks_nor_is_knocked() {
        // Theirs paused: not tested, its knocks not taken.
        let mut p = peer(true, 3, Activity::FreeRide, true);
        p.paused = true;
        assert!(!may_bump(true, true, 3, &p, 10.0));
        // Ours paused (riding free, but not for bumping): no test of
        // theirs, no body sent for them to test.
        p.paused = false;
        let paused = true;
        assert!(!may_bump(true, !paused, 3, &p, 10.0));
        assert!(!Bumping::default().sends_body(true, !paused, false));
    }

    #[test]
    fn a_body_is_carried_to_now_and_no_further_than_a_ghost() {
        let s = Snapshot { body: Some(Box::new(body(0.0))), ..Default::default() };
        assert_eq!(body_now(&s, 100.0).unwrap().pos.x, 100.0);
        assert_eq!(body_now(&s, 1000.0).unwrap().pos.x, 150.0);
        assert!(body_now(&Snapshot::default(), 0.0).is_none());
    }

    #[test]
    fn a_contact_both_machines_see_counts_once() {
        let (mut a, mut b) = (Bumping::default(), Bumping::default());
        for _ in 0..200 {
            a.tick(Vec3::ZERO, false);
            b.tick(Vec3::ZERO, false);
        }
        // A sees it first: its knock taken, B's sent.
        a.bodies(vec![(2, body(50.0), false)]);
        let sent = a.after_step(&[], &[Hit { with: 2, ours: Some(false), theirs: Some((-200.0, Vec3::X)), punch: false }]);
        let [(to, Message::Bump { id, impulse, dir, punch, at })] = sent.as_slice() else { panic!() };
        assert_eq!((*to, *impulse, *punch), (2, -200.0, false));
        // B hears it first: taken, and B's own test of the contact just
        // after only pushes (its bump's cooldown held for the window).
        let k = Knock { id: *id, impulse: *impulse, dir: *dir, punch: *punch, at: *at };
        assert_eq!(b.receive(1, k, true), Ok((1, -200.0, Vec3::X, false)));
        b.tick(Vec3::ZERO, false);
        let offered = b.bodies(vec![(1, body(0.0), false)]);
        assert!(offered[0].2[0] > 1);
        // B saw it first too (its knock taken, A's sent): A drops it.
        let sent = b.after_step(&[], &[Hit { with: 1, ours: Some(false), theirs: Some((200.0, -Vec3::X)), punch: false }]);
        let [(_, Message::Bump { id, impulse, dir, punch, at })] = sent.as_slice() else { panic!() };
        assert_eq!(a.receive(2, Knock { id: *id, impulse: *impulse, dir: *dir, punch: *punch, at: *at }, true), Err("the same contact, counted already"));
        // The same packet twice: once.
        assert_eq!(a.receive(2, Knock { id: *id, impulse: *impulse, dir: *dir, punch: *punch, at: *at }, true), Err("heard already"));
        // Past the window a new contact counts again.
        for _ in 0..DEDUP_TICKS {
            a.tick(Vec3::ZERO, false);
        }
        assert!(a.receive(2, knock(id + 1, false), true).is_ok());
    }

    #[test]
    fn punches_are_the_attackers_and_never_deduplicated_against_bumps() {
        let mut a = Bumping::default();
        for _ in 0..200 {
            a.tick(Vec3::ZERO, false);
        }
        assert!(a.receive(2, knock(1, false), true).is_ok());
        assert!(a.receive(2, knock(2, true), true).is_ok());
    }

    #[test]
    fn a_punch_that_crashes_is_told_to_its_attacker_once() {
        let (mut a, mut b) = (Bumping::default(), Bumping::default());
        for _ in 0..200 {
            a.tick(Vec3::ZERO, false);
            b.tick(Vec3::ZERO, false);
        }
        // A's punch on B's rider, sent.
        a.bodies(vec![(2, body(50.0), false)]);
        let sent = a.after_step(&[], &[Hit { with: 2, ours: None, theirs: Some((-700.0, Vec3::X)), punch: true }]);
        let [(_, Message::Bump { id, impulse, dir, punch, at })] = sent.as_slice() else { panic!() };
        // B takes it and crashes: A told, with the punch's id.
        assert!(b.receive(1, Knock { id: *id, impulse: *impulse, dir: *dir, punch: *punch, at: *at }, true).is_ok());
        let told = b.after_step(&[], &[Hit { with: 1, ours: Some(true), theirs: None, punch: true }]);
        assert_eq!(told, vec![(1, Message::KnockedDown { id: *id })]);
        // A's knockdown, once; another id or another player's word: none.
        assert!(!a.knocked_down(3, *id));
        assert!(!a.knocked_down(2, id + 1));
        assert!(a.knocked_down(2, *id));
        assert!(!a.knocked_down(2, *id));
        // A punch that only wobbles, or a bump that crashes: nothing told.
        assert!(b.receive(1, knock(id + 5, true), true).is_ok());
        assert!(b.after_step(&[], &[Hit { with: 1, ours: Some(false), theirs: None, punch: true }]).is_empty());
        assert!(b.after_step(&[], &[Hit { with: 1, ours: Some(true), theirs: None, punch: false }]).is_empty());
        // The word comes too late (past 2 s): not ours to show.
        let sent = a.after_step(&[], &[Hit { with: 2, ours: None, theirs: Some((-700.0, Vec3::X)), punch: true }]);
        let [(_, Message::Bump { id, .. })] = sent.as_slice() else { panic!() };
        for _ in 0..KNOCKDOWN_WAIT {
            a.tick(Vec3::ZERO, false);
        }
        a.after_step(&[], &[]);
        assert!(!a.knocked_down(2, *id));
    }

    #[test]
    fn a_rider_placed_on_another_is_immune_until_clear_of_it() {
        let mut a = Bumping::default();
        a.tick(Vec3::ZERO, true);
        assert!(a.immune());
        // Its body is sent all the same (the others see it immune).
        assert!(a.sends_body(true, true, false));
        assert!(!a.sends_body(true, true, true));
        assert!(!a.sends_body(false, true, false));
        assert!(a.bodies(vec![(2, body(10.0), false)]).is_empty());
        assert_eq!(a.receive(2, knock(1, false), true), Err("immune (just placed)"));
        // Still on the other rider past the shortest immunity: immune.
        for _ in 0..IMMUNE_MIN {
            a.tick(Vec3::ZERO, false);
        }
        assert!(a.bodies(vec![(2, body(10.0), false)]).is_empty());
        // Clear of it once: knocks again.
        a.bodies(vec![(2, body(CLEAR + 1.0), false)]);
        assert!(!a.immune());
        assert_eq!(a.bodies(vec![(2, body(10.0), false)]).len(), 1);
        assert!(a.receive(2, knock(2, false), true).is_ok());
        // An immune rider isn't offered.
        assert!(a.bodies(vec![(2, body(10.0), true)]).is_empty());
    }

    #[test]
    fn a_rider_dropped_behind_another_rides_into_it() {
        let mut a = Bumping::default();
        a.tick(Vec3::ZERO, true);
        assert!(a.bodies(vec![(2, body(500.0), false)]).is_empty());
        for _ in 0..IMMUNE_MIN {
            a.tick(Vec3::ZERO, false);
        }
        assert_eq!(a.bodies(vec![(2, body(60.0), false)]).len(), 1);
    }

    #[test]
    fn immunity_ends_after_two_seconds_on_another_rider() {
        let mut a = Bumping::default();
        a.tick(Vec3::ZERO, true);
        for _ in 0..IMMUNE_TICKS {
            a.bodies(vec![(2, body(10.0), false)]);
            a.tick(Vec3::ZERO, false);
        }
        assert!(!a.immune());
    }

    #[test]
    fn a_knock_from_a_view_too_far_off_or_a_player_not_bumping_is_dropped() {
        let mut a = Bumping::default();
        for _ in 0..200 {
            a.tick(Vec3::ZERO, false);
        }
        assert_eq!(a.receive(2, Knock { at: Vec3::new(MARGIN + 1.0, 0.0, 0.0), ..knock(1, false) }, true), Err("its view of our rider is too far off"));
        assert_eq!(a.receive(2, knock(2, false), false), Err("not bumping with that player"));
        // Where we were a few ticks ago is near enough.
        a.tick(Vec3::new(500.0, 0.0, 0.0), false);
        assert!(a.receive(2, knock(3, false), true).is_ok());
    }

    #[test]
    fn the_knock_goes_over_the_wire_and_back() {
        let m = Message::Bump { id: 7, impulse: -321.5, dir: Vec3::new(0.0, 1.0, 0.0), punch: true, at: Vec3::new(1.0, 2.0, 3.0) };
        assert_eq!(Message::decode(&m.encode()), Ok(m));
        let s = Snapshot { body: Some(Box::new(Body { tree: vec![Vec3::ONE; 10], ..body(5.0) })), ..Default::default() };
        let Ok(Message::State(back)) = Message::decode(&Message::State(s.clone()).encode()) else { panic!() };
        assert_eq!(back.body, s.body);
    }
}
