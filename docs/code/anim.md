# The animation system

See also `docs/formats/rider.md` §6 (the `.afl` format) and §9 (which clip plays when).

## Functions

| Address | Our name | Status | What it does |
|---|---|---|---|
| `0x311040` | — | read (earlier) | Channel lookup: a clip's curve block for a channel and segment. |
| `0x312DD0` | — | read (earlier) | Curve-block decompressor. |
| `0x312948` | — | read (earlier) | Curve sampler. |
| `0x30EFD8` | `anim_blend` | read | **The blender.** It takes the active instances (80 bytes each: +0 clip key, +8 layer, +0xC weight, +0x10 bone mask u64, +0x20 root offset, +0x30 root rotation, +0x40 mirror flag) and writes each bone's local translation (`Model+0x24`, 16 bytes per bone) and rotation (`Model+0x28`). Instances apply in layer order; a higher layer takes the bones in its mask, and the weights are renormalised (below 0.03 → 0, from 0.97 → 1). A clip's channels are routed to model parts by the byte at +4 of each pointer entry, the **part id** (0 the body, 1 the board bones, 2 the board flex, 7 morphs, others accessories), through the model's map at `Model+0x1C`. A part's morph weights come first (`Part+0x4C` of them). Then each bone takes 3 values for translation if its flags (`Bone+0x14`) have bit 0, and 3 for rotation if bit 1, at the bone's curve offset (`Model+0x20`). A **root bone** (parent −1) gets the instance's root rotation and offset: t' = R·t + offset, r' = R·r. A mirrored instance permutes and negates components by the bone's table (`Bone+0x18…+0x1B`) and its mirror partner (`Bone+0x16`), and scales translations by `Bone+0x40`. Rotations blend by normalised lerp with a sign fix, translations by lerp. A bone no instance drives gets its rest transform (`Bone+0x20`, `+0x30`). The rotation values are decoded to quaternions in VU0 macro code inside this function; see *Rotation decode* below. |
| `0x3122C0` | `anim_update` | read | Per-frame controller update: walks the controller's six layers (`Controller+0x50`, 8 bytes each) with `0x314140`, gathering up to 64 active instances (80 bytes each) into a stack list, then calls the blender with the model at `Controller+0x54`. |
| `0x312610` | `anim_play_id` | read | Starts a game anim id on a controller: `(blend, controller, id, flags)`. Asks the controller's mapping (vtable `+0x24`) for the anim index; 0x207 = none. A negative blend takes the record's default. Calls `anim_start_clip` with the clip key from `[gp+0xDA4] + 0x1030 + index·4`, and stores the result at `Controller + layer·4`. |
| `0x3112F0` | `anim_record` | read | `id · 28 + 0x446590`: the static anim record table. |
| `0x311438` | `anim_pick_variant` | read | `(map, id, style)`: the map gives `(i16 first, i16 count)` per id; variant records (12 bytes at `0x449560`: index, weight, style mask). One variant is taken as is; several are drawn at random (`0x317538`), weighted, among those whose mask covers the style. |
| `0x311C28` | `anim_start_clip` | read | Starts a clip on a layer track: key = `clip << 8 | bank`, the bank list at `[gp+0xD20]`. Copies the controller's state into the instance (+0x18 … +0x4C). Per-clip marker times from the bank (`clip record +0x10/+0x12`: first, count into a u16 table at `bank+0x10`, scaled by a float at gp−0x323C) go to `0x313798`. With a blend time it looks for an instance on the same layer to fade from (matching ids and parameters) and sets up the crossfade (`0x313738`). |
| `0x3127C8` | `anim_current_id` | read | `*(Controller + layer · 4)`: the id playing on a layer. |
| `0x104CF8` | `rider_anim_index` | read | The rider controller's mapping (vtable `0x458058`, `+0x24`): calls `anim_pick_variant(map at [gp+0xD24], id, style)`, the style from the rider (+0x364, or +0xCD8 of an owner at `Controller+0x64`). |
| `0x124788` | — | skim | Scripted animation with root motion (an event `param_4`): plays a clip by name key (`0x280248`, `0x312708`), applies the clip's root translation and rotation to `Rider+0x110` / `+0x120`. |
| `0x131428` | — | skim | A state step choosing anim 0x1C or 0x24 by whether |Rider+0x280| > 0.5, when layer 2 plays 0x1D/0x1E or 0x25/0x26. |

## Rotation decode

Read from the VU0 code in `anim_blend` and checked against the game's own output: the bone rotations it wrote to `Model+0x28` in a riding RAM snapshot (clip 35 at the instance's time) match this decode of the clip within 1.3° for every bone (mean 0.26°; the board root 0.43°). Our `afl::quaternion` is this rule.

For each of a bone's three values v:

1. n = v truncated to an integer; m = n − 1 when v ≤ 0, else n (the hardware's floor, off by one at exact non-positive integers, which the curves don't hit).
2. u = v − 2·(m >> 1), in [0, 2).
3. s = u·(2 − u), negated when m & 2.
4. c = √(1 − s²), negated when (m + 1) & 2.

The quaternion is (x, y, z, w) = (c₀, s₀·s₁·c₂, s₀·c₁, s₀·s₁·s₂). Two earlier readings were wrong: a cosine linear in v (mean error 16°: the port's riders leaned forward) and a half-circle reading that snapped at v = 2.

## Data

- **Anim records** `0x446590`, 28 bytes per game anim id: u32 kind, u32, u32, u32 layer, f32 default blend (s), u32, u32. See `docs/formats/rider.md` §9.
- **Variant records** `0x449560`, 12 bytes: u32 anim index, u32 weight, u32 style mask.
- **Runtime:** the id → variant map at `[gp+0xD24]`, the anim index → clip key table at `[gp+0xDA4] + 0x1030`, the bank list at `[gp+0xD20]`.
- **Model** (`RiderModel`): `+0x08` part count, `+0x0C` parts (0x58 bytes: +4 first bone, +8 first morph, +0xC channel bit, +0x10 bone mask, +0x38 bone records of 0x50 bytes, +0x44 bone count, +0x4C morph count), `+0x14` highest part id, `+0x1C` part id → part index, `+0x20` per-bone curve offsets, `+0x24` local translations, `+0x28` local rotations, `+0x2C` world transforms (0x20 per bone: position, rotation), `+0x3C` morph weights, `+0x140` scale (the character's size; 0.85 for Zoe), `+0x150` enabled-bone mask.
- **Layer track instance** (as seen in RAM for layer 2 while riding; not yet read in code): +0 anim id, +4 clip key (clip 35), +8 time (s), +0xC 1.0, +0x10 length (s), +0x14 speed, +0x18 count; a second sub-clip from +0x20: key (clip 36, a carve), time, ?, length; +0x60 root offset (0, 0, 0, 1), +0x70 root rotation, +0x90 probably the sub-clip weights. So the riding anim blends the straight clip with a lean clip on one layer; the weights come from `0x314140`, unread.
- **Controller** (allocated as `RiderAnim`, 0x70 bytes for a rider; built by `0x3115F8`): `+0x00…+0x14` the id per layer; `+0x18` a flag (1 after setup); `+0x30` and `+0x40` vectors copied into new instances; `+0x50` layer tracks (6 × 8 bytes); `+0x54` the model; `+0x58` vtable (`0x458058` for riders); `+0x60`, `+0x64` owners.
