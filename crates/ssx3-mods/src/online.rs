//! The `online` mod (`docs/online.md`): a lobby over the network, players
//! free riding together (each seeing the others as ghosts) and the host's
//! score events started together, with shared results. The protocol is
//! `ssx3-online`; the game's side `ssx3-game`'s `mods/online.rs`. Here: its
//! options and what a run takes from them.

use crate::{Mod, ModOption, OptionKind, Options};

/// The default signalling server: one on this machine
/// (`ssx3-signal`, or Matchbox's `matchbox_server`, on its port).
pub const DEFAULT_SERVER: &str = "ws://127.0.0.1:3536";

/// The mod's options. All texts but `host` and the races' two numbers;
/// the flags `--online <room>`, `--online-host <room>`, `--online-server
/// <url>` and `--online-name <name>` set them for a run.
pub const OPTIONS: [ModOption; 8] = [
    ModOption { key: "room", label: "Room", about: "The lobby's name: players giving the same room (and server) meet. Empty: not online.", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
    ModOption { key: "server", label: "Signalling server", about: "The Matchbox signalling server's URL (ws://host:port), which introduces the players; the game itself goes between them.", unit: "", kind: OptionKind::Text { default: DEFAULT_SERVER }, default: 0.0 },
    ModOption { key: "host", label: "Host", about: "Host the room: pick the events and start them. One player hosts.", unit: "", kind: OptionKind::Switch, default: 0.0 },
    ModOption { key: "name", label: "Name", about: "Your name in the lobby; empty: the save's profile name.", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
    ModOption {
        key: "id",
        label: "Player id",
        about: "Who you are to the room, made once (empty: made as the game starts, and kept in the settings file): a player back after a lost connection or a restart takes its seat back by it, not by its name.",
        unit: "",
        kind: OptionKind::Text { default: "" },
        default: 0.0,
    },
    ModOption { key: "stun", label: "STUN server", about: "A STUN server's URL (stun:host:port) for players behind NAT; empty: none (a LAN, or this machine).", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
    ModOption {
        key: "input_delay",
        label: "Race input delay",
        about: "Ticks your pad waits before it counts in a race together (the host's setting): more, fewer rollbacks; fewer, quicker controls.",
        unit: " ticks",
        kind: OptionKind::Range { min: 0.0, max: 4.0, step: 1.0 },
        default: 2.0,
    },
    ModOption {
        key: "rollback",
        label: "Race rollback",
        about: "The most ticks a race together runs ahead of a player's pad before it waits for it (the host's setting); 0 waits for every pad.",
        unit: " ticks",
        kind: OptionKind::Range { min: 0.0, max: 12.0, step: 1.0 },
        default: 8.0,
    },
];

/// What a run takes from the options.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    pub room: String,
    pub server: String,
    pub host: bool,
    pub name: String,
    /// The player's id ([`player_id`]); 0: none given.
    pub id: u64,
    pub stun: String,
    /// A race's input delay and most ticks of rollback (the host's count).
    pub input_delay: u8,
    pub rollback: u8,
}

impl Config {
    pub fn of(options: &Options) -> Config {
        let t = |k| options.text(Mod::Online, k).trim().to_string();
        let n = |k, max: f32| options.get(Mod::Online, k).round().clamp(0.0, max) as u8;
        Config { room: t("room"), server: t("server"), host: options.get(Mod::Online, "host") != 0.0, name: t("name"), id: player_id(&t("id")).unwrap_or(0), stun: t("stun"), input_delay: n("input_delay", 4.0), rollback: n("rollback", 12.0) }
    }

    /// The room's URL on the server (`ws://127.0.0.1:3536/<room>`); none
    /// without a room.
    pub fn room_url(&self) -> Option<String> {
        if self.room.is_empty() {
            return None;
        }
        let server = if self.server.is_empty() { DEFAULT_SERVER } else { self.server.trim_end_matches('/') };
        // The room is a path segment: keep it to letters, digits, - and _.
        let room: String = self.room.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        Some(format!("{server}/ssx3-{room}"))
    }
}

/// A player id as the option writes it (16 hex digits); none if it isn't
/// one, or is 0.
pub fn player_id(text: &str) -> Option<u64> {
    u64::from_str_radix(text.trim(), 16).ok().filter(|&id| id != 0)
}

/// A new player id from `entropy` (any bits: the clock, the process),
/// mixed (SplitMix64), never 0; written as the option keeps it.
pub fn new_player_id(entropy: u64) -> String {
    let mut z = entropy.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    format!("{:016x}", (z ^ (z >> 31)).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_id_made_and_read() {
        let a = new_player_id(1);
        assert_eq!(a.len(), 16);
        assert_ne!(a, new_player_id(2));
        assert!(player_id(&a).is_some());
        assert_eq!((player_id(""), player_id("0"), player_id("xyz")), (None, None, None));
        let mut o = Options::default();
        o.set_text(Mod::Online, "id", &a).unwrap();
        assert_eq!(Config::of(&o).id, player_id(&a).unwrap());
    }

    #[test]
    fn the_room_url() {
        let mut o = Options::default();
        assert_eq!(Config::of(&o).room_url(), None);
        o.set_text(Mod::Online, "room", "Friday night!").unwrap();
        assert_eq!(Config::of(&o).room_url().unwrap(), "ws://127.0.0.1:3536/ssx3-Friday_night_");
        o.set_text(Mod::Online, "server", "ws://example.test:9000/").unwrap();
        o.set(Mod::Online, "host", 1.0).unwrap();
        let c = Config::of(&o);
        assert!(c.host);
        assert_eq!((c.input_delay, c.rollback), (2, 8));
        assert_eq!(c.room_url().unwrap(), "ws://example.test:9000/ssx3-Friday_night_");
    }
}
