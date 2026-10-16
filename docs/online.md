# Online: riding together over the network

The `online` mod ([mods.md](mods.md); a gameplay mod, in the `gameplay` pack) puts players in a lobby over the network: each rides its own game, sees the others as ghosts on the same course, and the host starts score events for everyone at once, with the results shared. It is not the game's online play (the PS2's lockstep races through EA's servers, [code/network.md](code/network.md)), and not split screen ([code/multiplayer.md](code/multiplayer.md)): a lobby of players each on their own machine, their own save and career.

Design approved 2026-10-16. Built: free ride together (step 1), score events together (step 2), the lobby. Races with rollback (step 3) are planned [below](#step-3-races-with-rollback), not built.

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

**In the lobby** (the panel at the left): **5** ready / not ready; the host's **6** steps through the score events (slope style, big air, half pipe) and **/** starts the pick once every player is ready. Everyone's race switches to the event (Quick Play's, their own rider), the screen before the race holds its Continue until the shared start, each plays its own run with the others as ghosts, the scores go round as the runs end, and the shared results show in the middle of the screen; 12 s after the last score (or 90 s after one's own, for a player who never sends one) everyone is back in the free ride.

Tools only: `SSX3_ONLINE_KEYS="40:ready,42:pick=ABA1,70:start"` (seconds from the start; `start` is tried each second until it goes) plays the lobby's keys; `SSX3_ONLINE_SHOTS=<prefix>` saves `<prefix>-ghost.png` once a ghost's name tag has been on screen for 5 s, `-run.png` 6 s into a round's run, `-results.png` once the results are complete, then quits.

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
| Seams | `ui/hud.rs`, `tick` (`StartGate`); `render/rider_light.rs`, `light_riders` (`LitAs`); `main.rs`, the `--online…` flags |

With the mod off nothing of this runs: the systems need the `Online` resource, made only with the mod on and a room given; the HUD's seam reads a resource that isn't there, the lighting's a component nothing has. Without a room the mod says so in the log and stays off-line.

## Step 3: races with rollback

Not built. What a race over the network needs, and what the port has for it:

- **Deterministic ticks.** The race (`ssx3_race::race::Race`) steps at 60 Hz from its inputs and its random numbers alone, and the reference traces show the port follows the game tick for tick; two machines stepping the same race from the same inputs stay together. What must be shared besides the pads: the set-up (event, riders, outfits, rules, the seed: `race.rand`, the scripts' generator), and anything the frame feeds the tick (the riders' level of detail, `render/in_view.rs`, which the ticks read: it must come from a fixed rule, not each machine's camera, or be taken out of the tick's inputs for online races).
- **Rollback (GGRS).** Each tick: save the state, step with the inputs known (the remote ones predicted: the last pad word repeated), and when a remote input arrives that differs, load the state of its tick and step again to now. The state is the `Race` (it is `Clone`), the world scripts' state, the race's events the HUD and sounds read, the camera and the trick event's handler. Measured (release, Snow Jam, six riders): **a `Race` clone 32 µs, a tick 0.24 ms**; at 8 ticks of rollback (133 ms of latency) a frame costs about 2 ms of re-simulation and 9 clones, well inside 16.7 ms. The collision world doesn't change in a race and isn't saved. Sounds, effects and the HUD must be driven from confirmed ticks (or rolled back with care) so a misprediction doesn't play a sound twice.
- **Input delay.** 2 ticks (33 ms) of delay before rollback: most predictions then hold on a LAN, and a misprediction rolls back fewer ticks. GGRS's `input_delay` and `max_prediction` (8) set these; above 8 ticks behind, a player waits.
- **The socket.** Matchbox's socket has a GGRS feature (`matchbox_socket` `ggrs`: `WebRtcSocket` as GGRS's `NonBlockingSocket`); the lobby stays as it is and hands the race to a GGRS session at the start (the synchronized start of step 2 becomes the session's first tick), the ghosts giving way to real racers in the race (collisions and fights then happen, as in the game's own online races).
- **The desync check.** As the game does (`gamecomm_check_sync`, a checksum of the race clock every 60 ticks): a hash of the racers' positions every second, sent alongside the inputs; a mismatch ends the race with a message rather than letting it drift.
