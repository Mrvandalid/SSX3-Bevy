//! The `online` mod's seam with the settings overlay's Online tab
//! (`docs/online.md`, *The Online tab*; `crate::ui::overlay::online_tab`):
//! what the tab asks of the connection ([`OnlineAsks`]: host, join, leave,
//! the lobby's actions) and what it shows of it ([`OnlineStatus`]), kept
//! apart so the tab is plain logic and the connection stays the mod's
//! (`crate::mods::online`, `control`). Both resources exist in every run;
//! with the mod off and nothing asked they stay empty and nothing reads
//! them.

use bevy::prelude::*;

/// What the Online tab (or a key) asks of the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Connect to the room the options name (host, join or host on this
    /// PC, as the options say); connected under other options, again.
    Connect,
    /// Leave the room (a round under way left for the free ride), the
    /// built-in server stopped.
    Leave,
    /// The lobby's: ready or not (5), the host's pick stepped (6), Quick
    /// Play's or World Circuit's (8), start (/), the panel shown (7).
    Ready,
    Pick(i32),
    Circuit,
    Start,
    Panel,
    /// The free ride together: the player the drop row picks stepped,
    /// drop near it, an invitation answered.
    DropPick(i32),
    Drop,
    Answer(bool),
    /// The code for the others copied to the clipboard (the tab's own:
    /// never reaches the mod).
    Copy,
    /// Join a game: the join code typed first (the tab's own: its typing
    /// kept asks [`Ask::Connect`]).
    TypeJoin,
}

/// The asks of this frame, taken by the mod's `control`.
#[derive(Resource, Default, Debug)]
pub struct OnlineAsks(pub Vec<Ask>);

/// The connection as the tab shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// Not online.
    #[default]
    Off,
    /// Connecting: the socket open, no peer id from the server yet.
    Connecting,
    Connected,
    /// The connection lost or not made: trying again (why).
    Retrying(String),
    /// Couldn't start (why: no room, the built-in server's port taken...).
    Failed(String),
}

/// What the Online tab shows, written each frame by the mod's `control`.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct OnlineStatus {
    pub link: Link,
    /// The connection's line, as the lobby's panel says it.
    pub line: String,
    pub room: String,
    pub hosting: bool,
    pub ready: bool,
    /// The host's pick (its name), and whether as World Circuit's.
    pub pick: Option<String>,
    pub circuit: bool,
    /// A round under way.
    pub round: bool,
    /// The online panel (7) shown.
    pub panel: bool,
    /// The other players: name, round trip.
    pub players: Vec<String>,
    /// The built-in signalling server: the URLs others can give, or why
    /// it isn't running; none while it isn't asked for.
    pub server: Option<Result<Vec<String>, String>>,
    /// The last thing said (the news, or why an ask couldn't be done).
    pub said: String,
    /// The other players to drop near (name and where), the one picked,
    /// and an invitation to us open (what).
    pub drop_targets: Vec<String>,
    pub drop_pick: usize,
    pub invite: Option<String>,
    /// What the others type to join (`ROOM@192.168.1.20`,
    /// `ssx3_mods::online::Config::share_code`): hosting on this PC, in
    /// the room.
    pub share: Option<String>,
    /// Our name in the room (the option's, else the save's profile's).
    pub name: String,
}

/// The front end's Online item's words with the mod on (`ssx3_hud::
/// frontend::Frontend::set_online`): "Online", or the room and how many
/// are in it.
pub fn menu_words(st: &OnlineStatus) -> String {
    match &st.link {
        Link::Connected => format!("Online - {} ({} here)", st.room, st.players.len() + 1),
        Link::Connecting | Link::Retrying(_) => format!("Online - {}...", st.room),
        _ => "Online".into(),
    }
}

impl OnlineStatus {
    /// In a room (connected, or trying to be).
    pub fn online(&self) -> bool {
        matches!(self.link, Link::Connecting | Link::Connected | Link::Retrying(_))
    }
}
