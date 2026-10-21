# Map mods: where a course is defined, and what a mod can change

A survey (2026-10-21) of what makes up a course in the game and in the port, for mods that change the mountain ([mods.md](mods.md)). The first such mod, `map-edit`, is in the catalogue there.

## Where a course comes from

**In the data (`bam.ssb`, one world for the mountain).** Everything placed on the mountain is in the world's blocks, by location ([formats/world.md](formats/world.md)): the terrain patches and their lightmaps, the splines (rails among them), the models and their instances, the collision meshes, the instances' script entries (how each collides) and the Luno scripts, the camera and sound triggers, the occluders, the WorldPainter's settings, the lights. **The race itself is data too**: a location's kind-14 block holds its AI lines, the race line's pieces with their distances to the finish, the start slots, the checkpoints and the slope style's timed checkpoints (§7). The port reads all of it into one parse (`ssx3_formats::world::World`), and everything else is built from that parse: the drawing (`ssx3-game`'s `world`), the collision (`ssx3_rider::collide::from_world`), the rails, the octree, the streaming's boxes, the scripts, and the course (`ssx3_race::line::course`).

**In the executable (fixed tables).** What an event is, and what it needs, sits in the executable's back end ([code/backend.md](code/backend.md), [code/gameflow.md](code/gameflow.md)):

| Table | Address | What it fixes |
|---|---|---|
| The events | `0x43D550`, 23 × 100 B | id, names, the code (`ARA1`), the world (`BAM`), the peak, station or not, the order |
| Event → type | `newrace_type_of_event`, `0x145870` | events 0–4 race, 5–7 slope style, 8–10 big air, 11–13 half pipe, 14–16 back country |
| Event → sections | `0x44208C`, 0x28 B an event | which of the 50 sections (locations) the event streams in |
| Time limits | `newrace_event_time`, `0x1454F8` | a trick event's run, back country's |
| Platinum targets | `0x440A80` | a time or score per event |
| Challenges | `0x440918`, 18 × 20 B | the targets, limits and prizes by type and tier |
| The AI's trick scores | `0x440738`, 30 × 16 B | the AI's scores in the trick events |
| The front end's map | `fe-screens-*.md` | where each event sits on the peak's map |

So an event's set of locations, its kind and its rules come from the executable, while what you ride on that location comes from the data. Each of the 22 events names its own section (events 0–21 are sections 0–21), those on the way to it and its area's base.

**The engine can take a world per event.** `gamemodule_load_world` (`0x22F6A0`) builds the world's file from the event's code (`data/worlds/ARA1.big`) and uses the event's world (`BAM`) only when gp−0x1F38 is set. The retail disc ships only `BAM.BIG`, so the per-event path is never taken, but the engine was built for it: a course mod could load a world of its own for one event without changing the event tables.

## What a mod can change, and how hard each is

1. **The mountain's objects** (move, copy, take out instances): **done**, `map-edit`, with an in-game editor ([map-editor.md](map-editor.md)). One seam, after the parse and before anything is built from it, so the collision, the drawing and the octree all follow the edit. The limits: a copy streams with its original (its page bytes), so a copy carried far from it is drawn only while the original's page is in; a copy runs none of the original's event scripts; nothing checks that an edit leaves the course rideable.
2. **The course on existing terrain** (the race line, the starts, the checkpoints, the AI lines): **done**, the same seam (`[[path]]`, `[[marker]]`) and the editor's paths tool, with a course check. Still open: the AI lines' flags (item 100) and event types, not all understood (§7, §10), and the slope style's timed checkpoints (distances to the finish, not moved with a piece). The finish, the places and the clock all follow the race line. An event's kind and rules stay the executable's.
3. **New events** (another race on a location that has none, a new name or time limit): the executable's tables above need an override seam in `ssx3-race` (events) and `ssx3-hud` (the front end's map and names). Each table is read; none has a seam yet.
4. **New terrain** (a new course): the largest step. The port needs everything the simulation and the drawing query: patches with lightmaps, the collision, the race line and AI lines (without them the autopilot and the AI have nothing to follow), the streaming index (`bam.sdb`: locations, pages), the camera triggers and light sets. A format of the port's own, read into the same `World` parse, avoids writing the `.ssb` (which the port can't do, and whose material block is not fully read). The per-event world path above is the hook the game itself offers.

## The rules a map mod follows

- **A gameplay mod.** It changes what a tick meets, so `--trace` refuses it and it's never in `ride-sim`, `ride-trace` or the traces.
- **No game data in a mod.** A map pack holds its own files (an edits file, new models) and reads the rest from the player's disc; `tools/package.py` refuses anything that looks like the disc's.
- **Unknowns.** The parts of the world not yet read (§10 of [formats/world.md](formats/world.md): the rest of the material block, the AI paths' event types and trailing tables, the location names) are guesswork for an edit until they are read.
