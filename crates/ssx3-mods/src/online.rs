//! The `online` mod (`docs/online.md`): a lobby over the network, players
//! free riding together (each seeing the others as ghosts) and the host's
//! score events started together, with shared results. The protocol is
//! `ssx3-online`; the game's side `ssx3-game`'s `mods/online.rs`. Here: its
//! options and what a run takes from them.

use crate::{Mod, ModOption, OptionKind, Options};

/// The default signalling server: one on this machine
/// (`ssx3-signal`, or Matchbox's `matchbox_server`, on its port).
pub const DEFAULT_SERVER: &str = "ws://127.0.0.1:3536";

/// The default STUN server: a public one, which only tells a player the
/// address the internet sees it at (`docs/online.md`, *Playing over the
/// internet*); no game data goes through it.
pub const DEFAULT_STUN: &str = "stun:stun.l.google.com:19302";

/// The built-in signalling server's port by default (`ssx3-signal`'s).
pub const DEFAULT_PORT: u16 = 3536;

/// The options whose texts are secrets: never logged, masked in the
/// overlay ([`crate::options::is_secret`]).
pub const SECRETS: [&str; 1] = ["turn_password"];

/// The mod's options. All texts but `host` and the races' two numbers;
/// the flags `--online <room>`, `--online-host <room>`, `--online-server
/// <url>`, `--online-name <name>`, `--online-id <hex>`, `--online-stun`,
/// `--online-turn`, `--online-turn-user`, `--online-turn-password`,
/// `--online-serve` and `--online-serve-port` set them for a run;
/// `bumping` is read as the game runs (`docs/online.md`, *Bumping*).
pub const OPTIONS: [ModOption; 14] = [
    ModOption { key: "room", label: "Room", about: "The lobby's name: players giving the same room (and server) meet. Empty: not online.", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
    ModOption { key: "server", label: "Signalling server", about: "The Matchbox signalling server's URL (ws://host:port, or wss://host for one behind HTTPS), which introduces the players; the game itself goes between them. One on another machine: Host a game hosts through it, and nobody forwards a port.", unit: "", kind: OptionKind::Text { default: DEFAULT_SERVER }, default: 0.0 },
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
    ModOption {
        key: "stun",
        label: "STUN server",
        about: "STUN servers' URLs (stun:host:port, several separated by commas), which tell a player behind NAT its public address; empty: the default (Google's public one); none: no STUN (a LAN, or this machine).",
        unit: "",
        kind: OptionKind::Text { default: DEFAULT_STUN },
        default: 0.0,
    },
    ModOption {
        key: "turn",
        label: "TURN server",
        about: "TURN servers' URLs (turn:host:3478, several separated by commas), relaying the game between players who can't reach each other directly; empty: none.",
        unit: "",
        kind: OptionKind::Text { default: "" },
        default: 0.0,
    },
    ModOption { key: "turn_user", label: "TURN user", about: "The TURN server's user name.", unit: "", kind: OptionKind::Text { default: "" }, default: 0.0 },
    ModOption {
        key: "turn_password",
        label: "TURN password",
        about: "The TURN server's password (kept in the settings file as written; never shown or logged).",
        unit: "",
        kind: OptionKind::Text { default: "" },
        default: 0.0,
    },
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
    ModOption {
        key: "serve",
        label: "Host on this PC",
        about: "Run the signalling server in the game, on this PC, while hosting: the room's server is then this one, and the others join at one of its addresses (the Online tab lists them; over the internet, forward the port).",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
    ModOption {
        key: "serve_port",
        label: "This PC's server port",
        about: "The port the built-in signalling server listens on, on all this PC's addresses (3536 by default); 127.0.0.1:<port> listens on this PC alone.",
        unit: "",
        kind: OptionKind::Text { default: "3536" },
        default: 0.0,
    },
    ModOption {
        key: "bumping",
        label: "Bumping",
        about: "In the free ride, your rider and another player's knock into each other as the game's riders do (the bump's push, the wobble or the crash, a punch), if both of you have this on. Never in events.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// Whether the `bumping` option is on.
pub fn bumping(options: &Options) -> bool {
    options.get(Mod::Online, "bumping") != 0.0
}

/// What a run takes from the options.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Config {
    pub room: String,
    pub server: String,
    pub host: bool,
    pub name: String,
    /// The player's id ([`player_id`]); 0: none given.
    pub id: u64,
    /// The STUN servers as the option has them ([`Config::ice`]).
    pub stun: String,
    /// The TURN servers, their user and password (a secret: this type's
    /// `Debug` leaves it out).
    pub turn: String,
    pub turn_user: String,
    pub turn_password: String,
    /// A race's input delay and most ticks of rollback (the host's count).
    pub input_delay: u8,
    pub rollback: u8,
    /// Run the signalling server in the game ([`Config::serve_bind`]),
    /// and where (the option as written).
    pub serve: bool,
    pub serve_port: String,
}

impl Config {
    pub fn of(options: &Options) -> Config {
        let t = |k| options.text(Mod::Online, k).trim().to_string();
        let n = |k, max: f32| options.get(Mod::Online, k).round().clamp(0.0, max) as u8;
        // A join code (`ROOM@host[:port]`, [`join_code`]) names the
        // signalling server too.
        let (room, server) = match join_code(&t("room")) {
            (room, Some(server)) => (room, server),
            (room, None) => (room, t("server")),
        };
        Config { room, server, host: options.get(Mod::Online, "host") != 0.0, name: t("name"), id: player_id(&t("id")).unwrap_or(0), stun: t("stun"), turn: t("turn"), turn_user: t("turn_user"), turn_password: t("turn_password"), input_delay: n("input_delay", 4.0), rollback: n("rollback", 12.0), serve: options.get(Mod::Online, "serve") != 0.0, serve_port: t("serve_port") }
    }

    /// What to tell the others so they can join: the room, and with this
    /// PC's server (hosting on this PC) the address they reach it at
    /// (`ROOM@192.168.1.20`, the port only when it isn't the default):
    /// what Join takes ([`join_code`]). `lan` is this PC's first LAN
    /// address; none (this PC only): the room alone.
    ///
    /// Hosting through a server on another machine (a rented one,
    /// `docs/signal-server.md`): `ROOM@` and that server
    /// (`XK4P@wss://ssx3.example.net`; a `ws://` one on the default port
    /// by its host alone), which needs no port forwarded by anyone.
    pub fn share_code(&self, lan: Option<std::net::IpAddr>) -> String {
        if !self.serve {
            return match short_server(&self.server_url()) {
                Some(at) => format!("{}@{at}", self.room),
                None => self.room.clone(),
            };
        }
        let port = self.serve_bind().map_or(DEFAULT_PORT, |a| a.port());
        match lan {
            Some(ip) if port == DEFAULT_PORT => format!("{}@{ip}", self.room),
            Some(ip) => format!("{}@{ip}:{port}", self.room),
            None => self.room.clone(),
        }
    }

    /// Where the built-in signalling server listens: `3536` (all the
    /// PC's addresses, `0.0.0.0`), or an address and port
    /// (`127.0.0.1:3536`, this PC alone); empty, [`DEFAULT_PORT`].
    pub fn serve_bind(&self) -> Result<std::net::SocketAddr, String> {
        let t = self.serve_port.trim();
        if t.is_empty() {
            return Ok(std::net::SocketAddr::from(([0, 0, 0, 0], DEFAULT_PORT)));
        }
        if let Ok(port) = t.parse::<u16>() {
            return Ok(std::net::SocketAddr::from(([0, 0, 0, 0], port)));
        }
        t.parse().map_err(|_| format!("{t:?} isn't a port (3536) or an address and port (127.0.0.1:3536)"))
    }

    /// The signalling server's URL: the option's, or with [`Config::serve`]
    /// the built-in one's, reached on this PC.
    pub fn server_url(&self) -> String {
        if self.serve {
            let at = self.serve_bind().unwrap_or_else(|_| std::net::SocketAddr::from(([0, 0, 0, 0], DEFAULT_PORT)));
            let ip = if at.ip().is_unspecified() { std::net::IpAddr::from([127, 0, 0, 1]) } else { at.ip() };
            return format!("ws://{}", std::net::SocketAddr::new(ip, at.port()));
        }
        if self.server.is_empty() { DEFAULT_SERVER.to_string() } else { self.server.trim_end_matches('/').to_string() }
    }

    /// The room's URL on the server (`ws://127.0.0.1:3536/<room>`); none
    /// without a room.
    pub fn room_url(&self) -> Option<String> {
        if self.room.is_empty() {
            return None;
        }
        let server = self.server_url();
        // The room is a path segment: keep it to letters, digits, - and _,
        // in lower case (a code typed as "xk4p" is the room "XK4P").
        let room: String = self.room.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '_' }).collect();
        Some(format!("{server}/ssx3-{room}"))
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("room", &self.room)
            .field("server", &self.server)
            .field("host", &self.host)
            .field("name", &self.name)
            .field("id", &self.id)
            .field("stun", &self.stun)
            .field("turn", &self.turn)
            .field("turn_user", &self.turn_user)
            .field("turn_password", &if self.turn_password.is_empty() { "" } else { "(set)" })
            .field("input_delay", &self.input_delay)
            .field("rollback", &self.rollback)
            .field("serve", &self.serve)
            .field("serve_port", &self.serve_port)
            .finish()
    }
}

/// The ICE servers a run's peer connections are given (Matchbox 0.14's
/// `RtcIceServerConfig` is one entry: its URLs share the user and
/// password, which STUN URLs ignore), what to log of them, and what was
/// left out and why.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Ice {
    pub urls: Vec<String>,
    pub username: Option<String>,
    pub credential: Option<String>,
    /// The STUN and TURN servers kept, by host and port only (no
    /// credentials): for the log.
    pub stun_hosts: Vec<String>,
    pub turn_hosts: Vec<String>,
    /// What was left out, and why (a warning each).
    pub dropped: Vec<String>,
}

impl std::fmt::Debug for Ice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ice").field("stun_hosts", &self.stun_hosts).field("turn_hosts", &self.turn_hosts).field("user", &self.username).field("dropped", &self.dropped).finish_non_exhaustive()
    }
}

/// A comma-separated list of URLs: none for `none` or empty.
pub fn url_list(text: &str) -> Vec<String> {
    if text.trim().eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    text.split(',').map(str::trim).filter(|u| !u.is_empty()).map(str::to_string).collect()
}

/// A STUN or TURN URL's host and port (`stun:host:port?transport=udp` →
/// `host:port`), any `user@` dropped.
pub fn url_host(url: &str) -> &str {
    let rest = url.split_once(':').map_or(url, |(_, r)| r);
    let rest = rest.trim_start_matches("//");
    let rest = rest.rsplit_once('@').map_or(rest, |(_, h)| h);
    rest.split('?').next().unwrap_or(rest)
}

impl Config {
    /// The ICE servers ([`Ice`]): the STUN ones (`stun:`/`stuns:`), and
    /// the TURN ones if a user and password are given. The WebRTC library
    /// (webrtc-ice 0.17) relays only through TURN over UDP: a `turns:` URL,
    /// or one asking for TCP, is left out, as is a URL of another scheme
    /// (one bad URL would fail every peer connection).
    pub fn ice(&self) -> Ice {
        let mut ice = Ice::default();
        // Empty is the default (the overlay once wrote `stun = ""` for the
        // line it hadn't changed); only `none` is none.
        let stun = if self.stun.trim().is_empty() { DEFAULT_STUN } else { self.stun.as_str() };
        for url in url_list(stun) {
            let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
            if scheme == "stun" || scheme == "stuns" {
                ice.stun_hosts.push(url_host(&url).to_string());
                ice.urls.push(url);
            } else {
                ice.dropped.push(format!("{} isn't a STUN URL (stun:host:port): left out", url_host(&url)));
            }
        }
        let turn = url_list(&self.turn);
        if !turn.is_empty() && (self.turn_user.is_empty() || self.turn_password.is_empty()) {
            ice.dropped.push("a TURN server needs the turn_user and turn_password options: TURN left out".into());
            return ice;
        }
        for url in turn {
            let lower = url.to_ascii_lowercase();
            if lower.starts_with("turns:") || lower.contains("transport=tcp") {
                ice.dropped.push(format!("TURN at {}: only TURN over UDP (turn:host:port) relays here, not TLS or TCP: left out", url_host(&url)));
            } else if lower.starts_with("turn:") {
                ice.turn_hosts.push(url_host(&url).to_string());
                ice.urls.push(url);
            } else {
                ice.dropped.push(format!("{} isn't a TURN URL (turn:host:port): left out", url_host(&url)));
            }
        }
        if !ice.turn_hosts.is_empty() {
            ice.username = Some(self.turn_user.clone());
            ice.credential = Some(self.turn_password.clone());
        }
        ice
    }
}

/// Whether a signalling server's URL is on this PC (`127.0.0.1`,
/// `localhost`, `[::1]`, `0.0.0.0`; empty, the default's): Host a game
/// then runs the server in the game, else it hosts through that one.
pub fn is_local_server(url: &str) -> bool {
    let url = url.trim();
    let url = if url.is_empty() { DEFAULT_SERVER } else { url };
    let bare = url.strip_prefix("ws://").or_else(|| url.strip_prefix("wss://")).unwrap_or(url);
    let host = bare.split('/').next().unwrap_or("");
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    host.is_empty() || host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

/// Whether Host a game runs the signalling server in the game: the
/// `server` option names none on another machine.
pub fn host_here(options: &Options) -> bool {
    is_local_server(options.text(Mod::Online, "server"))
}

/// A server as a join code names it after the `@` ([`join_code`] reads it
/// back): `ws://` on the default port by its host alone, else the URL;
/// none for one on this PC.
fn short_server(url: &str) -> Option<String> {
    if is_local_server(url) {
        return None;
    }
    let url = url.trim().trim_end_matches('/');
    let default = format!(":{DEFAULT_PORT}");
    Some(match url.strip_prefix("ws://") {
        Some(bare) => bare.strip_suffix(default.as_str()).unwrap_or(bare).to_string(),
        None => url.to_string(),
    })
}

/// A join code as a player types it: `ROOM`, or `ROOM@host`, `ROOM@host:port`
/// or `ROOM@ws://host:port` (the host's signalling server, port 3536 when
/// not given), or `ROOM@wss://host[:port]` (a server behind HTTPS, as a
/// rented one is: its port 443 when not given). The room (trimmed), and the
/// server's URL if one is named.
pub fn join_code(text: &str) -> (String, Option<String>) {
    let text = text.trim();
    let Some((room, at)) = text.split_once('@') else { return (text.to_string(), None) };
    let at = at.trim().trim_end_matches('/');
    if at.is_empty() {
        return (room.trim().to_string(), None);
    }
    let bare = at.strip_prefix("ws://").or_else(|| at.strip_prefix("wss://")).unwrap_or(at);
    let scheme = if at.starts_with("wss://") { "wss" } else { "ws" };
    // A port given: the host's last `:` followed by digits (an IPv6
    // address is bracketed: `[::1]:3536`).
    let has_port = bare.rsplit_once(':').is_some_and(|(h, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && (!h.contains(':') || h.ends_with(']')));
    let server = if has_port || scheme == "wss" { format!("{scheme}://{bare}") } else { format!("{scheme}://{bare}:{DEFAULT_PORT}") };
    (room.trim().to_string(), Some(server))
}

/// A new room code from `entropy`: four letters and digits a player reads
/// out and types without mistakes (no 0, O, 1, I or L).
pub fn new_room_code(entropy: u64) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut z = u64::from_str_radix(&new_player_id(entropy), 16).unwrap_or(entropy);
    (0..4)
        .map(|_| {
            let c = ALPHABET[(z % ALPHABET.len() as u64) as usize];
            z /= ALPHABET.len() as u64;
            char::from(c)
        })
        .collect()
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
    fn a_join_code_names_the_room_and_the_hosts_server() {
        assert_eq!(join_code(" XK4P "), ("XK4P".to_string(), None));
        assert_eq!(join_code("XK4P@192.168.1.20"), ("XK4P".to_string(), Some("ws://192.168.1.20:3536".to_string())));
        assert_eq!(join_code("xk4p@example.test:4000"), ("xk4p".to_string(), Some("ws://example.test:4000".to_string())));
        assert_eq!(join_code("XK4P@ws://10.0.0.2:3600/"), ("XK4P".to_string(), Some("ws://10.0.0.2:3600".to_string())));
        assert_eq!(join_code("XK4P@[::1]:3536").1.unwrap(), "ws://[::1]:3536");
        // Behind HTTPS (a rented server): its own port, 443 unless given.
        assert_eq!(join_code("XK4P@wss://ssx3.example.net/"), ("XK4P".to_string(), Some("wss://ssx3.example.net".to_string())));
        assert_eq!(join_code("XK4P@wss://ssx3.example.net:8443").1.unwrap(), "wss://ssx3.example.net:8443");
        assert_eq!(join_code("XK4P@").1, None);
        // The room option as a code: the server from it, the room case-blind.
        let mut o = Options::default();
        o.set_text(Mod::Online, "room", "xk4p@192.168.1.20").unwrap();
        let c = Config::of(&o);
        assert_eq!((c.room.as_str(), c.room_url().unwrap()), ("xk4p", "ws://192.168.1.20:3536/ssx3-xk4p".to_string()));
        o.set_text(Mod::Online, "room", "XK4P").unwrap();
        assert_eq!(Config::of(&o).room_url().unwrap(), "ws://127.0.0.1:3536/ssx3-xk4p");
        // What a host on this PC tells the others.
        o.set(Mod::Online, "serve", 1.0).unwrap();
        let lan = Some("192.168.1.20".parse().unwrap());
        assert_eq!(Config::of(&o).share_code(lan), "XK4P@192.168.1.20");
        assert_eq!(Config::of(&o).share_code(None), "XK4P");
        o.set_text(Mod::Online, "serve_port", "4000").unwrap();
        assert_eq!(Config::of(&o).share_code(lan), "XK4P@192.168.1.20:4000");
        // Hosting through a server on another machine: its address in the
        // code, read back by Join; through this PC's own: the room alone.
        o.set(Mod::Online, "serve", 0.0).unwrap();
        assert_eq!(Config::of(&o).share_code(lan), "XK4P");
        assert!(host_here(&o));
        o.set_text(Mod::Online, "server", "wss://ssx3.example.net/").unwrap();
        assert!(!host_here(&o));
        let code = Config::of(&o).share_code(lan);
        assert_eq!(code, "XK4P@wss://ssx3.example.net");
        assert_eq!(join_code(&code).1.unwrap(), "wss://ssx3.example.net");
        o.set_text(Mod::Online, "server", "ws://203.0.113.5:3536").unwrap();
        assert_eq!(Config::of(&o).share_code(lan), "XK4P@203.0.113.5");
        assert_eq!(join_code("XK4P@203.0.113.5").1.unwrap(), "ws://203.0.113.5:3536");
        for local in ["", "ws://127.0.0.1:3536", "ws://localhost:4000", "ws://[::1]:3536", "ws://0.0.0.0:3536"] {
            assert!(is_local_server(local), "{local}");
        }
        o.set_text(Mod::Online, "server", "").unwrap();
        // A new code: four characters of the alphabet, by the entropy.
        let (a, b) = (new_room_code(1), new_room_code(2));
        assert_eq!(a.len(), 4);
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && !a.contains(['0', 'O', '1', 'I', 'L']));
    }

    #[test]
    fn the_room_url() {
        let mut o = Options::default();
        assert_eq!(Config::of(&o).room_url(), None);
        o.set_text(Mod::Online, "room", "Friday night!").unwrap();
        assert_eq!(Config::of(&o).room_url().unwrap(), "ws://127.0.0.1:3536/ssx3-friday_night_");
        o.set_text(Mod::Online, "server", "ws://example.test:9000/").unwrap();
        o.set(Mod::Online, "host", 1.0).unwrap();
        let c = Config::of(&o);
        assert!(c.host);
        assert_eq!((c.input_delay, c.rollback), (2, 8));
        assert_eq!(c.room_url().unwrap(), "ws://example.test:9000/ssx3-friday_night_");
        // Hosting on this PC: the built-in server, reached on this PC.
        o.set(Mod::Online, "serve", 1.0).unwrap();
        assert_eq!(Config::of(&o).serve_bind().unwrap(), "0.0.0.0:3536".parse().unwrap());
        assert_eq!(Config::of(&o).room_url().unwrap(), "ws://127.0.0.1:3536/ssx3-friday_night_");
        o.set_text(Mod::Online, "serve_port", "127.0.0.1:3600").unwrap();
        assert_eq!(Config::of(&o).room_url().unwrap(), "ws://127.0.0.1:3600/ssx3-friday_night_");
        o.set_text(Mod::Online, "serve_port", "4000").unwrap();
        assert_eq!(Config::of(&o).serve_bind().unwrap(), "0.0.0.0:4000".parse().unwrap());
        o.set_text(Mod::Online, "serve_port", "nope").unwrap();
        assert!(Config::of(&o).serve_bind().is_err());
    }

    #[test]
    fn the_ice_servers() {
        let mut o = Options::default();
        // The default: the public STUN server, no TURN.
        let ice = Config::of(&o).ice();
        assert_eq!((ice.urls.clone(), ice.stun_hosts.clone(), ice.username.clone()), (vec![DEFAULT_STUN.to_string()], vec!["stun.l.google.com:19302".to_string()], None));
        // None, written either way, and kept apart from the default.
        for none in ["none", " None "] {
            o.set_text(Mod::Online, "stun", none).unwrap();
            assert_eq!(o.text(Mod::Online, "stun"), none);
            assert!(Config::of(&o).ice().urls.is_empty());
        }
        // Empty (an old overlay's `stun = ""`) is the default, not none.
        o.set_text(Mod::Online, "stun", "").unwrap();
        assert_eq!(Config::of(&o).ice().urls, [DEFAULT_STUN]);
        // Several, and TURN with its user and password.
        o.set_text(Mod::Online, "stun", "stun:a.test:3478, stun:b.test:19302").unwrap();
        o.set_text(Mod::Online, "turn", "turn:relay.test:3478?transport=udp,turns:relay.test:5349,ftp:x").unwrap();
        let ice = Config::of(&o).ice();
        assert_eq!((ice.turn_hosts.len(), ice.dropped.len()), (0, 1), "no user, no TURN");
        o.set_text(Mod::Online, "turn_user", "ssx").unwrap();
        o.set_text(Mod::Online, "turn_password", "hunter2").unwrap();
        let c = Config::of(&o);
        let ice = c.ice();
        assert_eq!(ice.urls, ["stun:a.test:3478", "stun:b.test:19302", "turn:relay.test:3478?transport=udp"]);
        assert_eq!((ice.stun_hosts.len(), ice.turn_hosts.clone(), ice.dropped.len()), (2, vec!["relay.test:3478".to_string()], 2));
        assert_eq!((ice.username.as_deref(), ice.credential.as_deref()), (Some("ssx"), Some("hunter2")));
        // The password never in a Debug, nor a warning.
        for text in [format!("{c:?}"), format!("{ice:?}"), format!("{o:?}"), ice.dropped.join(" ")] {
            assert!(!text.contains("hunter2"), "{text}");
        }
        assert_eq!(url_host("turn:user@h.test:3478?transport=udp"), "h.test:3478");
    }
}
