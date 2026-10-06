# Traces against the game

How the port is checked against the game tick by tick (PLAN.md §4, *Verification*).

## Recording

`ssx3-probe trace <out.csv> <seconds>` reads a running PCSX2 over PINE (slot 28011) and writes one row per logic tick (the counter at `0x4509cc`), for `seconds` of host time. It only reads memory: PCSX2's window is left alone, so the run is ridden by hand on the pad or keyboard while it records. Start it with a race under way (it finds the player through the game's pointers and refuses otherwise).

Each row holds:

- `tick`, `torn` and `slot`: the riders' tick (the riders' manager's `+0x08`, which `riders_tick` advances at its end; the timer's counter at `0x4509cc` runs ahead of the steps on PAL, whose main loop draws 50 frames a second and runs one or two 60 Hz steps in each), whether it or the pad cache's read index changed while the row was read (a torn row is replayed but not compared), and that read index;
- `pad0`–`pad23`, with `pressed`, `released` and `held` for each: pad 0's button states as the game keeps them (the game manager at `0x4A5564`, `+0xA8`, `InputPad`: 24 records of 28 bytes; the values are the pad's sample, `docs/code/system.md`);
- `s0_0`–`s2_23`: the last three pad samples the steps took from the pad cache's ring (`[0x4A2220]`, 30 slots of 400 bytes, pad 0 at a slot's `+0x04`), the row's step's first: a step that came and went between two reads still has its pad;
- the player rider (the GameModule at `[[0x4A2228] + 0x84]`, its riders' manager `+0x0C`, whose players' list `+0x40` holds their state machines, the rider at the machine's `+0x18`): `pos` (`+0x110`), `rot` (`+0x120`), `side`/`fwd`/`up` (`+0x1A0`–`+0x1C0`), `vel` (`+0x1E0`), `lean` (`+0x1F0`), `pitch` (`+0x208`), `brake` (`+0x214`), `flags` (`+0x2D4`, the ground patch's flags), `meter` (`+0x2F8`), `scale` (`+0x300`), `normal` (`+0x370`), `walls` (`+0x3F0`, `+0x3F4`), `surface` (`+0x438`), `height` (`+0x454`);
- `crouch` (`+0x220`), `boosts` (`+0x2E8`, `+0x2EC`, the speed and trick boosts), `boost` (`+0x2FC`) and `cap` (`+0x2E4`, the speed cap); `nearest` (`+0x490`), `along` (`+0x4C4`) and `aim` (`+0x4CC`): the nearest point on the rider's AI path, the distance along it, and the heading from that point to the target 796 cm on, which the push toward the path follows (`rider_ai_path_update`, run for the player too);
- `mode` and `state`: the physics mode and the state (the machine's `+0xDE0`, `+0xDE4`); `race`, `elapsed` and `countdown`: the race's state (3 before the countdown, 4 counting down, 5 racing), its elapsed ticks and its countdown (the riders' manager's `+0x04`, `+0x0C`, `+0x1C`); `rock`: the gate's rock (state 6's object, `machine+0x290`, `+0x10`); `entered` and `left`: the steps the board last came on to the ground and left it (the ground's physics object, the machine's `+0x10`, `+0x14`, against `game_tick`, the riders' tick), which the replay copies: coming back to the ground keeps 0.7 of the speed within 40 steps of leaving it, and after a restart the leave step is ahead of the riders' tick;
- `rand0`–`rand5`: `rand`'s six words (`0x4FEA30`).

## Replaying

`cargo run --release -p ssx3-ride --bin ride-trace -- <bam.ssb> <location> <trace.csv> [--from TICK] [--ticks N] [--rider zoe] [--csv out.csv]` starts the port's player, alone, from the trace's state at `--from` (else at the gate if the trace starts there with the race's countdown, the port's race clock then following the game's race; else the first tick riding after the gate or a reset; else the first riding): position, velocity, frame, ground normal, lean, time scale and the random state. Each later step's pad sample (picked by its slot: the cache's slot runs a fixed number of steps ahead of the riders' tick, and a row whose slot is further on was read in the middle of a step, so it isn't compared) goes through the game's button states and input map (`ssx3_ride::pad`, `data/config/input.map`) into the port, the location's scripts run, and the rider is compared with the game's. It prints the first tick off by more than 1 cm or 5 cm/s (or in another physics mode), and `--csv` writes both sides every tick.

What it can't yet copy from the game at the start is the rider's hidden state (the spring, the smoothed crouch and brake, the speed cap, the predictor, the anims), so a trace started mid-run parts early from those; starting from a reset or the gate, which set them, avoids it. Other riders aren't replayed: a trace is clean until another rider touches the player.
