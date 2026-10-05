# World objects and sound

The mountain's live objects (the ones that move, react or change the ride) and what the code says about where they come from; and the sound system's entry points, for Phase 5. Little here is ported.

## World objects

**The types** (`world_object_load`, `0x26DC00`): a u16 type, then a class per type, named by its allocation tag: 0 Debounce, 1 AnimObject, 2 AnimDelta, 3 AnimCombo, 4 AnimTeeter, 5 FlexBridge, 7 Counter, 8 Boost, 9 Fence, 10 Flag, 11 MeshAnim, 13 Particle, 14 Floating, 15 Conveyor, 16 Hide, 17 Object, 18 RailMan, 19 Restore, 20 FloatRail, 21 SpringRail, 22 DeadFade (6 and 12: none). Each constructor reads its fields from a stream (the stream object's vtable `+0x14`: read n bytes), e.g. AnimObject (`0x341748`, 0x6C bytes) 0x1C bytes. `0x26DAE8` reads a count and loads that many; its only caller, `0x26D918`, restores much of the game from the same stream (the race, stats, the camera, the AI, …) and is reached only indirectly: probably a saved state (restart or replay) rather than the world's definition. A live AnimObject in the race snapshot (vtable `0x490480`, at `0x5A403C` − 0x3C) starts `01 00 …` with 1/60 and 2.0 among its first 0x1C bytes; that pattern is in no ssb block kind (3, 6, 7, 8, 11, 13, 14, 15, 18, 20, 21, 22 searched) nor any other world, config or script file, so that stream is a saved state. The world defines them through its **scripts** ([scripts.md](scripts.md)): the native commands create every type.

**Modifier blocks** (`modifier_block_read`, `0x3531A0`; the shared base constructor `0x354DA0` reads three words and a flag, and a block if it's set): a 0x34-byte header, then by its flags: bit 0 a motion modifier by kind (1 and 2 SplineModifier, 3 PositionModifier, 4 ParentModifier, 5 RollerModifier, 6 MagnetModifier, 7 AvaSplineModifier); bit 1 UVScrollModifier; bit 2 TexFlipModifier; bit 3 (with kind 1) BoostModifier; then a list of particle modifiers (1 ParticleModifier, 2 DynamicParticleModifier, 3 HaloModifier) and a count of RailModifiers. The names (`0x48E240` on) also list SpringNodes, MultiSplineModifier, MultiParticle, ComboXform, MultiAnimMats, MultiNodes, NodeInsts, RailNode.

The cable cars run along a spline as a MultiSplineModifier makes them, swaying by their model's own animation ([scripts.md](scripts.md)).

## Sound

**Banks** (`0x285FD0`, from `data/config/banks.inf`, section `WORLD`): slots MAIN 0 (`zbxsfx.bnk`), BOARD 1 (`zboard.bnk`), MOUNTAIN 2, TRANSPORT 4, CROWD 5, AUX 6, TRICKY 7, LAND 10, SPUBOARD 0x10; then two streams (`0x28BAD0`, 3 and 0xC). `data/config/snow.inf` (a small script language mapping Slip, Dig, Lean, Board and Bend to each surface's board sounds) is never named in the executable: a leftover, not what the game runs. The other configs it reads: `crowd.inf`, `playlist.inf`, `mix.inf`, `speech.inf`, `music.inf`.

**Calls**: the sound object is `[gp+0x428]` (`0x28AEA8`). A sound is started through a stack of parameter frames (`+0x1F4` the top; volume 100, 0x7F and others) and `0x295350(sound, category, …)`, skipped while one of the category plays (`0x294D50`). The wall hit (`0x2986D0`) is the human player's only (`Rider+0x874` and `+0x87C`). Voice lines: `0x29FCA8` (a reaction's), `0x2A0000` (leaving a crash).

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x26DC00` | `world_object_load` | read | Above. |
| `0x26DAE8`, `0x26D918` | — | skim | A count of objects; the state restore. |
| `0x3531A0` | `modifier_block_read` | read | Above. |
| `0x354DA0` | — | read | The base constructor: three words, a flag, a modifier block. |
| `0x350AF8` | — | read | The instance pool: 0xB0-byte instances. |
| `0x285FD0` | — | read | The world's sound banks. |
| `0x28AEA8` | — | read | The sound object. |
| `0x2986D0` | — | read | The wall-hit sound. |
| `0x3A6838` | — | read | A SphereTree block's tree for object k (`+ k × 0x140`). |
| `0x3279E0` | `spheretree_test` | read | The rider's sphere tree against an instance's (`docs/formats/world.md` §9, type 3). |
| `0x32C878` | `spheretree_node_test` | read | One node, recursively: overlap, the children by mask, a leaf's contact. |
| `0x32D9F0` | `spheretree_masks` | read | A tree's child masks, unpacked into a cache (`0x32B0E8`). |
| `0x32F118` | — | read | The rider's collision query (vtable `0x48DF00`; `+0x34` the sphere-tree test `0x32F4F8`). |
