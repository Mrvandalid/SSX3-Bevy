# Deviations from the original

Every place the port behaves differently from SSX 3 (PAL, `SLES_516.97`): stand-ins, guesses, safety nets. The rule (PLAN.md §1): if the resulting behaviour differs from the game's, it doesn't belong in the port. An entry here is a debt, with what pays it off. Missing systems (menus, career, sounds not yet played) are in the plan's phases, not here; this list is for what the port does *differently*.

Add an entry with any new stand-in, and delete it with the change that removes it. Tools (`ride-sim`, the autopilot) may keep aids of their own as long as nothing reaches a human player's game; those are listed last.

## The player meets these

| Area | The port | The game | What removes it |
|---|---|---|---|
| The stuck reset | Missing: nothing resets a rider pinned against walls | Every rider, the player too, goes back to its path when its wall count `Rider+0x3F0` (fed by wall hits and instance contacts, ×0.956 a tick) passes 4.5, or `+0x3F4` passes 5 in the air (`rider_tick_checks`, `docs/code/main.md`) | Read what feeds the counts (`rider_hit_wall`, `rider_instance_contact`), port it; it may replace some of the AI riders' port resets |
| AI riders' resets | Stuck (under 1.5 m/s for 3 s), lost (40 m off the race line for 2 s), stalled (under 10 m on in 10 s) and 10 s in the air reset an AI rider, and a reset at the same place moves it on along the race line (`race.rs`, `hop`) | Only `ai_wants_reset`, reset hulls and materials, scripts, crashes | The AI riding as the game's (Phase B). Without these the port's races fall apart today (2026-10-06: course 32, no finisher) |
| Random numbers | `crash::random` (from the rider's position) and `rivals` stand in for `rand` (`0x317538`): crash anim variants, punches, reactions | One generator, drawn in the game's order | Port `rand` and its seed, then each call site in order |
| Tumble landing | The crash tumble lands by the port's own ray (`Board::land_tumbling`, `stick` 3 cm) | The tumble's own collision, unread | Read the tumble's collision (mode 2) |
| Turning toward a landing | The air turns toward any predicted landing (`orient_to_landing`) | Only toward ground with surface flag bit 3 (`ride_air_step` step 4) | Applying the flag made races worse (36 resets against 32), so something else is misread there; find it, then apply the flag |
| Helper geometry | Meshes with textures 17 and 137 are hidden by texture, as well as by the draw flag | The draw flag and `0x229FB8`'s further tests (a byte at `+0x7D`, a table record's `+0x24`); 63 instances with only those textures do have the flag (`roadflare`, `EZseqEmit`) | Read `0x229FB8` to the end |
| Model lighting | Models are unlit at full brightness (`ssx3-game` `world.rs`) | Per-instance vertex lighting | Decode the instance tails' lighting and read the model draw |
| Terrain lighting | Lightmaps combined as `0.5·R + sky·A`, tuned by eye (`docs/formats/world.md` §8) | The renderer's combination, unread | Read the terrain draw and its VU1 program |
| The reset's fade | White, following the reset's progress | The game's own fade, times and blend unread | Read state 9's fade and the screen fade |
| The reset's ground search | From 2 m above the path point | A segment up from 70 m below | Port the game's segment |
| Riders' update order | Each rider is stepped whole, one after another (`race.rs`) | Each phase (smoothing, physics, contacts, effects…) runs for every rider before the next (`riders_tick`, `docs/code/main.md`) | Follow the phases (Phase B), then step them in the game's order |
| The HUD | The viewer's own readouts (speed, standings, trick level, `[autopilot]`) | The game's HUD | Phase C |

## Tools only

| Area | The port | Why it stays for now |
|---|---|---|
| The autopilot | The player's rider driven by an AI brain (T, `--auto`), with the AI's port resets | A test driver; not in the game |
| `ride-sim` | Its own reset rules and a stand-in race line (`sim.rs`) | Course-wide smoke tests |
| The body without anims | One sphere (35 cm, 90 cm up) when no animation bank is loaded (`board.rs` `walls`) | Unit tests and tools without the disc's `DATA/CHAR`; the game always has the bank |
