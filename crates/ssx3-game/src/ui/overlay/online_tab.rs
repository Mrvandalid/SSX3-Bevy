//! The overlay's Online tab (`docs/settings.md`, *Online tab*;
//! `docs/online.md`, *The Online tab*): the `online` mod's connection made
//! and left while the game runs (Host a game, the code for the others,
//! Join a game by its code, Leave), the free ride's rows, the lobby's
//! actions (ready, the host's pick, Quick Play or World Circuit, start,
//! the panel), and the mod's options as rows. Plain logic, tested: what a
//! row shows from the connection's status
//! (`crate::mods::online_menu::OnlineStatus`) and what a press asks of it
//! ([`press`]: an `Ask` for the mod's `control`, and the options it sets).

use ssx3_mods::Mod;

use super::model::{Row, View, When, set_mod};
use crate::mods::online_menu::{Ask, Link, OnlineStatus};
use crate::settings::Settings;

/// A row of the tab that isn't an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlineRow {
    /// The connection: off, connecting, in the room, retrying.
    Status,
    /// Host a game: the room on this PC's own signalling server (a code
    /// made when there is none).
    HostHere,
    /// The code the others type to join (Cross copies it).
    Share,
    /// Join a game: the code typed, then joined ([`joined`]).
    Join,
    Leave,
    /// Host through the signalling server the option names (advanced).
    Host,
    /// The built-in signalling server's addresses.
    Server,
    /// The free ride together: an invitation to us (Cross yes, Left no),
    /// and the drop near a player (Left and Right pick, Cross drops).
    Invite,
    DropNear,
    Ready,
    Pick,
    Circuit,
    Start,
    Panel,
    Players,
}

/// The options shown under *Advanced*, in the tab's order (the player id
/// and `host`, `serve` are the actions' business; the name is the first
/// section's, bumping the free ride's).
pub const FIELDS: [&str; 9] = ["room", "server", "serve_port", "stun", "turn", "turn_user", "turn_password", "input_delay", "rollback"];

fn option_row(key: &str) -> Row {
    Row::ModOption(Mod::Online, Mod::Online.options().iter().position(|o| o.key == key).expect("an online option"))
}

/// The tab's rows: playing online (host, the code, join, leave, the
/// name), the free ride together, the lobby, the advanced settings.
pub fn rows() -> Vec<Row> {
    use OnlineRow::*;
    let first = [Status, HostHere, Share, Join, Leave].into_iter().map(Row::Online).chain([option_row("name")]);
    // Bumping, a switch of the free ride's (`docs/online.md`, *Bumping*).
    let free = [Invite, DropNear].into_iter().map(Row::Online).chain([option_row("bumping")]);
    let lobby = [Players, Ready, Pick, Circuit, Start, Panel].into_iter().map(Row::Online);
    let advanced = FIELDS.iter().map(|k| option_row(k)).chain([Host, Server].into_iter().map(Row::Online));
    first.chain(free).chain(lobby).chain(advanced).collect()
}

/// The heading over a row, if a section starts at it.
pub fn section(row: Row) -> Option<&'static str> {
    match row {
        Row::Online(OnlineRow::Status) => Some("Play online with friends: one hosts, the others join with its code"),
        Row::Online(OnlineRow::Invite) => Some("Free ride together (ride into an event's start to invite the others)"),
        Row::Online(OnlineRow::Players) => Some("Lobby (debug: the host picks and starts for everyone)"),
        r if r == option_row(FIELDS[0]) => Some("Advanced (Cross types a text: the keyboard, or the pad's keys on screen)"),
        _ => None,
    }
}

fn server_text(s: &Settings) -> String {
    ssx3_mods::online::Config::of(&s.mod_options).server_url()
}

/// A row as shown, from the connection's status.
pub fn view(row: OnlineRow, st: &OnlineStatus, s: &Settings) -> View {
    let room = ssx3_mods::online::Config::of(&s.mod_options).room;
    let online = st.online();
    let in_room = st.link == Link::Connected;
    let no_room = room.is_empty();
    let config = ssx3_mods::online::Config::of(&s.mod_options);
    let port = config.serve_port.clone();
    let port_only = config.serve_bind().map_or(ssx3_mods::online::DEFAULT_PORT, |a| a.port());
    let v = |label: String, value: String, about: String, when: When| View { label, value, on: None, partly: false, about, when, not_yet: None, action: true };
    let need_room = |w: When| if no_room { When::Fixed("type a room first (above)") } else { w };
    let host_only = |w: When| if !in_room { When::Fixed("in a room only") } else if !st.hosting { When::Fixed("the host's") } else { w };
    use OnlineRow::*;
    match row {
        Status => {
            let value = match &st.link {
                Link::Off => "not online".to_string(),
                Link::Connecting => "connecting".into(),
                Link::Connected if st.hosting => format!("hosting, {} here", st.players.len() + 1),
                Link::Connected => format!("in the room, {} here", st.players.len() + 1),
                Link::Retrying(_) => "retrying".into(),
                Link::Failed(_) => "couldn't connect".into(),
            };
            let about = match &st.link {
                Link::Off => "Host a game and give your friends its code, or join one with a friend's code (below).".to_string(),
                Link::Failed(why) => why.clone(),
                _ if st.said.is_empty() => st.line.clone(),
                _ => format!("{}  -  {}", st.line, st.said),
            };
            let label = if st.room.is_empty() { "Online".to_string() } else { format!("Room {}", st.room) };
            v(label, value, about, When::Live)
        }
        HostHere if !ssx3_mods::online::host_here(&s.mod_options) => v(
            "Host a game".into(),
            "Cross".into(),
            if no_room {
                format!("Starts a room with a new code for your friends, through the signalling server {} (nobody forwards a port).", server_text(s))
            } else {
                format!("Starts room {room} through the signalling server {} (nobody forwards a port).", server_text(s))
            },
            When::Live,
        ),
        HostHere => v(
            "Host a game".into(),
            "Cross".into(),
            if no_room {
                "Starts a room on this PC with a new code for your friends (the signalling server runs in the game).".into()
            } else {
                format!("Starts room {room} on this PC (the signalling server runs in the game, port {port}).")
            },
            When::Live,
        ),
        Share => match &st.share {
            Some(code) if code.contains("://") || code.contains('@') && !ssx3_mods::online::host_here(&s.mod_options) => v(
                format!("Code for your friends:  {code}"),
                "Cross: copy".into(),
                "They choose Join a game and type it; it names the signalling server, so nothing else needs setting.".into(),
                When::Live,
            ),
            Some(code) if code.contains('@') => v(
                format!("Code for your friends:  {code}"),
                "Cross: copy".into(),
                format!("They choose Join a game and type it. Over the internet: forward TCP {port_only} on your router to this PC and give your public address after the @."),
                When::Live,
            ),
            Some(code) => v(format!("Code for your friends:  {code}"), "Cross: copy".into(), "No network address found: players on this PC type it.".into(), When::Live),
            None => v("Code for your friends".into(), "-".into(), "Host a game to get one.".into(), When::Fixed("host a game first")),
        },
        Join => v("Join a game".into(), "Cross: type the code".into(), "Type the code your host gives you (XK4P, XK4P@192.168.1.20 or XK4P@wss://…), then Enter (a pad: Start).".into(), When::Live),
        Leave => v("Leave".into(), "Cross".into(), "Leaves the room (a round under way: back to the free ride) and stops this PC's server.".into(), if online { When::Live } else { When::Fixed("not online") }),
        Host => v("Host through the server above".into(), "Cross".into(), format!("Hosts room {room} through the signalling server {} (one run apart, ssx3-signal).", server_text(s)), need_room(When::Live)),
        Server => {
            let (value, about) = match &st.server {
                None => ("off".to_string(), "Runs while hosting on this PC.".to_string()),
                Some(Ok(urls)) if urls.is_empty() => ("running".into(), "No LAN address found: players on this PC only.".into()),
                Some(Ok(urls)) => ("running".into(), format!("Others give: {}  (over the internet: forward the port on your router)", urls.join(", "))),
                Some(Err(e)) => ("not running".into(), e.clone()),
            };
            v("This PC's server".into(), value, about, When::Live)
        }
        Ready => View { on: Some(st.ready), action: false, ..v("Ready".into(), String::new(), "Ready for the host's next round (5).".into(), if in_room { When::Live } else { When::Fixed("in a room only") }) },
        Pick => View { action: false, ..v("Round".into(), st.pick.clone().unwrap_or_else(|| "none".into()), "The host's pick: the races, then the score events (6; Left steps back).".into(), host_only(When::Live)) },
        Circuit => View {
            action: false,
            ..v("Played as".into(), if st.circuit { "World Circuit".into() } else { "Quick Play".into() }, "Quick Play's event, or World Circuit's with its heats and career (8).".into(), host_only(When::Live))
        },
        Start => v(
            "Start".into(),
            "Cross".into(),
            format!("Starts {} for everyone once every player is ready (/).", st.pick.as_deref().unwrap_or("the pick")),
            if st.round { When::Fixed("a round is under way") } else { host_only(When::Live) },
        ),
        Panel => View { on: Some(st.panel), action: false, ..v("Online panel".into(), String::new(), "The players and their round trips, top right (7).".into(), When::Live) },
        Invite => match &st.invite {
            Some(what) => v("Invitation".into(), "Cross yes, Left no".into(), format!("{what}: join it?"), When::Live),
            None => v("Invitation".into(), "none".into(), "When another player enters an event from its free ride, its invitation shows here and on screen.".into(), When::Fixed("no invitation")),
        },
        DropNear => {
            let pick = st.drop_targets.get(st.drop_pick).cloned();
            let w = if !in_room { When::Fixed("in a room only") } else if pick.is_none() { When::Fixed("no one else here") } else { When::Live };
            View { action: true, ..v("Drop near".into(), pick.unwrap_or_else(|| "-".into()), "Puts your rider just behind that player (Left and Right pick, Cross drops; 9 outside the overlay): travels to its place first, as the transport would, if your career has it open. Free ride only.".into(), w) }
        }
        Players => v(
            "Players".into(),
            if in_room { format!("{} here", st.players.len() + 1) } else { "-".into() },
            if st.players.is_empty() { "No one else yet.".into() } else { st.players.join(", ") },
            When::Live,
        ),
    }
}

/// An option's row as the tab shows it: the name, left empty, says whose
/// it is (the save's profile's).
pub fn decorate(row: Row, v: &mut View, st: &OnlineStatus) {
    if row == option_row("name") && v.value.trim().is_empty() && !st.name.is_empty() {
        v.value = format!("{} (default)", st.name);
    }
}

/// What a press on a row does (`step`: −1 Left, +1 Right, 0 Cross): the
/// options it sets (whether the settings changed) and what it asks of the
/// connection. Host a game and Host set `host` and `serve` and switch the
/// mod on in the file (Host a game with no room, or with a code joined
/// from another PC, makes a new code from `entropy`); Join asks for the
/// code to be typed ([`joined`] then connects); Leave switches the mod off
/// there.
pub fn press(row: OnlineRow, step: i32, st: &OnlineStatus, s: &mut Settings, entropy: u64) -> (bool, Option<Ask>) {
    use OnlineRow::*;
    // An action is Cross's alone (Left and Right only step the values).
    let action = matches!(row, HostHere | Host | Join | Leave | Start | Share);
    if row == Invite && st.invite.is_some() && st.online() {
        return (false, Some(Ask::Answer(step == 0)));
    }
    if row == DropNear && view(row, st, s).enabled() {
        return (false, Some(if step == 0 { Ask::Drop } else { Ask::DropPick(step) }));
    }
    if !view(row, st, s).enabled() || action && step != 0 {
        return (false, None);
    }
    let before = (s.mods.clone(), s.mod_options.clone());
    let connect = |s: &mut Settings, host: bool, serve: bool| {
        let _ = s.mod_options.set(Mod::Online, "host", if host { 1.0 } else { 0.0 });
        let _ = s.mod_options.set(Mod::Online, "serve", if serve { 1.0 } else { 0.0 });
        set_mod(s, Mod::Online, true);
        ((s.mods.clone(), s.mod_options.clone()) != before, Some(Ask::Connect))
    };
    match row {
        HostHere => {
            let room = s.mod_options.text(Mod::Online, "room").trim().to_string();
            if room.is_empty() || room.contains('@') {
                let _ = s.mod_options.set_text(Mod::Online, "room", &ssx3_mods::online::new_room_code(entropy));
            }
            // Through the server option's when it names one on another
            // machine (a rented one), else the one in the game.
            let here = ssx3_mods::online::host_here(&s.mod_options);
            connect(s, true, here)
        }
        Host => connect(s, true, false),
        Join => (false, Some(Ask::TypeJoin)),
        Share => (false, Some(Ask::Copy)),
        Leave => (set_mod(s, Mod::Online, false), Some(Ask::Leave)),
        Ready => (false, Some(Ask::Ready)),
        Pick => (false, Some(Ask::Pick(if step < 0 { -1 } else { 1 }))),
        Circuit => (false, Some(Ask::Circuit)),
        Start => (false, Some(Ask::Start)),
        Panel => (false, Some(Ask::Panel)),
        Status | Server | Players | Invite | DropNear => (false, None),
    }
}

/// Join a game's code typed and kept: the room set to it (a code with an
/// address names the host's server too, `ssx3_mods::online::join_code`),
/// not hosting, the mod on, joined. Nothing typed: nothing.
pub fn joined(code: &str, s: &mut Settings) -> (bool, Option<Ask>) {
    let code = code.trim();
    if ssx3_mods::online::join_code(code).0.is_empty() {
        return (false, None);
    }
    let before = (s.mods.clone(), s.mod_options.clone());
    let _ = s.mod_options.set_text(Mod::Online, "room", code);
    let _ = s.mod_options.set(Mod::Online, "host", 0.0);
    let _ = s.mod_options.set(Mod::Online, "serve", 0.0);
    set_mod(s, Mod::Online, true);
    ((s.mods.clone(), s.mod_options.clone()) != before, Some(Ask::Connect))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::overlay::model::{self, Run, Tab};

    fn status(link: Link, hosting: bool) -> OnlineStatus {
        OnlineStatus { link, hosting, room: "duo".into(), ..Default::default() }
    }

    #[test]
    fn the_tab_s_rows_and_sections() {
        let rows = Row::of(Tab::Online);
        assert_eq!(rows[0], Row::Online(OnlineRow::Status));
        assert_eq!(rows[1], Row::Online(OnlineRow::HostHere));
        assert_eq!(rows.len(), 15 + 2 + FIELDS.len());
        // Bumping, a switch in the free ride's section.
        let bump = rows.iter().position(|r| *r == option_row("bumping")).unwrap();
        assert_eq!(rows[bump - 1], Row::Online(OnlineRow::DropNear));
        assert!(model::text_option(rows[bump]).is_none());
        // Every option shown is the online mod's, and the texts are typed.
        let texts = rows.iter().filter(|r| model::text_option(**r).is_some()).count();
        assert_eq!(texts, 8);
        assert_eq!(rows.iter().filter_map(|r| section(*r)).count(), 4);
        assert_eq!(Tab::from_name("online"), Some(Tab::Online));
    }

    #[test]
    fn host_a_game_makes_a_code_and_join_types_one() {
        let mut s = Settings::default();
        let off = status(Link::Off, false);
        // Host a game with no room: a new code, the mod on, hosting here.
        let (changed, ask) = press(OnlineRow::HostHere, 0, &off, &mut s, 7);
        assert!(changed);
        assert_eq!(ask, Some(Ask::Connect));
        assert!(model::mods_on(&s).on(Mod::Online));
        let c = ssx3_mods::online::Config::of(&s.mod_options);
        assert!(c.host && c.serve);
        assert_eq!(c.room, ssx3_mods::online::new_room_code(7));
        // Again: the same room kept.
        press(OnlineRow::HostHere, 0, &off, &mut s, 8);
        assert_eq!(ssx3_mods::online::Config::of(&s.mod_options).room, ssx3_mods::online::new_room_code(7));
        // The code: Cross copies it; none before hosting.
        assert_eq!(press(OnlineRow::Share, 0, &off, &mut s, 0), (false, None));
        let hosting = OnlineStatus { share: Some("XK4P@192.168.1.20".into()), ..status(Link::Connected, true) };
        assert!(view(OnlineRow::Share, &hosting, &s).label.ends_with("XK4P@192.168.1.20"));
        assert_eq!(press(OnlineRow::Share, 0, &hosting, &mut s, 0).1, Some(Ask::Copy));
        // Join a game: the code typed first, then joined through its server.
        assert_eq!(press(OnlineRow::Join, 0, &off, &mut s, 0).1, Some(Ask::TypeJoin));
        assert_eq!(joined("  ", &mut s), (false, None));
        let (_, ask) = joined("xk4p@192.168.1.20", &mut s);
        assert_eq!(ask, Some(Ask::Connect));
        let c = ssx3_mods::online::Config::of(&s.mod_options);
        assert!(!c.host && !c.serve);
        assert_eq!(c.room_url().unwrap(), "ws://192.168.1.20:3536/ssx3-xk4p");
        // Hosting after joining by another PC's code: a code of our own.
        press(OnlineRow::HostHere, 0, &off, &mut s, 9);
        assert_eq!(ssx3_mods::online::Config::of(&s.mod_options).room, ssx3_mods::online::new_room_code(9));
        // The name left empty says whose it is.
        let mut v = model::view(option_row("name"), &s, Run::default());
        decorate(option_row("name"), &mut v, &OnlineStatus { name: "Ann".into(), ..Default::default() });
        assert_eq!(v.value, "Ann (default)");
    }

    #[test]
    fn host_join_and_leave_set_the_options_and_ask() {
        let mut s = Settings::default();
        let off = status(Link::Off, false);
        // No room: nothing to host through a server.
        assert_eq!(press(OnlineRow::Host, 0, &off, &mut s, 0), (false, None));
        s.mod_options.set_text(Mod::Online, "room", "duo").unwrap();
        // Host a game: the mod on, hosting, the server in the game, the room kept.
        let (changed, ask) = press(OnlineRow::HostHere, 0, &off, &mut s, 0);
        assert!(changed);
        assert_eq!(ask, Some(Ask::Connect));
        let c = ssx3_mods::online::Config::of(&s.mod_options);
        assert!(c.host && c.serve);
        assert_eq!(c.room_url().unwrap(), "ws://127.0.0.1:3536/ssx3-duo");
        // Host a game with the server option on another machine: through
        // it, not served here, its address in the code.
        s.mod_options.set_text(Mod::Online, "server", "wss://ssx3.example.net").unwrap();
        press(OnlineRow::HostHere, 0, &off, &mut s, 0);
        let c = ssx3_mods::online::Config::of(&s.mod_options);
        assert!(c.host && !c.serve);
        assert_eq!(c.room_url().unwrap(), "wss://ssx3.example.net/ssx3-duo");
        assert!(view(OnlineRow::HostHere, &off, &s).about.contains("nobody forwards a port"));
        let shared = OnlineStatus { share: Some(c.share_code(None)), ..status(Link::Connected, true) };
        assert!(view(OnlineRow::Share, &shared, &s).label.ends_with("duo@wss://ssx3.example.net"));
        assert!(view(OnlineRow::Share, &shared, &s).about.contains("nothing else needs setting"));
        s.mod_options.set_text(Mod::Online, "server", "").unwrap();
        // Host through the server: not served here.
        let (_, ask) = press(OnlineRow::Host, 0, &off, &mut s, 0);
        assert_eq!(ask, Some(Ask::Connect));
        let c = ssx3_mods::online::Config::of(&s.mod_options);
        assert!(c.host && !c.serve);
        // Leave only while online; the mod off in the file.
        assert_eq!(press(OnlineRow::Leave, 0, &off, &mut s, 0), (false, None));
        let (changed, ask) = press(OnlineRow::Leave, 0, &status(Link::Connected, false), &mut s, 0);
        assert!(changed);
        assert_eq!(ask, Some(Ask::Leave));
        assert!(!model::mods_on(&s).on(Mod::Online));
        // A mod on by the command line stays on.
        s.flag_mods.insert(Mod::Online);
        let (changed, ask) = press(OnlineRow::Leave, 0, &status(Link::Connected, false), &mut s, 0);
        assert_eq!((changed, ask), (false, Some(Ask::Leave)));
    }

    #[test]
    fn the_lobby_s_rows_are_the_room_s_and_the_host_s() {
        let mut s = Settings::default();
        s.mod_options.set_text(Mod::Online, "room", "duo").unwrap();
        for row in [OnlineRow::Ready, OnlineRow::Pick, OnlineRow::Start] {
            assert_eq!(press(row, 0, &status(Link::Off, false), &mut s, 0), (false, None), "{row:?} off line");
        }
        let guest = status(Link::Connected, false);
        assert_eq!(press(OnlineRow::Ready, 0, &guest, &mut s, 0), (false, Some(Ask::Ready)));
        assert_eq!(press(OnlineRow::Pick, 1, &guest, &mut s, 0), (false, None), "the host picks");
        let host = status(Link::Connected, true);
        assert_eq!(press(OnlineRow::Pick, -1, &host, &mut s, 0).1, Some(Ask::Pick(-1)));
        assert_eq!(press(OnlineRow::Pick, 0, &host, &mut s, 0).1, Some(Ask::Pick(1)));
        assert_eq!(press(OnlineRow::Circuit, 0, &host, &mut s, 0).1, Some(Ask::Circuit));
        assert_eq!(press(OnlineRow::Start, 0, &host, &mut s, 0).1, Some(Ask::Start));
        assert_eq!(press(OnlineRow::Start, 1, &host, &mut s, 0).1, None, "Cross alone starts");
        let busy = OnlineStatus { round: true, ..host.clone() };
        assert_eq!(press(OnlineRow::Start, 0, &busy, &mut s, 0).1, None, "a round under way");
        assert_eq!(press(OnlineRow::Panel, 0, &guest, &mut s, 0).1, Some(Ask::Panel));
        // The view: the ready switch, the pick named, the players counted.
        let st = OnlineStatus { ready: true, pick: Some("Snowballs (race)".into()), players: vec!["Bob (40 ms)".into()], ..host };
        assert_eq!(view(OnlineRow::Ready, &st, &s).on, Some(true));
        assert_eq!(view(OnlineRow::Pick, &st, &s).value, "Snowballs (race)");
        assert_eq!(view(OnlineRow::Players, &st, &s).value, "2 here");
        assert_eq!(view(OnlineRow::Status, &st, &s).value, "hosting, 2 here");
        assert!(view(OnlineRow::Host, &st, &s).action);
        // The options' rows step and type as on the mods tab.
        let delay = Row::of(Tab::Online).into_iter().find(|r| model::view(*r, &s, Run::default()).label == "Race input delay").unwrap();
        assert!(model::change(delay, &mut s, Run::default(), 1));
        assert_eq!(ssx3_mods::online::Config::of(&s.mod_options).input_delay, 3);
    }

    #[test]
    fn the_free_ride_rows_drop_and_answer() {
        let mut s = Settings::default();
        s.mod_options.set_text(Mod::Online, "room", "duo").unwrap();
        let alone = status(Link::Connected, false);
        assert_eq!(press(OnlineRow::DropNear, 0, &alone, &mut s, 0), (false, None), "no one to drop near");
        assert_eq!(press(OnlineRow::Invite, 0, &alone, &mut s, 0), (false, None), "no invitation");
        let st = OnlineStatus { drop_targets: vec!["Bob - Peak 1, Snow Jam".into(), "Cid - Peak 2, Ruthless".into()], drop_pick: 1, invite: Some("Bob is starting Snow Jam (race)".into()), ..alone };
        assert_eq!(view(OnlineRow::DropNear, &st, &s).value, "Cid - Peak 2, Ruthless");
        assert_eq!(press(OnlineRow::DropNear, 1, &st, &mut s, 0).1, Some(Ask::DropPick(1)));
        assert_eq!(press(OnlineRow::DropNear, 0, &st, &mut s, 0).1, Some(Ask::Drop));
        assert_eq!(press(OnlineRow::Invite, 0, &st, &mut s, 0).1, Some(Ask::Answer(true)));
        assert_eq!(press(OnlineRow::Invite, -1, &st, &mut s, 0).1, Some(Ask::Answer(false)));
        assert!(press(OnlineRow::DropNear, 0, &OnlineStatus { link: Link::Off, ..st }, &mut s, 0).1.is_none());
    }

    #[test]
    fn the_server_row_lists_the_addresses() {
        let s = Settings::default();
        let st = OnlineStatus { server: Some(Ok(vec!["ws://192.168.1.20:3536".into()])), ..Default::default() };
        assert!(view(OnlineRow::Server, &st, &s).about.contains("ws://192.168.1.20:3536"));
        let st = OnlineStatus { server: Some(Err("can't listen on 0.0.0.0:3536: in use".into())), ..Default::default() };
        assert_eq!(view(OnlineRow::Server, &st, &s).value, "not running");
    }
}
