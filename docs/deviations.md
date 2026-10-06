# Deviations from the original

Every place the port behaves differently from SSX 3 (PAL, `SLES_516.97`): stand-ins, guesses, safety nets. The rule (PLAN.md §1): if the resulting behaviour differs from the game's, it doesn't belong in the port. An entry here is a debt, with what pays it off. Missing systems (menus, career, sounds not yet played) are in the plan's phases, not here; this list is for what the port does *differently*.

Add an entry with any new stand-in, and delete it with the change that removes it. Tools (`ride-sim`, the autopilot) may keep aids of their own as long as nothing reaches a human player's game; those are listed last.

## The player meets these

| Area | The port | The game | What removes it |
|---|---|---|---|
| Touching down soon after leaving the ground | No loss | Velocity × 0.7 when the rider left the ground at most 40 ticks before, the loss shrinking 1% a tick to none at 70 (`0x13C7A8`, `docs/code/physics.md`) | Port it |
| The rail catch after a rail | The catch range shrinks after a landing | It shrinks after coming off a rail (`0x13C5A0` is the rail's leave; `docs/code/rails.md`) | Move the rule to the rail's leave |
| A stall's end | The rider drops from the spot at rest | A push off the spot; a Handspring keeps 0.7 × the velocity along the tangent (`0x139548`, `docs/code/stalls.md`) | Port the push |
| Trick modifiers | Not scored | STALLED, OFF-AXIS, INVERTED, LATE SPIN and LATE FLIP score 500 points a second per unit, for human riders only (`0x117FE0`, `docs/code/tricks.md`) | Port them |
| The AI's path choice | The geometric score | The highest preference score: lanes, speed classes, crowding, the revenge target and noise (`ai_choose_path`, `0x10D410`; `docs/code/ai.md`) | Port the preference score |
| A reset's points | The sequence's points go to the score | They go to the trick object's `+0x1A4`, not the score (`docs/code/rider.md`) | Follow the game |
| The AI at the finish | AI riders shrug | `Rider+0x100` is set at every restart, so AI riders cheer (`docs/code/race.md`) | Follow the game |
| The AI's rubber band | The skill presets' distances | Reset to ±50,000 cm every 6 ticks, so the presets' values never hold (`docs/code/ai.md`) | Follow the game |
| Where the finish is | At the line's end (the last piece's distance to the finish) | A type-1 event on the track path (`docs/code/race.md`) | Check on the disc, then follow the game |
| The body against terrain triangles | The triangle's normal turned toward the tree's centre (as `0x32A4F0`) | The terrain's triangles use `ridertree_triangle` (`0x329C88`): pushed out of the front always, whichever side the body is on; `0x32A4F0` is only for two-sided mesh queries (`docs/code/world.md`) | Use `0x329C88`'s rule for the patches and one-sided meshes |
| The touchdown's hit | The first hit along the ±200 cm segment (`air_contact`) | The hit whose fraction is nearest 0.575; on a tie an object beats terrain, then the lower id (`docs/code/physics.md`) | Port the pick |
| The landing search past 60 s | Searches terrain too | Meets objects only, never terrain (`0x337388`, `docs/code/physics.md`) | Follow the game |
| Bumps between riders | To check against the port | The first touching pair of spheres wins, not the deepest, and masks are ignored (`0x329A60`, `docs/code/world.md`) | Check `rivals`, then follow the game |
| Anim marker times | To check against the port | `anim_marker_time` draws a random variant of the anim each call (`docs/code/anim.md`) | Check, then draw it as the game does |
| The object count | Missing: the wall count is ported (`Board::wall_count`), the object count isn't | Being pushed out of a solid object in the air below 833 cm/s adds to `Rider+0x3F4`; past 5 in the air the rider goes back to its path (`rider_instance_push`, `docs/code/crash.md`) | Port the game's solid-object contact (`rider_instance_push`: push-out, bounce, landing on objects), which the port folds into its world collision |
| AI riders' resets | Stuck (under 1.5 m/s for 3 s), lost (40 m off the race line for 2 s), stalled (under 10 m on in 10 s) and 10 s in the air reset an AI rider, and a reset at the same place moves it on along the race line (`race.rs`, `hop`) | Only `ai_wants_reset`, reset hulls and materials, scripts, crashes | The AI riding as the game's (Phase B). Without these the port's races fall apart today (2026-10-06: course 32, no finisher) |
| Random numbers | `crash::random` (from the rider's position) and `rivals` stand in for `rand` (`0x317538`): crash anim variants, punches, reactions | One generator, drawn in the game's order | Port `rand` and its seed, then each call site in order |
| Tumble landing | The crash tumble lands by the port's own ray (`Board::land_tumbling`, `stick` 3 cm) | The tumble's own collision, unread | Read the tumble's collision (mode 2) |
| Turning toward a landing | The air turns toward any predicted landing (`orient_to_landing`) | Only toward ground with surface flag bit 3 (`ride_air_step` step 4) | Applying the flag made races worse (36 resets against 32), so something else is misread there; find it, then apply the flag |
| Helper geometry | Meshes with textures 17 and 137 are hidden by texture, as well as by the draw flag | The draw test (`0x229FB8`, read: `docs/code/render.md`) never looks at textures: flags 1 and 2, the streaming state, then the view and the occluders. 63 instances with only those textures have flag 1 (`roadflare`, `EZseqEmit`) | Find what keeps those 63 from showing in the game (their scripts, the streaming state), then drop the texture rule |
| Model lighting | Models are unlit at full brightness (`ssx3-game` `world.rs`) | Instances with a colour tail are drawn with those colours (RGBA5551) and never lit; lit instances (flag 0x4000) and the riders take a 10-coefficient quadratic in the vertex normal (spherical-harmonic light from `irr.dat`, turned with the camera) (`docs/code/render.md`) | Port both paths |
| Screen and world effects | None of these | Depth fog (a full-screen pass over the Z buffer), bloom, screen tint, lightning, the sky (one model around the camera, no Z), the riders' shadows (projected on the terrain near them), sparkles, an environment pass on ice, and a depth pull that draws the rider slightly nearer (`docs/code/render.md`, `docs/code/effects.md`) | Phase C |
| Terrain lighting | Lightmaps combined as `0.5·R + sky·A`, tuned by eye (`docs/formats/world.md` §8) | Two passes: the texture, then the lightmap blended as (Cd − Cs)·As: pixel = max(0, T − L.rgb) × L.a / 128 (`docs/code/render.md`) | Port that, then compare screenshots with PCSX2 |
| The reset's fade | White, following the reset's progress | The game's own fade, times and blend unread | Read state 9's fade and the screen fade |
| The reset's ground search | From 2 m above the path point | A segment up from 70 m below | Port the game's segment |
| Riders' update order | Each rider is stepped whole, one after another (`race.rs`) | Each phase (smoothing, physics, contacts, effects…) runs for every rider before the next (`riders_tick`, `docs/code/main.md`) | Follow the phases (Phase B), then step them in the game's order |
| Touching a collectable | By its mesh | Anywhere in the 8 m box of its magnet's reach (`docs/code/scripts.md`) | Use the magnet's reach |
| The cable cars' copies | Copies along the spline don't collide | They collide as the first car does (`docs/code/scripts.md`) | Give the copies the first car's collision |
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
