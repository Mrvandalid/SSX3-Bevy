# Online: riding together over the network

The `online` mod ([mods.md](mods.md); a gameplay mod, in the `gameplay` pack) puts players in a lobby over the network: each rides its own game, sees the others as ghosts on the same course, and the host starts score events for everyone at once, with the results shared. It is not the game's online play (the PS2's lockstep races through EA's servers, [code/network.md](code/network.md)), and not split screen ([code/multiplayer.md](code/multiplayer.md)): a lobby of players each on their own machine, their own save and career.

Design approved 2026-10-16. Built: free ride together (step 1), score events together (step 2), the lobby, races together with rollback (step 3, [below](#races-together)), and World Circuit's events together (step 4, [below](#world-circuit-together)).

## Running it

**1. A signalling server.** The players meet through a [Matchbox](https://github.com/johanhelsing/matchbox) signalling server, which only introduces them (who is in which room, the WebRTC offers); the game then goes directly between the players. One player (or anyone) runs it:

```text
cargo run --release -p ssx3-online --features server --bin ssx3-signal               # 127.0.0.1:3536, this machine only
cargo run --release -p ssx3-online --features server --bin ssx3-signal -- 0.0.0.0:3536   # for players on other machines
```

`ssx3-signal` (`crates/ssx3-online/src/bin/signal.rs`) is Matchbox's own full-mesh signalling (`matchbox_signaling`), the same protocol as `matchbox_server`, which works too (`cargo install matchbox_server`, port 3536).

**2. The players**, each with its own save:

```text
ssx3-game --circuit --event ABC1 --save ann.sav --online-host friday --online-name Ann
ssx3-game --circuit --event ABC1 --save bob.sav --online friday --online-name Bob --online-server ws://192.168.1.20:3536
```

- `--online <room>` joins the room (and switches the mod on); `--online-host <room>` hosts it. Players giving the same room on the same server meet.
- `--online-server <url>`: the signalling server (default `ws://127.0.0.1:3536`).
- `--online-name <name>`: the name in the lobby; without it, the save's profile name, else "Player".
- The same as the mod's options `room`, `server`, `host`, `name` and `stun` in the settings file (`mods = ["online"]` and `[mods.options.online]`, [settings.md](settings.md)); the settings overlay's Mods tab shows them, switches `host` and types the texts (Cross on the row, the PC keyboard; [settings.md](settings.md), *Typing a text*). The mod is read as the game starts: switched on in the overlay, it joins at the next start. `stun` names a STUN server (`stun:host:port`) for players behind NAT; empty (the default) uses none, which is enough on a LAN or one machine, and contacts nothing but the signalling server and the other players.
- Any course works as the lobby's free ride (`--ride 8`, `--event A`, World Circuit's free ride `--circuit --event ABC1` on Happiness…); only players in the same location see each other.

**In the lobby** (the panel at the left, in the settings overlay's look: the room in its accent, the players, the news in amber, the keys muted): **5** ready / not ready; the host's **6** steps through the rounds (the five races, then the score events: slope style, big air, half pipe) and **/** starts the pick once every player is ready. A race is raced together ([below](#races-together)); a score event: Everyone's race switches to the event (Quick Play's, their own rider), the screen before the race holds its Continue until the shared start, each plays its own run with the others as ghosts, the scores go round as the runs end, and the shared results show in the middle of the screen; 12 s after the last score (or 90 s after one's own, for a player who never sends one) everyone is back in the free ride.

The host's **8** switches the pick between Quick Play's and World Circuit's ([below](#world-circuit-together)).

Tools only: `SSX3_ONLINE_KEYS="40:ready,42:pick=ABA1,70:start"` (seconds from the start; `start` is tried each second until it goes; `wc=CRA3` picks an event as World Circuit's, `circuit` switches) plays the lobby's keys; `SSX3_ONLINE_SHOTS=<prefix>` saves `<prefix>-ghost.png` (and `-ghost2` to `-ghost4`, 3 s apart) once a ghost on the snow throwing spray has been within 15 m with its tag on screen for 1 s (or its tag on screen 60 s), `-run.png` 6 s into a round's run (a race together: `-race.png` 30 s in, `-tag.png` once another player's tag has shown for 1 s, `-hidden.png` once one in the picture has been hidden by the world for 0.5 s, `-over.png` 4 s after its end), `-results.png` once the results are complete, then quits. For races: `SSX3_ONLINE_RESULTS=<file>` writes the race's results and the session's costs; `SSX3_ONLINE_NETSIM=<latency ms>,<jitter ms>,<loss %>` makes the race's network worse on purpose (on the sending side: give it to every player); `SSX3_ONLINE_CHECKLOG=<file>` writes every confirmed tick's checksum groups, each racer's place and the pads (diff two machines' files to find where they part); `SSX3_ONLINE_SYNCTEST=<ticks>` runs GGRS's sync test instead of a session (one machine, every tick rolled back that far and stepped again, the checksums compared: what proves the snapshot complete); `SSX3_ONLINE_SPARSE=1` GGRS's sparse saving (see *Costs*); `SSX3_ONLINE_PROFILE=1` logs what the saves, loads and steps cost by part each second (`=compare` also logs a tick that differs stepped again).

## What it is

- **Each player simulates only its own rider.** Nothing of the local race changes: the ghosts are drawn, never collided with, never seen by the AI, the camera, the scripts or the HUD. A ghost is a rider's model (its own character and outfit, `rider::spawn_model` without the race's bank) and board, posed from the network each frame, lit as the local player's view lights it (`render::rider_light::LitAs`), with its name over its head ([below](#on-screen)).
- **A ghost's shadow, trail and spray** ([`online_fx`](../crates/ssx3-game/src/mods/online_fx.rs)) are drawn as the game draws an AI rider's: its shadow cast from its drawn model and board into one of the six shadow squares no racer's shadow takes that frame (past the racers, or a racer's out of view; none left, no ghost shadow) (`render::shadow::ExtraShadow`, the board's up and on-the-ground from the sender), its snow trail laid by `ssx3_fx::trail` (`fx::trail::Trails::more`) and its spray's rings stepped by `ssx3_fx::spray` as an AI rider's (`Spray::new(false)`) each tick, drawn by the racers' passes (`fx::spray::MoreSprites`). What they read of the rider and can't take from its drawn pose comes with each snapshot ([`BoardFx`](../crates/ssx3-online/src/msg.rs): the physics mode, marking, surface, stance, reset, getting up, the press and its hold, the lean and brake, the velocity, ground normal, side, board up, ground hit and height, the trail's four corners, the ground colour, the wake's fan, and the puffs asked for since the last snapshot), lerped between snapshots as the pose is (modes and flags the nearer's; each snapshot's puffs once). The bones (board, head, hips, body) are the ghost's drawn joints. They run on generators of their own, so the racers' effects draw what they drew without ghosts. Unlike an AI rider's: the level of detail is the nearest, the weather at it our view's painter's, a big puff puts no snow on our lens, the outfit's attached emitters aren't drawn, and a lost snapshot loses its puffs.
- **What is sent** (`ssx3_online::msg::Snapshot`, ~25 times a second on an unreliable, unordered channel, under 500 bytes): the drawn model as it is after the frame's pose (root place, rotation and scale, each joint's rotation packed to 7 bytes, the hips' place, the board's place in the root's frame), the velocity, the location, and whether it is drawn (not while a cinematic acts the rider). Sending the drawn pose rather than the animation state (clips, times, blends, the lean, the tricks' layers) keeps the ghost exactly as its owner sees it whatever the animation code does, at a cost the network doesn't mind; the hair and other flapping parts move with the local flap anims.
- **Interpolation** (`ssx3_online::interp`): a ghost is drawn 100 ms behind the newest news, between the two snapshots around that moment; the sender's clock is mapped to ours by the quickest arrival (and creeps after drift). A lost packet widens the gap blended over; a late one is dropped; past the newest the ghost goes on along its velocity for at most 150 ms, then holds; after 2 s without news it is hidden.
- **The lobby** (`ssx3_online::lobby`, plain state, unit-tested without a network): hellos (name, rider, outfit, data hash, host flag), status (ready, location, activity), the host's pick and start, pings for the clock (and every 2 s to every other player, answered by anyone: each `Peer::rtt`, smoothed, for the online panel; only the host's answers set the clock), scores. The host is the player who asked to host (two: the smaller peer id). Messages that matter go on a reliable channel; a peer's status is repeated every 2 s.
- **The checks.** Every packet starts with the magic `S3` and the protocol's version ([`PROTOCOL`](../crates/ssx3-online/src/msg.rs), 4 since the statuses carry the open events and the starts and scores World Circuit's heats; 3 since the snapshots carry `BoardFx`); a peer on another version is refused ("a player runs another version of the online protocol (2; this build speaks 3): refused"), and so is one whose game data differs (the hash of the executable, the anims, the world and its index, and `INPUT.MAP`, `ssx3_online::KEY_FILES`: "Bob has other game data … refused"). A refused peer is listed with the reason and nothing of it is drawn or counted.
- **Join and leave mid-ride:** a peer met gets our hello and status at once; its ghost appears with its first snapshot in our location; one gone (its connection closed, or its goodbye) is taken down, and a round under way stops waiting for its score.
- **The synchronized start.** The host's start says the moment in the host's clock, 15 s ahead (time for every player to load the event); each player's pings to the host (the quickest round trip's offset) put it on its own clock. Each race loads, then its screen before the race holds (the seam in `ui/hud.rs`'s tick: [`StartGate`](../crates/ssx3-game/src/mods/online.rs)) until that moment, and presses Continue, so the countdowns start together: on one machine 2 ms apart in the tests (each about 50 ms after the moment, the next tick at the screen's).
- **The results.** A player's score is its rider's as the run ends (the trick event's result for it, else the run's trick score), sent to all; the round's results are complete when every player who was in the room as it started has sent one or left.

### On screen

- **Name tags** ([`online_view`](../crates/ssx3-game/src/mods/online_view.rs)) over the other players' riders: each ghost's, and in a race together each other player's racer's (never an AI's, never yours), the ghosts' in the overlay's blue, the racers' in its amber. Placed over the head joint through the race camera, centred, sized by distance (20 px within 12 m, down to 11 px), not shown past 220 m. **The world hides them:** a ray from the camera's eye to the head through the race's collision world (its solid triangles, stopping 80 cm short of the head) that meets anything hides the tag, which fades out (and back in) over about an eighth of a second; a hidden model (a cinematic, another course) has none.
- **The online panel** (bottom right; **7** shows and hides it): who is connected; in the free ride each player's round trip (the lobby's pings) and whether it is on another course; in a race together each slot's player with its round trip as the session measures it, and the rollbacks a second (and the deepest) in its title.
- The panels and the tags are in the settings overlay's look (`ui::overlay::style`: its colours, its edge, sizes by the window's smaller side). The HUD's fonts are bitmaps the HUD draws itself, which `bevy_ui` can't take, so they use Bevy's font, as the overlay does.

### The career

A Quick Play round (World Circuit's: [below](#world-circuit-together)) is the player's own Quick Play run of that event, set up as Quick Play sets it up (its own AI riders and drawn scores, its own rider and outfit). **Its result goes into the player's career exactly as a solo Quick Play run's would** — the game's own code records it, nothing is added or skipped for being online — and it reaches the card only when the player saves, as always. No option changes this: an online run that counted for less (or more) than the same solo run would be a second rule to keep, and the other players' scores never touch anyone's save. The free ride counts as the course it is (World Circuit's free ride pays its trick money as the game does).

## Where the code is

| Part | Where |
|---|---|
| Messages, encoding, version | `crates/ssx3-online/src/msg.rs`, `wire.rs` |
| Interpolation | `crates/ssx3-online/src/interp.rs` |
| The lobby's state machine | `crates/ssx3-online/src/lobby.rs` |
| The data's hash | `crates/ssx3-online/src/lib.rs`, `data_hash`, `KEY_FILES` |
| The signalling server | `crates/ssx3-online/src/bin/signal.rs` (feature `server`) |
| The mod's options | `crates/ssx3-mods/src/online.rs` |
| The socket, ghosts, lobby panel, rounds | `crates/ssx3-game/src/mods/online.rs` |
| The ghosts' shadow, trail and spray | `crates/ssx3-game/src/mods/online_fx.rs`; seams `render/shadow.rs` (`ExtraShadow`), `fx/trail.rs` (`Trails::more`, `racer_input`), `fx/spray.rs` (`MoreSprites`) |
| Name tags, the online panel | `crates/ssx3-game/src/mods/online_view.rs` |
| Seams | `ui/hud.rs`, `tick` (`StartGate`); `render/rider_light.rs`, `light_riders` (`LitAs`); `main.rs`, the `--online…` flags. Races: `world/stream.rs` (`race_ticks`, `state_steps`, `tick`: `NetGate`); `ride.rs` (`step`: `NetTick`; `Ride::you`); `ui/hud.rs` (`pause`, `tick`, `race_posts`: `StartGate::race`); `nis.rs` (`actors_tick`: `NetTick`); `audio/mod.rs` (`Audio`: `Resim`); `world/mod.rs` (the load: `Seats`); `save.rs` (`Career::set_aside`) — every one a resource that exists only in a race together |

With the mod off nothing of this runs: the systems need the `Online` resource, made only with the mod on and a room given; the HUD's seam reads a resource that isn't there, the lighting's a component nothing has. Without a room the mod says so in the log and stays off-line.

## Races together

The host's races (Snow Jam, Metro-City, Ruthless Ridge, Intimidator, Gravitude) are raced together: up to six players in one race, the rest of the six slots the game's AI riders as in Quick Play, every machine stepping the whole race (every rider, contact and knock, the AI, the scripts, the random numbers, the places, the finish, the results) from every player's pad. [GGRS](https://github.com/gschup/ggrs) keeps the machines together: input delay, prediction, rollback, a checksum compared every second. Not the game's own online race (two consoles in lockstep, [code/network.md](code/network.md)), though it keeps its rules: the host's slot is 0 on every machine and the others follow; a pad is synced as the controller made it, not the drawn state.

### Running a race

As in [Running it](#running-it), every player with `--auto` or not (the autopilot is a pad source like any). The host's **6** to a race (`Snow Jam (race)`), **/** once everyone is ready. The options `input_delay` (0–4 ticks, default 2) and `rollback` (the most ticks predicted ahead, 0–12, default 8; 0 is lockstep) are the host's: they go to everyone with the start.

```text
ssx3-signal 127.0.0.1:3577
SSX3_ONLINE_KEYS="4:pick=ARA1,6:start" ssx3-game --ride 8 --auto --no-settings --no-pad --save ann.sav --rider zoe --window-size 640x480 --online-host duo --online-server ws://127.0.0.1:3577 --online-name Ann
SSX3_ONLINE_KEYS="4:ready"             ssx3-game --ride 8 --auto --no-settings --no-pad --save bob.sav --rider mac --window-size 640x480 --online duo     --online-server ws://127.0.0.1:3577 --online-name Bob
```

What a player sees: the lobby's panel says the slot, the ping and the rollbacks so far; the race loads, waits for every machine (the streaming settled, the host's moment, GGRS's handshake), then runs from its first tick: the intro, the screen before the race (its Continue pressed on every machine alike), the countdown, the race. Everything drawn and heard follows your own rider (below).

**Following your own rider.** Each machine shows the race from its own player's slot (`Ride::you`, `Ride::yours`, `Ride::locals`; with the mod off, or outside a race together, slot 0 as before): the camera; the HUD's place, time and speed (`ui/hud.rs`, `race_now`), the trick messages, meter, boost and Uber letters (`feed_player`, with your character's money), the progress bar's middle marker and the others' sides (`ssx3_hud::Hud::you`), the session overlay's map position; your boost, trick, takeoff, wall, recovery, first-place and knock sounds, played flat as the player's (`audio/ride_sound.rs`); your board's loops as the player's (`BoardSounds::start`'s human); the grunts' player bank and cut; the speech's focus (the announcer and the DJ on your place, your finish), the music's intensity, the crowd's cues and anticipation, the world's ambience and zone loop by your location; your spray as the player's (`fx/spray.rs`). The other players' riders are heard as the game hears the AI's: placed on our camera's listener, with the AI's loops and landings (`Listeners::local`), and the audio frame paces as for one view. What the race's flow reads stays slot 0's on every machine (the race's end, a DNF, the results, the career's records, which `StartGate::slot` routes), as it must for every machine to step the same flow. Once every human player is past the line (the game's rule) the results are the game's own, the same on every machine (read once the tick they were seen at is confirmed, seen again after each rollback: a correction can move the finish later, and results taken on a predicted tick were one machine's alone, the unfinished riders' projected times a few ticks apart), and the lobby's results panel lists the players' times; 12 s later everyone is back in the free ride.

### What is shared, and how

- **The set-up** ([`RaceSpec`](../crates/ssx3-online/src/msg.rs), with the host's start): the game's random numbers as the load begins (each machine seeds the race's generator from them, `race_rng_seed`, so Quick Play's AI seats, its riders and every draw after agree), the seats (each slot's peer: the host 0, the others by peer id), the input delay and the rollback. Each machine loads the event as Quick Play's race for slot 0's rider (whose character the seating draws by), no rules, the players in the first slots ([`Seats`](../crates/ssx3-game/src/mods/online_race.rs), read by `crate::world`'s load), each rider in its own player's outfit. Its career is set aside while the race loads (`Career::set_aside`): the AI's skills, the riders' stats and starts and the rivalries are a new career's on every machine. Players with other gameplay mods can't race together (the hello's `sim` hash, checked as the host starts).
- **The pads** ([`NetPad`](../crates/ssx3-online/src/netpad.rs)): the controls the player's controller made for the tick (the keys and pad as `crate::ride` reads them, the boost's edge, the reset button, or the autopilot's), every analogue value as its bits, ~50 bytes, GGRS sending the changes. Each machine packs each player's pad words from them by the rider's state as the tick finds it (`player_make_input`), as the game's own online race syncs the pad. While the flow holds the riders (before the countdown) a machine sends no pad at all, so nothing there is predicted wrong.
- **The ticks.** From the race's first tick every tick is the session's: [`NetGate`](../crates/ssx3-game/src/mods/online_race.rs) holds the race's tick systems (`world::stream::race_ticks`) until GGRS steps one, whatever each machine's own streaming. The flow takes no button of this machine's (no pause, no NIS skip). The locations the race knows are those loaded as it started (the streaming settled first, by the race camera's eye on the grid); what each machine's own view streams after that changes only what it draws. A cinematic's actors take their place for their hips and root (a machine's drawn model can't steer the race).

### The rollback

Each tick [`tick`](../crates/ssx3-game/src/mods/online_race.rs) (in `FixedPreUpdate`, before the race's own systems) gives GGRS this machine's pad and serves its requests ([`RaceSession`](../crates/ssx3-online/src/session.rs)):

- **Save**: the [`Saved`](../crates/ssx3-game/src/mods/online_race.rs) snapshot, clones of plain structs: the race (`ssx3_race::race::Race`), what it changed in the collision world (`Dynamics`), the scripts (`Scripts::saved`), the ride's state around the step (the camera, the triggers, `prev`, the last events, the transition, the cinematic engine and its actors), the HUD (`GameHud::rollback_save`: the flow with its overlays and records, the HUD's own state, the tick's latches), the game's replay (its frames shared, `Arc`), the career's run statistics. What is left out: the collision world itself and the scripts' tables (the race never changes them), the course (shared, `Arc`), the sounds, the music, the effects, the drawn riders. Of the collision world only what the race has touched is copied: the flags and trees of the instances it has hidden or posed so far (`collide::Journal`, which keeps each as built), the rails a script moves or attached (`RailsSaved`). The snapshot is boxed and freed on a thread of its own (`Graveyard`), as is the state a load replaces: freeing the scripts' and the HUD's many small allocations cost the tick as much as making them.
- **Load**: the snapshot put back.
- **Step again** (a rollback's ticks): the race's tick systems alone, in their order, in the [`OnlineResim`](../crates/ssx3-game/src/mods/online_race.rs) schedule (single-threaded: a chain of a few systems gains nothing from the task pool), with [`Resim`] up: no sound starts (`crate::audio::Audio` returns none), no music or effect step runs. What the race asks of the sound comes from the sounds' clock, not from the audio heard ([code/sound.md](code/sound.md), *The sounds' clock*): a cinematic's cue voice plays for its sound's length (from its bank's header) on the race's ticks, its start counted in a tick stepped again as in a first step (`Nis::cue_clock`, in the snapshot with the cinematic engine); speech channel 0, which each machine's speech fills for its own player, is taken as free by the cue list's command 0x10 (which no cinematic on the disc holds). The sounds and effects of a corrected tick played as first predicted and none plays twice; one a correction adds is lost (GGRS's usual trade). The camera and the HUD come back with the snapshot and step again with the race, so they show the corrected race from the next frame.
- **The new tick**: left to the race's own systems in `FixedUpdate`, which read the pads from [`NetTick`] (`crate::ride`'s step). A machine past its prediction window, or slowed for the others (GGRS's wait recommendation), steps nothing that tick.

**Determinism.** The race steps from its pads and its random numbers alone; the maths is the PS2's FPU emulated bit-exactly, so machines agree. `ssx3-race`'s `tests/retail_online.rs` checks it on Snow Jam with two human players and four AI riders: two races from the same pads agree in every checksum group on every one of the race's ~12,750 ticks; a snapshot put back is the state taken; a race rolled back (the remote pads 1–8 ticks late, the last one predicted, 5,800 rollbacks) ends identical to the straight one. `SSX3_ONLINE_CHAIN=<file>` writes the per-tick checksums: a debug build (the simulation's crates at the workspace's `opt-level` 3, with debug assertions) and a release build write the same 12,752 lines. In the game, GGRS's sync test rolls every tick of a whole Snow Jam race back 7 ticks with no checksum mismatch. Whatever the race's tick changes runs only on a tick the session steps, and in a tick stepped again too: the cinematics' poll of their loads (`crate::nis::load_sound_banks`, `Nis::poll_loads`, which a cinematic's entry waits on) ran in every fixed tick, held or not, and not at all in a tick stepped again, so the intro's start could move by a tick between a first step and a step again, or between machines (the sync test at 7 ticks failed at tick 6; sparse saving's races parted at the intro's end); it now runs as the race's other systems do (`crate::world::stream::every_tick`, and first in `OnlineResim`). `SSX3_ONLINE_PROFILE=compare` logs the first tick whose state, stepped again, differs from its first step (the check log's line, both ways).

**The desync check** ([`ssx3_race::checksum`](../crates/ssx3-race/src/checksum.rs)): eight groups (the race's scalars and random numbers, the boards, the anims, the tricks, the AI, the places, the scripts, the game's flow), each a 64-bit FNV-1a hash of its fields as `Debug` writes them, packed into the 16-bit lanes of GGRS's `u128` checksum and compared every 60 ticks. On a mismatch the first group that differs is named in the log and on the panel ("the race went out of step with another player at tick 840 (boards): ended"), the session stops, the race freezes and the round ends: everyone back to the free ride 6 s later.

**Leaving.** A player whose packets stop (GGRS's 4 s timeout) is gone: from the tick GGRS marks it disconnected, on every machine alike, its rider is the game's AI's (a controller for its slot, the default skill, its path taken where it is), and the race ends as the game ends it, when every human player left is past the line. (Removing the rider as the game handles a quit would change the riders' count and every slot after it; handing it over keeps the race as it was.)

### Costs

Measured (release, this machine with other builds running, Snow Jam, two players and four AI riders): two instances racing a whole race over `SSX3_ONLINE_NETSIM` (each machine's figures; "before" is the build before the rollback was made cheap, run the same way the same day). `SSX3_ONLINE_PROFILE=1` logs the parts each second; the session's report (and `SSX3_ONLINE_RESULTS`) the totals, the slowest rollback and the mean rollback by depth.

| | before | now |
|---|---|---|
| A snapshot (GGRS's save, as the session times it) | 0.78–0.92 ms | 0.14–0.17 ms |
| its parts: the HUD / the scripts / the race / the collision world / the ride / the replay | | 0.06–0.08 / 0.03–0.04 / 0.013–0.02 / 0.012–0.016 / 0.010–0.012 / 0.004 ms |
| A load | 1.5–2 ms | 0.19–0.20 ms (the HUD 0.10, the scripts 0.05, the race 0.03, the collision world 0.02) |
| A tick stepped again, the step alone (`OnlineResim`) | | 0.70–0.80 ms |
| A tick stepped again, with its save and its share of the load (the session's "a tick again") | 1.77–2.14 ms | 0.84–1.03 ms |
| A new tick (the race's `FixedUpdate` systems, its sounds and music with them) | | 0.97–1.05 ms |
| A rollback of 7 ticks (mean, 120 ms ± 20, 5 % lost: 1,070–1,460 of them a race) | 12.0–12.3 ms | 5.8–5.9 ms |
| A rollback of 4 ticks (mean, 50 ms ± 20, 5 % lost) | 7.3–7.8 ms | 3.7 ms |
| The busiest frame of a race (all the session's work in it) | 21–36 ms | 7.6–18 ms (the worst outliers both machines' threads and the builds sharing this CPU) |
| A whole race (~13,000 ticks) over 50 ms ± 20, 5 % lost, both ways: rollbacks / ticks again / deepest | 3,200–3,700 / 9,100–9,400 / 6–7 | 3,300–4,000 / 9,000–10,200 / 5–7 (14–18 rollbacks a second, 2–3 ticks each) |
| `ssx3-race`'s test (`rollback_costs`: the whole world, 49 locations' scripts): a save / a load | 0.37 / 0.34–0.36 ms (the collision world 0.18 / 0.14, the scripts 0.13 / 0.13, the race 0.02 / 0.02) | 0.13–0.14 / 0.13–0.14 ms (the collision world 0.005 / 0.007, the race 0.003 / 0.003, the scripts the rest) |
| `ssx3-race`'s test: a tick plain / stepped again / with its save | | 0.44–0.58 / 0.44–0.57 / 0.57–0.70 ms |

So a frame with a 7-tick rollback takes about 7 ms of the race's work (the rollback 5.8 ms, the new tick 1 ms, its save 0.15 ms), against about 14 ms before.

**Why a tick stepped again cost 14 times a tick.** The 0.24 ms tick was `ssx3-race`'s (the riders and the scripts); the game's tick is about 1 ms (the HUD's flow, the cinematics' engine, the replay's recording, the sounds), and a tick stepped again was its step (0.7–0.8 ms) with a snapshot (0.8–0.9 ms) and a share of a load (about 2 ms). A snapshot copied what never changes: the flags of all the collision world's 613,000 hull triangles and the placings of its 9,900 sphere trees (both strided over big structs), the rails' vector of `Arc`s (an atomic count each), the course's line, AI paths and pieces. A load copied the same back, and both freed what they replaced on the tick's thread. No cache is lost in a load: the riders' near sets and patch caches are in their boards and come back with them, and a tick after a load costs what it did the first time (a first look said otherwise: the scripts' activation query, every 20 ticks a location, fell on the tick after each snapshot taken). Bevy's part was the multi-threaded executor on a schedule run up to eight times a frame.

**What was done.** The collision world keeps a journal of what the race changes (`collide::Journal`: each triangle range and tree as built, first time touched), and a snapshot copies only those (`Dynamics`); the rails only the moved and attached ones (`rail::RailsSaved`); the course is shared (`Race::course` an `Arc`); snapshots and what a load replaces are freed on another thread (`Graveyard`); `OnlineResim` is single-threaded. The snapshot is now mostly the HUD's overlays and the scripts (their tables copied as the game's own save copies them, `Value::saved_table`). A ring of snapshots reused in place wasn't made: GGRS owns its cells' states, and a derived `clone_from` doesn't reuse a struct's buffers, so it would save little over freeing elsewhere.

**Sparse saving** (`SSX3_ONLINE_SPARSE=1`) no longer parts machines (its intro was the cinematics' poll above): a race over 50 ms ± 20, 5 % lost ended the same on both. It costs more: it saved 4,200–4,900 times instead of 17,000–21,000, but rolls back to the last confirmed tick (8 deep), so it stepped 21,000–24,500 ticks again instead of 7,000–12,000: 1.4–1.7 ms of the session's work a tick against 0.9–1.2 ms, its busiest frames 17–28 ms. GGRS saves every tick (sparse saving off).

### Limits

- Only the races (Quick Play's set-up or a World Circuit heat's, every player's own rider); the score events aren't raced together (a score event is still each player's own run with ghosts).
- The results are recorded in each player's career as its own run would be (the run's records and statistics, profile 0's for this machine's player); the other players' runs go in as the second profile's, as Multiplayer's do.

- The board's drawn outfit is a new career's (the riders wear their own).
- The streaming's arrival and start views (`ui/hud.rs`, `in_place`) are the flow's, at slot 0's place; the camera's own view streams the rest.
- Racing together needs every machine to finish loading and its streaming to settle; a slow machine holds the others (GGRS's prediction window, then a wait).
- No reconnect; no spectators; the pause menu is off in a race together.

## World Circuit together

The host's pick can be World Circuit's (**8** in the lobby, `wc=<code>` in the script): the five races in their heats, raced together, and the score events as World Circuit's. Each player stays on its own career; online changes only who the other riders are.

### Who joins

- **Each player's own career decides.** Every status carries the events its career has open in World Circuit (`Career::open_events`: the transport map's peaks, `player_peak_locked`, the record's `+0x278` bits 12 and 13; the first peak's events always, a later peak's once the career has opened it). Only those players join; the others are told why ("Ruthless Ridge (race) in World Circuit: peak 2 isn't open in this career yet (the `unlocks` mod opens it): watching"), the host's panel lists them, and they aren't waited for (their ready doesn't count).
- **Those left out watch**: their free ride goes on, and the racers' riders are drawn there as ghosts (in a race together each racer also sends its own rider's snapshot, `Ride::you`'s) when they are on the same course. The round's results come to them too.
- **Or switch on the `unlocks` mod** on their side (its *Peaks*, in the front end, as the mod grants): their career then has the event open, and they join. `unlocks` no longer counts as a gameplay mod for racing together (the hello's `sim` hash leaves it out): it changes the career, which a race together sets aside as it loads, never a tick.
- The host races only if its own career has the event open; it runs the event either way.

### The races: heats in sequence

As the game runs a World Circuit race (`gmhandler_heats_setup`, `ssx3_race::event::RaceEvent`): the qualifier, the semi-final, the final, six riders each, the first three of a heat going through. Each heat is its own race together (its own round, its own session, its own random numbers): the players in the first slots, the game's AI riders the rest.

- **The room's handler** ([`RoomEvent`](../crates/ssx3-online/src/circuit.rs), kept by the host) seats the heats as the game seats a solo player's: `gmhandler_seat_shuffle` from the race's generator for the first heat's slot 0 player (its character, override, the event's rival); after a heat, the first three by the heat's order go through, players and AI riders alike (`take_leaders`); the next heat seats the players through, then the AI riders as the game seats the heat after the player's (the semi-final: the qualifier's AI leaders, then its own three; the final: the event's rival, the semi-final's AI leaders, then its own two), six in all. With one player it seats exactly the game's heats (tested). The host sends each heat's AI riders in the start ([`HeatSpec`](../crates/ssx3-online/src/msg.rs)); every machine loads the heat as World Circuit's (the set-up's mode 0, `Heats::at_heat`) with those riders.
- **Qualifying: the game's rule, per player.** A player in the first three goes on; one who isn't is **out of the event** (as a solo player who fails a heat and leaves for the map: no retry together, since the others have gone on) and watches the rest from its free ride. With no player through, or after the final, the event is over. The host starts the next heat 12 s after a heat's results are in (15 s to load, as any round); a player through waits for it (45 s at most) on the results.
- **The AI's difficulty: the host's career's** race difficulty for its rider (`Career::race_difficulty`, `newplayer_difficulty(1)`), sent with each heat and set on every machine before the first tick (`set_ai_skill`, as `ai_init`); none (a new career's) without a profile. One race needs one difficulty; the host's is the room's.
- **The heat's flow on screen** is World Circuit's (the heat's name, the countdown, the HUD), the results the race's; after them the lobby's results panel names the heat, your place in it and what comes next.
- **The same on every machine.** World Circuit's set-up reads two things each machine has its own of, which a race together takes from the race instead: the cinematics' draws (World Circuit's intros are chosen by `rand_clock`, each machine's own; in a race together the NIS calls draw from a generator seeded each tick by the race's random numbers and tick, `ui/hud.rs`), and the collectables the career has found (the scripts' `native 38`: a new career's in a race together, `world/mod.rs`; a find doesn't refresh them from the career, `ui/hud.rs`). Without these the two machines parted at the intro's end (tick ~275).

### The career: exactly a solo run's

Each player's result goes into its **own** career as the game records a solo run's, from the **confirmed** race (not a predicted tick):

- **Each heat** ([`record_heat`](../crates/ssx3-game/src/mods/online.rs)): the player's own handler ([`MyHeats`](../crates/ssx3-online/src/circuit.rs), the game's `RaceEvent` in World Circuit's mode) takes the heat's six times with the player's own first (its slot's and slot 0's swapped) as `race_results` does: through or not, the race difficulty's drift (up for a win by the heat's margin over the second slot, down for a failed qualifier, a fifth or sixth in the semi-final, last in the final); and once the final is run, the event's place and time go to `Career::heat_done` → `event_finished`: the medal (platinum against the target), the prize, the rewards and unlocks that follow, as a solo final's. A unit test races the same placings both ways (solo through the HUD's path, together from slot 2) and gets byte-identical careers.
- **Each finish**: the run's bests and the event's best (`submit_bests`), the run's statistics, the records, as the HUD makes them for the player's own slot (`Ride::you`); the trick money and collectables of the player's own rider only. In a race together the career's writes are made on a tick as first stepped, not again on a rollback's.
- What the race together doesn't record: the rivalries' aggression messages (the race's rivalries are a new career's, the career being set aside as it loads).
- It reaches the card when the player saves, as always (or with the `autosave` mod).

### The score events in World Circuit

Slope style, big air and half pipe stay each player's own run (ghosts of the others), now set up as World Circuit's (`--circuit`'s: the event's heats, its AI's drawn scores, its medal and prize recorded by the game's own code, untouched). The player's score goes to the room once its event is decided (the final run) or as it fails to go through a heat (sent as a DNF: out); the shared results follow. Players without the event open watch, as for a race.

### What isn't the game's

- The game is one player's World Circuit; a heat of several players is the port's. The rules above (the first three through, players and AI alike; a player who fails is out rather than retrying; the host's difficulty and seats) are the nearest the game's own rules allow, and each career sees its own result exactly as the game would record that placing.
- The final's podium cinematic doesn't play (the handler's results aren't taken inside the race together; the finish cast reads them), and the heat's own result screen is the race's (the HUD's heats screens read the same handler).

### Running it

```text
SSX3_ONLINE_KEYS="6:wc=CRA3,8:start" ssx3-game --ride 8 --auto --save ann.sav --rider zoe --online-host duo --online-name Ann
SSX3_ONLINE_KEYS="5:ready"           ssx3-game --ride 8 --auto --save bob.sav --rider mac --online duo      --online-name Bob
```

Tested 2026-10-17 on one machine (Ruthless Ridge, peak 2): with Bob's new career the event shut, Bob watched ("peak 2 isn't open in this career yet") and Ann raced the qualifier alone with five AI riders, came second, her career recording the heat; with both careers opened (the `unlocks` mod's *Peaks* written to each card), both raced the qualifier together (no desync, the checksums equal on all ~4,000 compared ticks), Bob won it, Ann (sixth) was out and watched, Bob raced the semi-final with five AI riders, came fourth and was out: the event over, each card written with its heats' records and money. The final's medal and prize are covered by the unit test (`a_heat_together_records_as_a_solo_one`).

## Where the code is (races)

| Part | Where |
|---|---|
| The pads | `crates/ssx3-online/src/netpad.rs` |
| The session (GGRS), its costs, its socket | `crates/ssx3-online/src/session.rs` |
| A bad network on purpose | `crates/ssx3-online/src/netsim.rs` |
| The checksum's groups | `crates/ssx3-race/src/checksum.rs` |
| The race's set-up, the lobby's start | `crates/ssx3-online/src/lobby.rs` (`start_race`, `race_event`), `msg.rs` (`Message::Race`, `RaceSpec`) |
| The game's side: the snapshot, the ticks, leaving, the desync | `crates/ssx3-game/src/mods/online_race.rs` |
| The collision world's part of a snapshot | `crates/ssx3-rider/src/collide.rs` (`Dynamics`, `Journal`), `rail.rs` (`RailsSaved`) |
| World Circuit together: the heats, the room's and each player's handlers | `crates/ssx3-online/src/circuit.rs`; `lobby.rs` (`start_heat`, `race_entrants`, `joining`, `left_out`, `set_open`); the game's side `mods/online.rs` (`start_circuit`, `next_heat`, `record_heat`, `watch_reason`); seams `world/mod.rs` (`Seats::circuit`, `Heats::at_heat`), `ui/hud.rs` (`Ride::you` for the career's writes, `Resim`, the cinematics' draws, the collectables)
| The determinism tests, the rollback's costs | `crates/ssx3-race/tests/retail_online.rs` (`rollback_costs`); `ssx3-online`'s `session` tests (two sessions over a bad network in memory, the sync test) |
