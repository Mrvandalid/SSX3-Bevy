# Deviations from the original

Every place the port behaves differently from SSX 3 (PAL, `SLES_516.97`): stand-ins, guesses, safety nets. The rule (PLAN.md §1): if the resulting behaviour differs from the game's, it doesn't belong in the port. An entry here is a debt, with what pays it off. Missing systems (menus, career, sounds not yet played) are in the plan's phases, not here; this list is for what the port does *differently*.

Add an entry with any new stand-in, and delete it with the change that removes it. Tools (`ride-sim`, the autopilot) may keep aids of their own as long as nothing reaches a human player's game; those are listed last.

## The player meets these

| Area | The port | The game | What removes it |
|---|---|---|---|
| AI riders' resets | Stuck (under 1.5 m/s for 3 s), lost (40 m off the race line for 2 s), stalled (under 10 m on in 10 s) and 10 s in the air reset an AI rider, and a reset at the same place moves it on along the race line (`race.rs`, `hop`) | Only `ai_wants_reset`, reset hulls and materials, scripts, crashes | The AI riding as the game's (Phase B). Without these the port's races fall apart today (2026-10-06: course 32, no finisher) |
| Random numbers | `rand` (`0x317538`) is ported (`ssx3_script::rand`): one generator from `rand_seed(0)` through the scripts' start (`Scripts::new_in`), then the race's, lent to the scripts' `native_random` for each call (`Scripts::with_rand`); but the order of the draws across riders, phases, the scripts' tick and call sites is unchecked, the anims with several variants draw when played (`anim_pick_variant`: 0x3E, 0x13A, 0x13B, 0x13F–0x141, 0x1B2, 0x1B3; the port plays none of them), the carving flourish's coin toss (`state_ride_input`, each tick past |anim lean| 0.6 on a steep side) comes from the anims' own coin, and a race starts from the boot state where the game's has advanced by every draw since power-on | One generator, drawn in the game's order | Check the order against a trace started from the six words at `0x4FEA30` |
| Anims the riding reads | The board tracks the skate (anim 0x16) and the landings (category 10), but not the stance's turn (0x15: the riding state aims the brake and the anim lean at 0 at 1/30 while it plays, and starts no skate) nor the flourish (0x10, 0x11, category 5: the brake aimed at 0, no skate) | `state_ride_input` (`0x131620`) reads layer 2's current anim, which the anims' time ends (`docs/code/anim.md`) | Track 0x15 and the flourish in the board by their clips' lengths, as the skate |
| The air's touchdown query | `Board::land` meets every terrain patch and object along its segment | `world_segment_hits` meets only the rider's near list (patches crossing a box round the rider, refilled one tick in three, flags 0x41) ([world.md](code/world.md)) | Keep a near list per rider and query it |
| The posed board root | The touchdown's segment runs through the port's posed board root, whose place in a trick follows the port's anims; trace 4 still parts a step early or late at some landings (the game lands while the port's segment ends 9 cm short) | The model's own pose | Compare the trace's `board` columns (`ride-trace --csv`, `board_apart`) and match the trick anims |
| Helper geometry | Meshes with textures 17 and 137 are hidden by texture, as well as by the draw flag | The draw test (`0x229FB8`, read: `docs/code/render.md`) never looks at textures: flags 1 and 2, the streaming state, then the view and the occluders. 63 instances with only those textures have flag 1 (`roadflare`, `EZseqEmit`) | Find what keeps those 63 from showing in the game (their scripts, the streaming state), then drop the texture rule |
| Model lighting | Models are unlit at full brightness (`ssx3-game` `world.rs`) | Instances with a colour tail are drawn with those colours (RGBA5551) and never lit; lit instances (flag 0x4000) and the riders take a 10-coefficient quadratic in the vertex normal (spherical-harmonic light from `irr.dat`, turned with the camera) (`docs/code/render.md`) | Port both paths |
| Screen and world effects | None of these | Depth fog (a full-screen pass over the Z buffer), bloom, screen tint, lightning, the sky (one model around the camera, no Z), the riders' shadows (projected on the terrain near them), sparkles, an environment pass on ice, and a depth pull that draws the rider slightly nearer (`docs/code/render.md`, `docs/code/effects.md`) | Phase C |
| Terrain lighting | Lightmaps combined as `0.5·R + sky·A`, tuned by eye (`docs/formats/world.md` §8) | Two passes: the texture, then the lightmap blended as (Cd − Cs)·As: pixel = max(0, T − L.rgb) × L.a / 128 (`docs/code/render.md`) | Port that, then compare screenshots with PCSX2 |
| The camera's pitch | Follows the rider's tilt at once | Near, Mid, Far, SPOKE and the others tilt after the rider with a lag, at most about 6.7° behind going down and 16° going up (`docs/code/camera.md`) | Port the lag |
| Clipping and draw distance | Bevy's default planes; the whole mountain in view | Near 30 cm; far at most 300 m (200 m in split screen), less where the WorldPainter's camera layer says; the field of view capped at π/4 (`docs/code/camera.md`) | Port the planes and the WorldPainter's camera layer |
| The camera choice | Mid at each race's start | The player's choice is kept per player from race to race (`docs/code/camera.md`) | Keep it |
| The HUD | The viewer's own readouts (speed, standings, trick level, `[autopilot]`) | The game's HUD: 169 static layout records in a 640×480 space, a flags word per event type, 52 trick-message handlers, the countdown, the clock and the pause menus (`docs/code/ui.md`) | Port it (Phase C) |

## Tools only

| Area | The port | Why it stays for now |
|---|---|---|
| The autopilot | The player's rider driven by an AI brain (T, `--auto`), with the AI's port resets | A test driver; not in the game |
| `ride-sim` | Its own reset rules and a stand-in race line (`sim.rs`) | Course-wide smoke tests |
| The body without anims | One sphere (35 cm, 90 cm up) when no animation bank is loaded (`board.rs` `walls`) | Unit tests and tools without the disc's `DATA/CHAR`; the game always has the bank |
