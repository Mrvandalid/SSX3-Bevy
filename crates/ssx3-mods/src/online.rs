//! The `online` mod (`docs/online.md`): a lobby over the network, players
//! free riding together (each seeing the others as ghosts) and the host's
//! score events started together, with shared results. The protocol is
//! `ssx3-online`; the game's side `ssx3-game`'s `mods/online.rs`. Here: its
//! options and what a run takes from them.

use crate::{Mod, ModOption, OptionKind, Options};

/// The default signalling server: one on this machine
/// (`ssx3-signal`, or Matchbox's `matchbox_server`, on its port).
pub const DEFAULT_SERVER: &str = "ws://127.0.0.1:3536";

/// The mod's options. All texts but `host`; the flags `--online <room>`,
/// `--online-host <room>`, `--online-server <url>` and `--online-name
/// <name>` set them for a run.
pub const OPTIONS: [ModOption; 5] = [
    ModOption { key: "room", label: "Room", about: "The lobby's name: players giving the same room (and server) meet. Empty: not online.", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
    ModOption { key: "server", label: "Signalling server", about: "The Matchbox signalling server's URL (ws://host:port), which introduces the players; the game itself goes between them.", unit: "", kind: OptionKind::Text { default: DEFAULT_SERVER }, default: 0.0 },
    ModOption { key: "host", label: "Host", about: "Host the room: pick the events and start them. One player hosts.", unit: "", kind: OptionKind::Switch, default: 0.0 },
    ModOption { key: "name", label: "Name", about: "Your name in the lobby; empty: the save's profile name.", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
    ModOption { key: "stun", label: "STUN server", about: "A STUN server's URL (stun:host:port) for players behind NAT; empty: none (a LAN, or this machine).", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
];

/// What a run takes from the options.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    pub room: String,
    pub server: String,
    pub host: bool,
    pub name: String,
    pub stun: String,
}

impl Config {
    pub fn of(options: &Options) -> Config {
        let t = |k| options.text(Mod::Online, k).trim().to_string();
        Config { room: t("room"), server: t("server"), host: options.get(Mod::Online, "host") != 0.0, name: t("name"), stun: t("stun") }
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(c.room_url().unwrap(), "ws://example.test:9000/ssx3-Friday_night_");
    }
}
