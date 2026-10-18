//! Invitations (`docs/online.md`, *Events from the free ride*): a player
//! entering an event from its free ride the game's way (riding into its
//! start) offers it to the room; each other player answers on screen
//! within [`INVITE_FOR`], and those who said yes ride it together, the
//! starter running that round. Plain state, the lobby's
//! ([`crate::lobby::Lobby::invite`], `answer_invite`, `offer_decided`).
//!
//! **The starter's side** ([`Offer`]): who was asked and what each said.
//! Players who can't join as the starter sees them (World Circuit's event
//! not open in their careers, other gameplay mods for a race, busy in an
//! event of their own) are counted as a no from the start, but still told,
//! so they see what they miss and why. The offer is decided once every
//! player asked has answered (or left), or the countdown and a little
//! more for answers on their way ([`ANSWER_GRACE`]) are over.
//!
//! **The invitee's side** ([`Invite`]): the offer as shown, the countdown
//! on our clock, and our answer; one that can't be taken (why) is answered
//! no at once and only shown.

use std::collections::BTreeMap;

use crate::lobby::PeerKey;

/// How long an invitation is open (ms).
pub const INVITE_FOR: f64 = 20_000.0;
/// After the countdown, how long the starter waits for answers on their
/// way (ms).
pub const ANSWER_GRACE: f64 = 1_000.0;
/// How long an invitation that can't be taken stays on screen (ms).
pub const SHOWN_FOR: f64 = 6_000.0;

/// An invitee's answer, as the starter has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Waiting,
    /// Yes, at this time (our clock): the first to answer take the seats.
    Yes(u64),
    No,
    /// It can't join (as we see it): told, never waited for.
    Cannot,
    Gone,
}

/// Our invitation to the room ([module docs](self)).
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub id: u32,
    pub event: u8,
    pub circuit: bool,
    pub location: u8,
    /// When it was made and when its countdown ends (our clock, ms).
    pub at: f64,
    pub until: f64,
    pub answers: BTreeMap<PeerKey, Answer>,
}

impl Offer {
    /// An offer to `invited` (each peer, and whether it can join as we see
    /// it) at `now`.
    pub fn new(id: u32, event: u8, circuit: bool, location: u8, invited: impl IntoIterator<Item = (PeerKey, bool)>, now: f64) -> Offer {
        let answers = invited.into_iter().map(|(k, can)| (k, if can { Answer::Waiting } else { Answer::Cannot })).collect();
        Offer { id, event, circuit, location, at: now, until: now + INVITE_FOR, answers }
    }

    /// `key`'s answer to invitation `id` at `now`: taken while it is
    /// waited for (once; a late one, past the grace, isn't).
    pub fn answer(&mut self, key: PeerKey, id: u32, yes: bool, now: f64) -> bool {
        if id != self.id || now > self.until + ANSWER_GRACE {
            return false;
        }
        match self.answers.get_mut(&key) {
            Some(a @ Answer::Waiting) => {
                *a = if yes { Answer::Yes(now.max(0.0) as u64) } else { Answer::No };
                true
            }
            _ => false,
        }
    }

    /// `key` left the room: not waited for.
    pub fn left(&mut self, key: PeerKey) {
        if let Some(a) = self.answers.get_mut(&key) {
            *a = Answer::Gone;
        }
    }

    /// Every answer in, or the countdown (and its grace) over.
    pub fn decided(&self, now: f64) -> bool {
        now >= self.until + ANSWER_GRACE || !self.answers.values().any(|a| *a == Answer::Waiting)
    }

    /// Those still waited for.
    pub fn waiting(&self) -> impl Iterator<Item = PeerKey> + '_ {
        self.answers.iter().filter(|(_, a)| **a == Answer::Waiting).map(|(k, _)| *k)
    }

    /// Who said yes, the first to answer first, `most` of them (a race's
    /// seats less the starter's).
    pub fn accepted(&self, most: usize) -> Vec<PeerKey> {
        let mut yes: Vec<(u64, PeerKey)> = self.answers.iter().filter_map(|(&k, a)| if let Answer::Yes(t) = a { Some((*t, k)) } else { None }).collect();
        yes.sort_unstable();
        yes.into_iter().take(most).map(|(_, k)| k).collect()
    }

    /// Seconds left on the countdown (shown).
    pub fn left_s(&self, now: f64) -> f64 {
        ((self.until - now) / 1000.0).ceil().max(0.0)
    }
}

/// An invitation to us ([module docs](self)).
#[derive(Debug, Clone, PartialEq)]
pub struct Invite {
    pub id: u32,
    pub from: PeerKey,
    /// The starter's name as the room shows it.
    pub name: String,
    pub event: u8,
    pub circuit: bool,
    pub location: u8,
    /// Its countdown's end (our clock, ms).
    pub until: f64,
    /// Why we can't take it (answered no at once, only shown).
    pub cannot: Option<String>,
    /// Our answer, once given.
    pub answer: Option<bool>,
}

impl Invite {
    /// Open for our answer at `now`.
    pub fn open(&self, now: f64) -> bool {
        self.cannot.is_none() && self.answer.is_none() && now < self.until
    }

    /// Seconds left on the countdown (shown).
    pub fn left_s(&self, now: f64) -> f64 {
        ((self.until - now) / 1000.0).ceil().max(0.0)
    }
}
