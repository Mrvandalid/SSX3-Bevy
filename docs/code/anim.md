# The animation system

See also `docs/formats/rider.md` §6 (the `.afl` format) and §9 (which clip plays when).

**In the port:** `ssx3_ride::anim` picks a rider's clips from its board (`choose`, after each physics step, as the riding states do), steps them at the physics rate (`Anim::advance`) and poses the board bone (`Anim::board_root`, from `basic.afl` and `board_BindingsA.mpf`), which the touchdown tests ([physics.md](physics.md)); the race owns it, so the simulator and the viewer agree. The viewer copies each racer's anim, stepped on by the fixed step's overstep, and poses the whole model (`ssx3-game`, `rider::animate`). The port's own: `AIR_CLIP_AFTER` (the air clip only after 0.15 s in the air). A layer holds its motions as the game's track does (`anim_start_clip`): the new one fades in from 0 over its blend time while every one already there fades out on its own from its weight then (one already fading out keeps the shorter time left), each still playing, dropped at 0 (`anim_fade_step`, linear over the time left); the pose is their average by weight, newest first, each lerped in by its weight over the sum so far (`Clips`, `average`). Keeping only the last motion, as the port did before, made the pose jump when a motion started mid-crossfade (the board bone 13.9 → 25 cm in a tick after a fall-off). The flap layers (3–5, `rider_cloth_flap`) are the viewer's alone (`rider::flap_step`, with the pick in `ssx3_ride::anim::flap_pick`): they pose only the accessories.

## Functions

| Address | Our name | Status | What it does |
|---|---|---|---|
| `0x311040` | — | read (earlier) | Channel lookup: a clip's curve block for a channel and segment. |
| `0x312DD0` | — | read (earlier) | Curve-block decompressor. |
| `0x312948` | — | read (earlier) | Curve sampler. |
| `0x30EFD8` | `anim_blend` | read | **The blender.** It takes the active instances (80 bytes each: +0 clip key, +8 layer, +0xC weight, +0x10 bone mask u64, +0x20 root offset, +0x30 root rotation, +0x40 mirror flag) and writes each bone's local translation (`Model+0x24`, 16 bytes per bone) and rotation (`Model+0x28`). Instances come highest layer first. Per group of bones (split as instances' masks differ), a layer's instances average by weight, and a layer covers what lies below by its summed weight: each instance lerps the bone toward its value by (1 − c)·w / (the layer's weight so far, its own included), c being the coverage of the layers above (after a layer, c ← c + (1 − c)·its sum, at most 1); factors below 0.03 count as 0 and from 0.97 as 1. So two layers give c·upper + (1 − c)·lower. The blender's layer is the track's through the table at `0x48D178`: track layer 0 → 3, 1 → 2, 2 → 1, 3–5 → 0, so a track-1 anim (the grab overlays) lies over track 2 (riding, air, grabs) and the cloth's tracks 3–5 lie under both. Instances with weight under 0.03 are skipped. An instance's bones: its clip's parts' bones ∩ the model's mask (`+0x150`, and `+0x158` when asked) ∩ its own mask (the anim variants' masks are all bones in a race). A clip's channels are routed to model parts by the byte at +4 of each pointer entry, the **part id** (0 the body, 1 the board bones, 2 the board flex, 7 morphs, others accessories), through the model's map at `Model+0x1C`. A part's morph weights come first (`Part+0x4C` of them). Then each bone takes 3 values for translation if its flags (`Bone+0x14`) have bit 0, and 3 for rotation if bit 1, at the bone's curve offset (`Model+0x20`). A **root bone** (parent −1) gets the instance's root rotation and offset: t' = R·t + offset, r' = R·r. A mirrored instance (`+0x40`) reads each bone's channels from its mirror partner's curve offset (`Bone+0x16`), scales the translation by the bone's own `Bone+0x40`, and rebuilds the rotation from the bone's table (`Bone+0x18…+0x1B`: entry k < 4 takes component k, k ≥ 4 component k − 4 negated), before the root transform (`docs/formats/rider.md` §6). Rotations blend by normalised lerp with a sign fix, translations by lerp. A bone no instance drives gets its rest transform (`Bone+0x20`, `+0x30`). The rotation values are decoded to quaternions in VU0 macro code inside this function; see *Rotation decode* below. |
| `0x3122C0` | `anim_update` | read | Per-frame controller update: walks the controller's six layers (`Controller+0x50`, 8 bytes each) with `0x314140`, gathering up to 64 active instances (80 bytes each) into a stack list, then calls the blender with the model at `Controller+0x54`. |
| `0x312610` | `anim_play_id` | read | Starts a game anim id on a controller: `(blend, controller, id, flags)`. Asks the controller's mapping (vtable `+0x24`) for the anim index; 0x207 = none. A negative blend takes the record's default. Calls `anim_start_clip` with the clip key from `[gp+0xDA4] + 0x1030 + index·4`, and stores the result at `Controller + layer·4`. |
| `0x3112F0` | `anim_record` | read | `id · 28 + 0x446590`: the static anim record table. |
| `0x311438` | `anim_pick_variant` | read | `(map, id, style)`: the map gives `(i16 first, i16 count)` per id; variant records (12 bytes at `0x449560`: index, weight, style mask). One variant is taken as is; several are drawn at random (`0x317538`), weighted, among those whose mask covers the style. |
| `0x311C28` | `anim_start_clip` | read | Starts a clip on a layer track: key = `clip << 8 | bank`, the bank list at `[gp+0xD20]`. Copies the controller's state into the instance (+0x18 … +0x4C). Per-clip markers from the bank (`clip record +0x10/+0x12`: first, count into the marker table at `bank+0x10`, 4 bytes each; the u16 frame × 1/30) go to `anim_add_marker` (`0x313798`), the i-th as bit i. With a blend time it looks for an instance on the same layer to fade from (matching ids and parameters) and sets up the crossfade (`0x313738`). |
| `0x3127C8` | `anim_current_id` | read | `*(Controller + layer · 4)`: the id playing on a layer. |
| `0x104CF8` | `rider_anim_index` | read | The rider controller's mapping (vtable `0x458058`, `+0x24`): calls `anim_pick_variant(map at [gp+0xD24], id, style)`, the style from the rider (+0x364, or +0xCD8 of an owner at `Controller+0x64`). |
| `0x311810` | `anim_current_category` | read | The record's first word (+0) for the id playing on a layer; 0 if none. |
| `0x314140` | `anim_track_instances` | read | Turns a layer track's instances (0xC8 bytes each, the next at +0xC8) into the blender's 80-byte instances. A track instance holds up to three **sub-clips** of 28 bytes from +4: +0 clip key, +4 time (s), +0xC length (s), +0x10 weight, +0x14 active. Each active sub-clip becomes one blender instance: key, time, layer (+0x84), weight (`anim_sub_weight`), bone mask (+0x88), root offset (+0x60), root rotation (+0x70), mirror flag (+0x80). |
| `0x313A98` | `anim_sub_weight` | read | A sub-clip's weight: the instance's weight (+0x94) × the sub-clip's, capped near the start by time / fade-in (+0xA8) and near the end by (length − time) / fade-out (+0xA4). |
| `0x314240`, `0x3142B0` | — | read | A new track instance with sub-clip 0 set: key, time, loop flag (1 from `0x3142B0`, used for update kind 2; 0 from `0x314240`). |
| `0x313978`, `0x313A18`, `0x313A50`, `0x313A68` | — | read (by use) | Set a sub-clip's key, time, weight and loop flag: `(instance, sub, …)`. |
| `0x3132D8`, `0x313528`, `0x314320` | — | skim | Advance sub-clip 0's time (wrapping when it loops); whether the instance has run out; remove an instance from its track. |
| `0x312388` | `anim_pose_once` | read | Plays one anim at a given time on a scratch track and copies out its blender instances (setup uses it to pose the riding clip at time 0). |
| `0x3136D0` | `anim_track_at_end` | read | A sub-clip reaching its end: sets the instance's `+0xC0` and the bits of markers flagged to fire there. The instance stays, holding its last frame. |
| `0x313738`, `0x313748` | — | read | Set an instance's weight goal and time `(goal, time, instance)`; fade an instance out `(time, instance)`: goal 0 and the fade-out flag, over `time`, or over what's left when it was already fading out and that's shorter. |
| `0x313528` | `anim_fade_step` | read | Moves the instance's weight (`+0x94`) toward its goal (`+0x98`) over the time left (`+0x9C`); true when a fade-out (`+0xA0`) completes, and the caller removes the instance (`anim_remove_instance`, `0x314320`). |
| `0x312810` | `anim_layer_at_end` | read | The `+0xC0` flag of a layer's newest instance. |
| `0x3124B8` | `anim_length` | read | An anim id's clip length: (frames − 1) / 30. |
| `0x313798` | `anim_add_marker` | read | `(instance, bit, time)`: links a marker (bit, flag, time, next) onto the instance's list at `+0xAC`. |
| `0x3132D8` | `anim_track_advance` | read | Advances a sub-clip's time by its rate (+0xC) × the instance's playback rate (`+0x90`) × the step: held at 0 and the length unless looping (then wrapped), marking it finished at an end. For sub-clip 0, each marker the time passes (forward: after the old time, up to the new; backward the same way round) sets its bit in `+0xB0` (all passed since the start) and `+0xB8` (this step); the game tests them with `0x1446A0`. |
| `0x1036A0` | `rider_anim_update_kind` | read | Per frame, for each of a rider's track instances: switches on its record's **update kind** (+4) to one of 16 handlers (*Update kinds* below). |
| `0x103CC8` | `anim_kind_lean3` | read | A three-clip lean blend (*Update kinds*). |
| `0x103E28` | `anim_kind_lean5` | read | A five-clip lean blend (*Update kinds*). |
| `0x104110`, `0x104178`, `0x104238`, `0x1042A8`, `0x1046B0` | — | read | The handlers for update kinds 3, 4, 5, 6 and 15: each picks the clips by anim id and the blend parameter from the rider, then calls a lean blend. |
| `0x124788` | — | skim | Scripted animation with root motion (an event `param_4`): plays a clip by name key (`0x280248`, `0x312708`), applies the clip's root translation and rotation to `Rider+0x110` / `+0x120`. |
| `0x131428` | — | skim | A state step choosing anim 0x1C or 0x24 by whether |Rider+0x280| > 0.5, when layer 2 plays 0x1D/0x1E or 0x25/0x26. |
| `0x103918` | `rider_anim_end` | read | The controller's callback when a layer's anim plays out, by its record's end behaviour (+8): 0 the instance goes (`0x104CA0`, the layer's id 0x1B6, none); 1 straight on to 0x11F (`0x104A40`); 2 the spin table (`0x104A60`); 3 straight on to 5 (`0x104B78`); 4 crossfade to 5 (`0x104C18`); 5 crossfade to 0x11F, or 0x1B4 with the owner `+0x64` set (`0x104B48`); 6 crossfade by the anim: 0x45 → 0x14, 0x46 → 0x13, else 0x12 (`0x104C38`); 7 straight on to 3 (`0x104B98`); 8 straight on to 0x13 (`0x104BB8`); 9 crossfade to 0x1C when the rider's `+0x330` is 1, else 0x24 (`0x104BD8`); 10 crossfade to 0x1B2 (`0x104C80`). The new id becomes the layer's. |
| `0x104A60` | — | read | End behaviour 2: 0x10D, 0x116, 0x11B → 0x121; 0x10E, 0x117, 0x11C → 0x122; 0x10F, 0x11D → 0x123; 0x110, 0x118, 0x119, 0x11E → 0x124; 0x111–0x114 → 0x125–0x128; any other id: none (0x1B6), the instance left as it is. |
| `0x104A40`, `0x104B48`, `0x104B78`, `0x104B98`, `0x104BB8`, `0x104BD8`, `0x104C18`, `0x104C38`, `0x104C80`, `0x104CA0` | — | read | The end behaviours' handlers (above): `0x312840` swaps the instance, `0x3128F8` crossfades. |
| `0x103AA0` | `anim_marker_sounds` | read | For a track instance: each marker of its clip passed this step whose word has bit 0x8000 is cleared and sounds (`rider_anim_sound` with the low 15 bits). |
| `0x104CC8` | `rider_anim_sound` | read | With a rider owner (`+0x60`), `0x289840(audio, rider, id)`. |
| `0x104D38`, `0x104D50` | `anim_set_owner_rider`, `anim_set_owner_object` | read | The controller's owner: a rider (`+0x60`, the model `Rider+0x780`) or another object (`+0x64`, its model at `+0x08`). |
| `0x104D68`, `0x104DE0` | — | skim | The controller to and from a stream: 0x50 bytes and its six layer tracks. |
| `0x1048C0`, `0x104940`, `0x1049C0` | — | read | Update kinds 0, 1 and 2 (the same code): the sub-clip advances by the step × 1/60 (`0x3132D8`); the instance goes when that reports it, or when its fade-out completes (`0x313528`). |
| `0x103FF8`, `0x1045B8` | `anim_kind_once_then_loop`, — | read (earlier) | Update kind 12 (*Update kinds*). |
| `0x104358`, `0x1043F8`, `0x1045D8` | `anim_kind_prewind`, `anim_kind_tilt`, `anim_kind_gate_rock` | read (earlier) | Update kinds 7, 11 and 8 (*Update kinds*). |
| `0x12B280` | `riders_load_anims` | read | The race's anim bank: `data/char/anm.big\|data/char/basic.afl` as an `AdfDataSource`, bank 0 in `[gp+0xD20]`, registered in the index table `[gp+0xDA4]`; `0x12B200` frees it. |

## Update kinds

An anim record's second word (+4) says how its track instance is updated each frame (`rider_anim_update_kind`). Kinds 0–2 play one clip (0 `0x1048C0` and 2 `0x1049C0` advance it by the step and end the instance when it has played out; kind 2's instance loops); 3–6 and 15 blend clips by a rider value; 1 (`0x104940`) like 0; 7 (`anim_kind_prewind`, `0x104358`) holds its clip at the prewind's size (max of |`Rider+0x2A4`|, |`+0x2B0`|) × its length: the crouch's prewind poses; 11 (`anim_kind_tilt`, `0x1043F8`) holds its clip at m × its length under a looping second clip by the anim (indices 0xA5–0xAC) weighing 0.75m + 0.25, m the larger air tilt share (`+0x28C`, `+0x298`): the air state's tilts; 12 (`0x1045B8` → `anim_kind_once_then_loop`, `0x103FF8`) plays index 0x89 (clip 115) once, then index 0x8A (clip 116) looping: the air idle, anim 0x11F; 8 (`anim_kind_gate_rock`, `0x1045D8`) holds its clip at the gate's rock (`machine+0x2A0`) × its length (anim 0, [physics.md](physics.md), *The start gate*); 9 (`anim_kind_handplant`, `0x104660`) and 10 (`anim_kind_pose`, `0x1042E0`) take one of two clips by a value's sign, scrubbed by its size ([stalls.md](stalls.md), [rails.md](rails.md)); 13 and 14 (`0x1047F0`, `0x104728`) are the presses' ([presses.md](presses.md)). A kind-0 instance at its end isn't removed: it holds its last frame until replaced ([tricks.md](tricks.md), *The air state's anims*). The clips are given as anim indices, which the runtime index → clip table (`[gp+0xDA4] + 0x1030`) turns into clips; in a race it maps index 5 → clip 35, 6 → 38, 7 → 39, 8 → 36, 9 → 37.

**Five-clip lean blend** (`anim_kind_lean5`, kind 4). The clips are, from hard negative to hard positive, (c₀, c₁, c₂, c₃, c₄), and p is the blend value, −1 to 1. Two neighbours play at a time:

| p | sub-clip 0 | sub-clip 1 | sub-clip 0's weight |
|---|---|---|---|
| above 0.5 | c₄ | c₃ | 2(p − 0.5) |
| (0, 0.5] | c₃ | c₂ | 2p |
| (−0.5, 0] | c₂ | c₁ | 2p + 1 |
| −0.5 or below | c₁ | c₀ | 2(p + 1) |

Sub-clip 1 weighs the rest. Sub-clip 0 loops and its time advances; when its clip changes, the time is rescaled to keep the phase (new length × time / old length). Sub-clip 1's time is set to the same phase of its own length. A clip's length is its frame count less one, over 30.

Kind 4's handler (`0x104178`) takes p = `Rider+0x1FC`, negated when `Rider+0x320` is set (goofy), and the clips by anim id: id 6 → indices (14, 13, 10, 11, 12); 8 → (22, 21, 18, 19, 20); 14 → (32, 31, 27, 29, 30); 15 → (32, 31, 28, 29, 30); any other (id 5, riding) → (9, 8, 5, 6, 7), which are clips 37, 36, 35, 38, 39.

**Three-clip lean blend** (`anim_kind_lean3`), with (negative, centre, positive): sub-clip 0 is the centre, weight 1 − |p|; sub-clip 1 is the positive clip if p > 0, else the negative one, weight |p|. Times as above. Its callers:

- Kind 3 (`0x104110`): p = `+0x1FC` (negated if goofy); id 7 → indices (17, 15, 16), id 10 → (26, 23, 25), others → (26, 24, 25).
- Kind 5 (`0x104238`): p = `+0x238` (negated if goofy), same clip choice as kind 3.
- Kind 6 (`0x1042A8`): p = `+0x214`, negated unless goofy.
- Kind 15 (`0x1046B0`): p = clamp(2·`+0x274` − 1, −1, 1).

The RAM snapshots agree. Riding straight, layer 2 plays id 5 as clip 35 at weight 1 with clip 36 at weight 0. In a left turn just after a jump, id 9 (kind 3) plays clip 55 at weight 1 with p = −1.

## Rotation decode

Read from the VU0 code in `anim_blend` and checked against the game's own output: the bone rotations it wrote to `Model+0x28` in a riding RAM snapshot (clip 35 at the instance's time) match this decode of the clip within 1.3° for every bone (mean 0.26°; the board root 0.43°). Our `afl::quaternion` is this rule.

For each of a bone's three values v:

1. n = v truncated to an integer; m = n − 1 when v ≤ 0, else n (the hardware's floor, off by one at exact non-positive integers, which the curves don't hit).
2. u = v − 2·(m >> 1), in [0, 2).
3. s = u·(2 − u), negated when m & 2.
4. c = √(1 − s²), negated when (m + 1) & 2.

The quaternion is (x, y, z, w) = (c₀, s₀·s₁·c₂, s₀·c₁, s₀·s₁·s₂). Two earlier readings were wrong: a cosine linear in v (mean error 16°: the port's riders leaned forward) and a half-circle reading that snapped at v = 2.

## Data

- **Anim records** `0x446590`, 28 bytes per game anim id: u32 category (+0: 7 for riding, 10 for landings, read by `anim_current_category`), u32 update kind (+4, *Update kinds*), u32 **end behaviour** (+8, below), u32 layer, f32 default blend (s), u32, u32. See `docs/formats/rider.md` §9.

**End behaviours** (`0x103918`, the controller's callback when a layer's anim plays out; record +8): 0 the instance goes; 1 straight on to anim 0x11F (the air idle; `0x312840` swaps the instance keeping its weight); 2 straight on by a table at `0x4565E0` (spin starts 0x10D–0x114 → turning loops 0x121–0x128, and the other takeoffs likewise); 3 straight on to 5 (riding); 4 crossfade to 5 (`0x3128F8`: the old instance's markers all fire, the new one fades in by its blend; flourishes, landings); 5 crossfade to 0x11F, or 0x1B4 with the controller's `+0x64` set (grabs); 6–10 others (0x12 or by id, 3, 0x13, by `Rider+0x330`, 0x1B2). With one set (or an update kind other than 0), `anim_start_clip` flags the instance (`0x313800`, 0x3F).
- **Variant records** `0x449560`, 12 bytes: u32 anim index, u32 weight, u32 style mask.
- **Runtime:** the id → variant map at `[gp+0xD24]`, the anim index → clip key table at `[gp+0xDA4] + 0x1030`, the bank list at `[gp+0xD20]`.
- **Model** (`RiderModel`): `+0x08` part count, `+0x0C` parts (0x58 bytes: +4 first bone, +8 first morph, +0xC channel bit, +0x10 bone mask, +0x38 bone records of 0x50 bytes, +0x44 bone count, +0x4C morph count), `+0x14` highest part id, `+0x1C` part id → part index, `+0x20` per-bone curve offsets, `+0x24` local translations, `+0x28` local rotations, `+0x2C` world transforms (0x20 per bone: position, rotation), `+0x3C` morph weights, `+0x140` scale (the character's size; 0.85 for Zoe), `+0x150` enabled-bone mask.
- **Layer track instance** (0xC8 bytes; `anim_track_instances`): +0 anim id; three sub-clips of 28 bytes from +4 (key, time, ?, length, weight, active); +0x60 root offset, +0x70 root rotation, +0x80 mirror flag, +0x84 layer, +0x88 bone mask, +0x90 playback rate (`rider_cloth_flap` sets it for layers 3–5), +0x94 weight, +0xA4 fade-out, +0xA8 fade-in, +0xC8 the next instance. Layer tracks hang off `Controller+0x50` as (count, first) pairs.
- **Controller** (allocated as `RiderAnim`, 0x70 bytes for a rider; built by `0x3115F8`): `+0x00…+0x14` the id per layer; `+0x18` a flag (1 after setup); `+0x30` and `+0x40` vectors copied into new instances; `+0x50` layer tracks (6 × 8 bytes); `+0x54` the model; `+0x58` vtable (`0x458058` for riders); `+0x60`, `+0x64` owners.
