# Online: riding together over the network

The `online` mod ([mods.md](mods.md); a gameplay mod, in the `gameplay` pack) puts players in a lobby over the network: each rides its own game, sees the others as ghosts on the same course, and the host starts score events for everyone at once, with the results shared. It is not the game's online play (the PS2's lockstep races through EA's servers, [code/network.md](code/network.md)), and not split screen ([code/multiplayer.md](code/multiplayer.md)): a lobby of players each on their own machine, their own save and career.

Design approved 2026-10-16. Built: free ride together (step 1), score events together (step 2), the lobby, and races together with rollback (step 3, [below](#races-together)).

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
- The same as the mod's options `room`, `server`, `host`, `name` and `stun` in the settings file (`mods = ["online"]` and `[mods.options.online]`, [settings.md](settings.md)); the settings overlay's Mods tab shows them (and switches `host`), the texts set in the file. The mod is read as the game starts: switched on in the overlay, it joins at the next start. `stun` names a STUN server (`stun:host:port`) for players behind NAT; empty (the default) uses none, which is enough on a LAN or one machine, and contacts nothing but the signalling server and the other players.
- Any course works as the lobby's free ride (`--ride 8`, `--event A`, World Circuit's free ride `--circuit --event ABC1` on Happiness…); only players in the same location see each other.

**In the lobby** (the panel at the left): **5** ready / not ready; the host's **6** steps through the rounds (the five races, then the score events: slope style, big air, half pipe) and **/** starts the pick once every player is ready. A race is raced together ([below](#races-together)); a score event: Everyone's race switches to the event (Quick Play's, their own rider), the screen before the race holds its Continue until the shared start, each plays its own run with the others as ghosts, the scores go round as the runs end, and the shared results show in the middle of the screen; 12 s after the last score (or 90 s after one's own, for a player who never sends one) everyone is back in the free ride.

Tools only: `SSX3_ONLINE_KEYS="40:ready,42:pick=ABA1,70:start"` (seconds from the start; `start` is tried each second until it goes) plays the lobby's keys; `SSX3_ONLINE_SHOTS=<prefix>` saves `<prefix>-ghost.png` once a ghost's name tag has been on screen for 5 s, `-run.png` 6 s into a round's run (a race together: `-race.png` 30 s in, `-over.png` 4 s after its end), `-results.png` once the results are complete, then quits. For races: `SSX3_ONLINE_RESULTS=<file>` writes the race's results and the session's costs; `SSX3_ONLINE_NETSIM=<latency ms>,<jitter ms>,<loss %>` makes the race's network worse on purpose (on the sending side: give it to every player); `SSX3_ONLINE_CHECKLOG=<file>` writes every confirmed tick's checksum groups, each racer's place and the pads (diff two machines' files to find where they part); `SSX3_ONLINE_SYNCTEST=<ticks>` runs GGRS's sync test instead of a session (one machine, every tick rolled back that far and stepped again, the checksums compared: what proves the snapshot complete); `SSX3_ONLINE_SPARSE=1` GGRS's sparse saving (see *Costs*).

## What it is

- **Each player simulates only its own rider.** Nothing of the local race changes: the ghosts are drawn, never collided with, never seen by the AI, the camera, the scripts or the HUD. A ghost is a rider's model (its own character and outfit, `rider::spawn_model` without the race's bank) and board, posed from the network each frame, lit as the local player's view lights it (`render::rider_light::LitAs`), with its name over its head. No shadow, spray or trail of its own.
- **What is sent** (`ssx3_online::msg::Snapshot`, ~25 times a second on an unreliable, unordered channel, under 500 bytes): the drawn model as it is after the frame's pose (root place, rotation and scale, each joint's rotation packed to 7 bytes, the hips' place, the board's place in the root's frame), the velocity, the location, and whether it is drawn (not while a cinematic acts the rider). Sending the drawn pose rather than the animation state (clips, times, blends, the lean, the tricks' layers) keeps the ghost exactly as its owner sees it whatever the animation code does, at a cost the network doesn't mind; the hair and other flapping parts move with the local flap anims.
- **Interpolation** (`ssx3_online::interp`): a ghost is drawn 100 ms behind the newest news, between the two snapshots around that moment; the sender's clock is mapped to ours by the quickest arrival (and creeps after drift). A lost packet widens the gap blended over; a late one is dropped; past the newest the ghost goes on along its velocity for at most 150 ms, then holds; after 2 s without news it is hidden.
- **The lobby** (`ssx3_online::lobby`, plain state, unit-tested without a network): hellos (name, rider, outfit, data hash, host flag), status (ready, location, activity), the host's pick and start, pings for the clock, scores. The host is the player who asked to host (two: the smaller peer id). Messages that matter go on a reliable channel; a peer's status is repeated every 2 s.
- **The checks.** Every packet starts with the magic `S3` and the protocol's version ([`PROTOCOL`](../crates/ssx3-online/src/msg.rs)); a peer on another version is refused ("a player runs another version of the online protocol (2; this build speaks 1): refused"), and so is one whose game data differs (the hash of the executable, the anims, the world and its index, and `INPUT.MAP`, `ssx3_online::KEY_FILES`: "Bob has other game data … refused"). A refused peer is listed with the reason and nothing of it is drawn or counted.
- **Join and leave mid-ride:** a peer met gets our hello and status at once; its ghost appears with its first snapshot in our location; one gone (its connection closed, or its goodbye) is taken down, and a round under way stops waiting for its score.
- **The synchronized start.** The host's start says the moment in the host's clock, 15 s ahead (time for every player to load the event); each player's pings to the host (the quickest round trip's offset) put it on its own clock. Each race loads, then its screen before the race holds (the seam in `ui/hud.rs`'s tick: [`StartGate`](../crates/ssx3-game/src/mods/online.rs)) until that moment, and presses Continue, so the countdowns start together: on one machine 2 ms apart in the tests (each about 50 ms after the moment, the next tick at the screen's).
- **The results.** A player's score is its rider's as the run ends (the trick event's result for it, else the run's trick score), sent to all; the round's results are complete when every player who was in the room as it started has sent one or left.

### The career

An online event is the player's own Quick Play run of that event, set up as Quick Play sets it up (its own AI riders and drawn scores, its own rider and outfit). **Its result goes into the player's career exactly as a solo Quick Play run's would** — the game's own code records it, nothing is added or skipped for being online — and it reaches the card only when the player saves, as always. No option changes this: an online run that counted for less (or more) than the same solo run would be a second rule to keep, and the other players' scores never touch anyone's save. The free ride counts as the course it is (World Circuit's free ride pays its trick money as the game does).

## Where the code is

| Part | Where |
|---|---|
| Messages, encoding, version | `crates/ssx3-online/src/msg.rs`, `wire.rs` |
| Interpolation | `crates/ssx3-online/src/interp.rs` |
| The lobby's state machine | `crates/ssx3-online/src/lobby.rs` |
| The data's hash | `crates/ssx3-online/src/lib.rs`, `data_hash`, `KEY_FILES` |
| The signalling server | `crates/ssx3-online/src/bin/signal.rs` (feature `server`) |
| The mod's options | `crates/ssx3-mods/src/online.rs` |
| The socket, ghosts, panel, rounds | `crates/ssx3-game/src/mods/online.rs` |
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

What a player sees: the lobby's panel says the slot, the ping and the rollbacks so far; the race loads, waits for every machine (the streaming settled, the host's moment, GGRS's handshake), then runs from its first tick: the intro, the screen before the race (its Continue pressed on every machine alike), the countdown, the race. Your camera and HUD follow your own rider (`Ride::you`). Once every human player is past the line (the game's rule) the results are the game's own, the same on every machine, and the lobby's results panel lists the players' times; 12 s later everyone is back in the free ride.

### What is shared, and how

- **The set-up** ([`RaceSpec`](../crates/ssx3-online/src/msg.rs), with the host's start): the game's random numbers as the load begins (each machine seeds the race's generator from them, `race_rng_seed`, so Quick Play's AI seats, its riders and every draw after agree), the seats (each slot's peer: the host 0, the others by peer id), the input delay and the rollback. Each machine loads the event as Quick Play's race for slot 0's rider (whose character the seating draws by), no rules, the players in the first slots ([`Seats`](../crates/ssx3-game/src/mods/online_race.rs), read by `crate::world`'s load), each rider in its own player's outfit. Its career is set aside while the race loads (`Career::set_aside`): the AI's skills, the riders' stats and starts and the rivalries are a new career's on every machine. Players with other gameplay mods can't race together (the hello's `sim` hash, checked as the host starts).
- **The pads** ([`NetPad`](../crates/ssx3-online/src/netpad.rs)): the controls the player's controller made for the tick (the keys and pad as `crate::ride` reads them, the boost's edge, the reset button, or the autopilot's), every analogue value as its bits, ~50 bytes, GGRS sending the changes. Each machine packs each player's pad words from them by the rider's state as the tick finds it (`player_make_input`), as the game's own online race syncs the pad. While the flow holds the riders (before the countdown) a machine sends no pad at all, so nothing there is predicted wrong.
- **The ticks.** From the race's first tick every tick is the session's: [`NetGate`](../crates/ssx3-game/src/mods/online_race.rs) holds the race's tick systems (`world::stream::race_ticks`) until GGRS steps one, whatever each machine's own streaming. The flow takes no button of this machine's (no pause, no NIS skip). The locations the race knows are those loaded as it started (the streaming settled first, by the race camera's eye on the grid); what each machine's own view streams after that changes only what it draws. A cinematic's actors take their place for their hips and root (a machine's drawn model can't steer the race).

### The rollback

Each tick [`tick`](../crates/ssx3-game/src/mods/online_race.rs) (in `FixedPreUpdate`, before the race's own systems) gives GGRS this machine's pad and serves its requests ([`RaceSession`](../crates/ssx3-online/src/session.rs)):

- **Save**: the [`Saved`](../crates/ssx3-game/src/mods/online_race.rs) snapshot, clones of plain structs: the race (`ssx3_race::race::Race`), what it changed in the collision world (`Dynamics`), the scripts (`Scripts::saved`), the ride's state around the step (the camera, the triggers, `prev`, the last events, the transition, the cinematic engine and its actors), the HUD (`GameHud::rollback_save`: the flow with its overlays and records, the HUD's own state, the tick's latches), the game's replay (its frames shared, `Arc`), the career's run statistics. What is left out: the collision world itself and the scripts' tables (the race never changes them), the sounds, the music, the effects, the drawn riders.
- **Load**: the snapshot put back.
- **Step again** (a rollback's ticks): the race's tick systems alone, in their order, in the [`OnlineResim`](../crates/ssx3-game/src/mods/online_race.rs) schedule, with [`Resim`] up: no sound starts (`crate::audio::Audio` returns none), no music or effect step runs. The sounds and effects of a corrected tick played as first predicted and none plays twice; one a correction adds is lost (GGRS's usual trade). The camera and the HUD come back with the snapshot and step again with the race, so they show the corrected race from the next frame.
- **The new tick**: left to the race's own systems in `FixedUpdate`, which read the pads from [`NetTick`] (`crate::ride`'s step). A machine past its prediction window, or slowed for the others (GGRS's wait recommendation), steps nothing that tick.

**Determinism.** The race steps from its pads and its random numbers alone; the maths is the PS2's FPU emulated bit-exactly, so machines agree. `ssx3-race`'s `tests/retail_online.rs` checks it on Snow Jam with two human players and four AI riders: two races from the same pads agree in every checksum group on every one of the race's ~12,750 ticks; a snapshot put back is the state taken; a race rolled back (the remote pads 1–8 ticks late, the last one predicted, 5,800 rollbacks) ends identical to the straight one. `SSX3_ONLINE_CHAIN=<file>` writes the per-tick checksums: a debug build (the simulation's crates at the workspace's `opt-level` 3, with debug assertions) and a release build write the same 12,752 lines. In the game, GGRS's sync test rolls every tick of a whole Snow Jam race back 4 ticks with no checksum mismatch.

**The desync check** ([`ssx3_race::checksum`](../crates/ssx3-race/src/checksum.rs)): eight groups (the race's scalars and random numbers, the boards, the anims, the tricks, the AI, the places, the scripts, the game's flow), each a 64-bit FNV-1a hash of its fields as `Debug` writes them, packed into the 16-bit lanes of GGRS's `u128` checksum and compared every 60 ticks. On a mismatch the first group that differs is named in the log and on the panel ("the race went out of step with another player at tick 840 (boards): ended"), the session stops, the race freezes and the round ends: everyone back to the free ride 6 s later.

**Leaving.** A player whose packets stop (GGRS's 4 s timeout) is gone: from the tick GGRS marks it disconnected, on every machine alike, its rider is the game's AI's (a controller for its slot, the default skill, its path taken where it is), and the race ends as the game ends it, when every human player left is past the line. (Removing the rider as the game handles a quit would change the riders' count and every slot after it; handing it over keeps the race as it was.)

### Costs

Measured (release, this machine, Snow Jam, two players and four AI riders):

| | |
|---|---|
| A tick of the race | 0.24 ms |
| The race's own snapshot (`ssx3-race`'s test): the race / the collision world's changes / all three with the scripts | 0.08 / 0.39 / 0.55–0.7 ms; put back 1.5–2 ms |
| The game's whole snapshot (`Saved`, with the HUD, the flow, the camera, the cinematics, the replay) | 1.5–1.8 ms |
| A tick stepped again (load shared out, the step, its save) | 3.1–3.5 ms |
| A whole race (~13,800 ticks) over a bad network (50 ms ± 20 ms, 5 % lost, both ways), per machine: rollbacks / ticks again / deepest | 3,100–4,300 / 6,500–12,900 / 6–7 ticks (14–18 rollbacks a second, 2–3 ticks each) |
| The busiest tick (a rollback of 7 at once) | ~20 ms |

GGRS saves every tick (sparse saving off): its sparse mode saves less but rolls back now and then without a misprediction, through the intro too, whose cue list waits on voices a tick stepped again doesn't start; races in sparse mode parted at the intro's end, every-tick saving never. The snapshot's cost is mostly the collision world's changes (its triangles' flags copied whole) and the HUD's flow; both could be kept by difference.

### Limits

- Only the races (Quick Play's set-up, every player's own rider); World Circuit's events and the score events aren't raced together (a score event is still each player's own run with ghosts).
- The results are recorded in each player's career as its own Quick Play run would be (the run's records and statistics, profile 0's for this machine's player); the other players' runs go in as the second profile's, as Multiplayer's do.
- The board's drawn outfit is a new career's (the riders wear their own).
- What is drawn on one machine follows its own player (the camera, the place and speed); some HUD and sound readouts still read slot 0: the trick messages and score, the music's intensity, the DJ, the world's ambience by location.
- Racing together needs every machine to finish loading and its streaming to settle; a slow machine holds the others (GGRS's prediction window, then a wait).
- No reconnect; no spectators; the pause menu is off in a race together.

## Where the code is (races)

| Part | Where |
|---|---|
| The pads | `crates/ssx3-online/src/netpad.rs` |
| The session (GGRS), its costs, its socket | `crates/ssx3-online/src/session.rs` |
| A bad network on purpose | `crates/ssx3-online/src/netsim.rs` |
| The checksum's groups | `crates/ssx3-race/src/checksum.rs` |
| The race's set-up, the lobby's start | `crates/ssx3-online/src/lobby.rs` (`start_race`, `race_event`), `msg.rs` (`Message::Race`, `RaceSpec`) |
| The game's side: the snapshot, the ticks, leaving, the desync | `crates/ssx3-game/src/mods/online_race.rs` |
| The determinism tests | `crates/ssx3-race/tests/retail_online.rs`; `ssx3-online`'s `session` tests (two sessions over a bad network in memory, the sync test) |
