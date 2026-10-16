# Improvements over the PS2

What today's hardware and knowledge could add to the game, as mods ([mods.md](mods.md): named in `ssx3-mods`, off unless asked for, acting only at named seams, never in the faithful checks). The traces don't need to match with these on: they are the game drawn, heard or played on a PC, not the PS2's behaviour.

Two lists. **Straight improvements** keep the game's look, sound and rules and only remove what the PS2's limits forced (its 512 × 512 frame, its 60 Hz pictures, its texture memory, its fill rate, its sound chip): they are being made, in rounds, below. **To check first** change what the game shows, hears or plays, or are a matter of taste: they wait for a decision.

## Straight improvements (being made)

| Mod | What it does | Why it's straight | Pack |
|---|---|---|---|
| Smooth motion (made, 2026-10-15; a display setting since, not a mod: `display.motion`, [settings.md](settings.md#motion-between-ticks)) | Pictures between the 60 Hz ticks drawn from the last two ticks' states, interpolated (riders' bones and roots, the camera, models that move, particles), so a 120, 144 or 240 Hz display shows 120–240 distinct pictures; the logic still ticks at the game's 60 Hz, the picture runs one tick behind it (16.7 ms). | The game draws one picture per tick because the PS2 couldn't draw more; above 60 fps the port now repeats each tick's picture. Nothing the game shows changes, only how often. | none (the setting's default) |
| `sharp-textures` (made, 2026-10-15: [mods.md](mods.md#sharp-textures)) | Each texel's mip level from the screen-space rate of the texture coordinates (the PC's way) instead of the GS's level by depth (`log2(1/Q) + K`, the same at any resolution), with anisotropic filtering (up to 16×). | The GS chooses a level by distance alone, tuned for a 512-line frame: at 1440p and 4K distant textures are blurrier than they need to be, and snow at grazing angles smears. The textures and their levels are the game's. | `visual` |
| `clean-edges` (made, 2026-10-15: [mods.md](mods.md#clean-edges)) | Alpha-tested surfaces (trees, fences, crowds, railings, banners) drawn with alpha to coverage under MSAA, and an MSAA option (off, 2×, 4×, 8×). | Alpha-tested edges are unfiltered on the PS2 too, but at its resolution they barely show; at a PC's they shimmer and crawl. The same cut-outs, anti-aliased. | `visual` |
| `smooth-lightmaps` (made, 2026-10-15: [mods.md](mods.md#smooth-lightmaps)) | The terrain's lightmaps sampled bicubically (or with a smoothed bilinear) instead of bilinear. | The lightmaps are small (shadows of trees and buildings baked at a few texels a metre); stretched over a sharp frame their bilinear diamonds and stairs show. The same light, without the texel pattern. | `visual` |
| `sharp-shadows` (made, 2026-10-15: [mods.md](mods.md#sharp-shadows)) | The riders' projected shadows rendered into a larger texture (2×–4× the game's). | The shadow's size was a PS2 memory budget; its shape and softness stay the game's. | `visual` |
| `far-detail` (made, 2026-10-15: the terrain's grids and the riders' meshes, [mods.md](mods.md#far-detail)) | The models' level-of-detail distances and the particles' draw distances scaled (1×–4×), so the detailed model is kept further out and pop-in moves into the fog. | The LOD distances are the PS2's polygon budget; the models at each level are the game's. | `visual` |
| `hi-fi-audio` (made, 2026-10-15: [mods.md](mods.md#hi-fi-audio)) | The voices and streams resampled with a windowed-sinc filter instead of the sound chip's (and the EE's) linear or Gaussian interpolation, and the mix kept in floating point to the end. | The game's sounds and their mix are kept; only the resampling's aliasing and the 16-bit holds go. | new pack `sound` |
| `input-remap` (made, 2026-10-15, [mods.md](mods.md#input-remap)) | The pad's buttons remapped, and the sticks' dead zone and response curve set, in the overlay. | Conveniences for today's controllers; the game reads the same actions. | `qol` |

Rounds: (1) smooth motion (now the display setting `motion`); (2) `sharp-textures` and `smooth-lightmaps`; (3) `clean-edges` and `sharp-shadows`; (4) `far-detail`, `hi-fi-audio` and `input-remap`. Each round adds its mods to the catalogue in [mods.md](mods.md), with its seam, options and cost, and this list marks them made.

## Checked (approved 2026-10-16, being made)

These change what the game shows, hears or plays, or depend on taste; the user approved all of them but online multiplayer (2026-10-16), which is still being discussed (below). They are made as mods, in rounds: (1) bloom and ambient occlusion; field of view, photo mode and the replay camera; fast loads, unlocks and cheats, and the ultrawide HUD; (2) reflections, better snow spray, higher-poly riders; (3) positional audio, a higher logic rate. Each round marks its rows made, with its mods' names.

| Idea | What it would do | Why it needs a look |
|---|---|---|
| Fast loads (made, 2026-10-16: `fast-loads`, [mods.md](mods.md)) | Skip the waits the game keeps for the disc and the card (the loading screens' minimum times, the card's polls). | The loading screens show tips and art; some waits pace the music. |
| Field of view (made, 2026-10-16: `field-of-view`, pack `camera`, [mods.md](mods.md)) | A wider (or narrower) camera angle. | The game's framing (the speed's sense, the HUD's place) is the designers'. |
| Photo mode (made, 2026-10-16: `photo-mode`, pack `camera`) | Pause and fly a free camera, the HUD hidden, depth of field. | New feature: what the game never had. |
| Replay camera (made, 2026-10-16: `replay-camera`, pack `camera`) | A free or rider-locked camera in replays. | As above. |
| Bloom, ambient occlusion (made, 2026-10-16: `bloom`, `ambient-occlusion`, pack `post`, [mods.md](mods.md)) | Today's post-processing over the game's picture. | A new look: SSX 3's light is its lightmaps and glows. |
| Reflections (made, 2026-10-16: `reflections`, pack `post`, [mods.md](mods.md)) | The ice and the glass reflecting the scene (the game uses fixed environment maps). | A new look. |
| Better snow spray (made, 2026-10-16: `snow-spray`, pack `post`, [mods.md](mods.md)) | Particles with more, smaller flakes and lit by the sun. | New effects. |
| Higher-poly riders (made, 2026-10-16: `smooth-riders`, pack `remaster`, [mods.md](mods.md)) | Smoothed (subdivided) rider meshes. | Changes the models' silhouettes. |
| Higher logic rate (made, 2026-10-16: `logic-rate`, pack `gameplay`: the integration at 90-240 Hz, the game's logic at 60, [mods.md](mods.md)) | Physics at 120 Hz. | Changes the riding (jumps, the AI): the game is tuned at 60. |
| Positional audio (made, 2026-10-16: `positional-audio`, pack `sound`, [mods.md](mods.md)) | HRTF or surround from the riders' and the world's sounds. | The game's mix is stereo (and Pro Logic II): a new mix. |
| Unlocks and cheats (made, 2026-10-16: `unlocks`, `cheats`, [mods.md](mods.md)) | Every rider, board and course open; the game's own cheat codes in a menu. | Changes the career. |
| Online multiplayer (steps 1-2 and the lobby made 2026-10-16, races with rollback 2026-10-17: `online`, [online.md](online.md)) | A lobby: players free riding the same mountain together, and joining races and events together (not split screen over the network). | Approved 2026-10-16: peer-to-peer over Matchbox, each player on their own career, no free-ride collisions. |
| Ultrawide HUD (made, 2026-10-16: `ultrawide-hud`, [mods.md](mods.md)) | The HUD within a chosen area (16:9 by default) and margin on 21:9 and wider, with `fill-window`. | `fill-window` puts the HUD's pieces at the window's very edges: where they go is a design choice. |
