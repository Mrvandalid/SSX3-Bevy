# VU microcode

Disassembler: `ssx3_formats::vu`; `ssx3-extract vu-programs <SLES_516.97>` lists the executable's microprograms and `ssx3-extract vu-dis <SLES_516.97> <mpg-address>` disassembles one. The encoding comes from ps2tek's VU pages (israpps.github.io/ps2tek, *VU Instruction Set*, *VIF Commands*). It is verified by every upload in the executable decoding with no unknown instruction, and every branch landing inside its own program.

## Where the code is

The game's microcode sits in the executable's data as VIF `MPG` packets ready to send down VIF1:

| Word | Meaning |
|---|---|
| `0x4A` in bits 30–24 | `MPG`: bits 23–16 the pair count (0 means 256), bits 15–0 the micro-memory address in pairs |
| then | the pairs, 8 bytes each |

A program longer than 256 pairs is a run of `MPG` packets with a VIFcode or two between them, each loading the next 256 pairs. `vu::programs` joins them. A VIF `MSCAL` (`0x14`, address in pairs in bits 15–0) starts a program at a pair; `MSCNT` (`0x17`) continues where the last one stopped.

The R register (`RINIT`, `RGET`, `RNEXT`, `RXOR`) holds a 23-bit mantissa read as a float in [1, 2). Sony's *VU User's Manual* describes the random unit's sequence as the M-series x²³ + x⁵ + 1. PCSX2 and Play! (written independently) both step it by shifting left and feeding bits 22 and 4 back into bit 0, which runs through all 2²³ − 1 nonzero states; a zero seed stays zero. ps2tek doesn't cover it. The unofficial *VU Instruction Manual* (lukasz.dk) leaves the operation blank.

Flags: an FMAC instruction's MAC flags land four cycles after it issues, and `FMAND`/`FMEQ` read them as they are then (ps2tek *VU Registers*). Programs space a flag test four pairs after the instruction it tests.

The retail PAL executable holds 7 programs, all loaded at pair 0. Each sits behind a DMA `RET` tag 0x24 bytes before its first `MPG`. The renderer `CALL`s a program when a render state of its kind comes up (`renderer_set_state` `0x3636E8` → `0x364798`; kind = state bits 6–9, jump table `0x4919B0`), then sends that kind's constants:

| First `MPG` | Pairs | Ends (E bits) | Loaded for | Known use |
|---|---|---|---|---|
| `0x42E1B4` | 1,172 | 15 | kind 1 | |
| `0x4306A4` | 2,005 | 7 | kind 2 | |
| `0x4345B4` | 576 | 9 | kinds 6, 7 | |
| `0x4357F4` | 1,985 | 13 | kind 3 | models: entries 1102 and 1113 (the mesh's packets, first and second pass), the UV routines 369, 381, 413, 1664 and the ST rewrite 1644 (`docs/code/render.md`, *Which VU1 entry draws what*, *Models: the environment pass*); strips: 599 (`gfx_draw_strip`), 1856/1857 the board trails and the wake (below) |
| `0x439664` | 804 | 9 | kind 4 | particles: routine 0 the emitters, routine 162 the dynamic emitters, routine 320 the tinted dynamic emitters (the slides' dust; 482 its variant for another flag) (`docs/code/scripts.md`, *Particles*, *Slides*), routine 652 the terrain's sparkles (`docs/code/render.md`, *Sparkles*) |
| `0x43B014` | 275 | 2 | kind 5 | the falling snow: routine 0 the small flakes, routine 129 the large faint ones (`docs/code/effects.md`, *Snowfall*); its GIF tags unpacked to VU 25 and 521 after the program |
| `0x43B934` | 488 | 17 | VU0 (`0x390DF8`, VIF0) | |

Some begin with a jump table: pairs 0, 2, 4, … each hold a `B` to a routine, so `MSCAL` 0, 2, 4, … pick one.

## Pairs

Each pair is two little-endian words: the **lower** instruction first, then the **upper**. Both run in the same cycle.

The upper word's top bits are flags:

| Bit | Flag | Meaning |
|---|---|---|
| 31 | I | the lower word is a float loaded into the I register (`loi`), not an instruction |
| 30 | E | end: the program stops after the next pair |
| 29 | M | (VU0) end of a `COP2` interlock |
| 28 | D | debug break |
| 27 | T | debug halt |

## Upper instructions (FMAC)

Fields: `dest` bits 24–21 (x 8, y 4, z 2, w 1), `ft` 20–16, `fs` 15–11, `fd` 10–6, opcode 5–0. Broadcast forms take the component from bits 1–0 (x, y, z, w).

| Opcode | Instruction |
|---|---|
| `0x00–0x1B` | `ADDbc`, `SUBbc`, `MADDbc`, `MSUBbc`, `MAXbc`, `MINIbc`, `MULbc` (four each) |
| `0x1C–0x27` | `MULq`, `MAXi`, `MULi`, `MINIi`, `ADDq`, `MADDq`, `ADDi`, `MADDi`, `SUBq`, `MSUBq`, `SUBi`, `MSUBi` |
| `0x28–0x2F` | `ADD`, `MADD`, `MUL`, `MAX`, `SUB`, `MSUB`, `OPMSUB`, `MINI` |
| `0x3C–0x3F` | special: second opcode `(bits 10–6) << 2 \| bits 1–0` |

Special: `0x00–0x0F` `ADDAbc`, `SUBAbc`, `MADDAbc`, `MSUBAbc`; `0x10–0x13` `ITOF0/4/12/15`; `0x14–0x17` `FTOI0/4/12/15`; `0x18–0x1B` `MULAbc`; `0x1C` `MULAq`, `0x1D` `ABS`, `0x1E` `MULAi`, `0x1F` `CLIP`; `0x20–0x27` `ADDAq`, `MADDAq`, `ADDAi`, `MADDAi`, `SUBAq`, `MSUBAq`, `SUBAi`, `MSUBAi`; `0x28` `ADDA`, `0x29` `MADDA`, `0x2A` `MULA`, `0x2C` `SUBA`, `0x2D` `MSUBA`, `0x2E` `OPMULA`, `0x2F` `NOP`. The usual upper NOP is `0x000002FF`.

## Lower instructions

Opcode bits 31–25. Fields: `dest` 24–21, `it`/`ft` 20–16, `is`/`fs` 15–11, `id`/`fd` 10–6; `fsf` (a component of fs) 22–21 and `ftf` 24–23; `imm11` 10–0, signed.

| Opcode | Instruction |
|---|---|
| `0x00`, `0x01` | `LQ`, `SQ` (address `imm11 + vi` in quadwords) |
| `0x04`, `0x05` | `ILW`, `ISW` |
| `0x08`, `0x09` | `IADDIU`, `ISUBIU`: imm15 = bits 24–21 above bits 10–0 |
| `0x10–0x13` | `FCEQ`, `FCSET`, `FCAND`, `FCOR` (24-bit immediate) |
| `0x14–0x17` | `FSEQ`, `FSSET`, `FSAND`, `FSOR`: imm12 = bit 21 above bits 10–0 |
| `0x18`, `0x1A`, `0x1B`, `0x1C` | `FMEQ`, `FMAND`, `FMOR`, `FCGET` |
| `0x20`, `0x21` | `B`, `BAL` |
| `0x24`, `0x25` | `JR`, `JALR` |
| `0x28`, `0x29`, `0x2C–0x2F` | `IBEQ`, `IBNE`, `IBLTZ`, `IBGTZ`, `IBLEZ`, `IBGEZ` |
| `0x40` | the integer and special group, by bits 5–0 |

Branches go to `pc + 1 + imm11` in pairs, and wrap at 2,048 (VU1's 16 KB). The program at `0x4357F4` relies on the wrap: pair 1,916 branches to 2,647, which is pair 599.

Group `0x40`: `0x30` `IADD`, `0x31` `ISUB`, `0x32` `IADDI` (imm5 in bits 10–6), `0x34` `IAND`, `0x35` `IOR`; `0x3C–0x3F` special, second opcode as above:

| Second opcode | Instruction |
|---|---|
| `0x30`, `0x31` | `MOVE`, `MR32` |
| `0x34–0x37` | `LQI`, `SQI`, `LQD`, `SQD` |
| `0x38–0x3B` | `DIV`, `SQRT`, `RSQRT`, `WAITQ` |
| `0x3C–0x3F` | `MTIR`, `MFIR`, `ILWR`, `ISWR` |
| `0x40–0x43` | `RNEXT`, `RGET`, `RINIT`, `RXOR` |
| `0x64` | `MFP` |
| `0x68`, `0x69` | `XTOP`, `XITOP` |
| `0x6C` | `XGKICK` |
| `0x70–0x76` | `ESADD`, `ERSADD`, `ELENG`, `ERLENG`, `EATANxy`, `EATANxz`, `ESUM` |
| `0x78–0x7E` | `ESQRT`, `ERSQRT`, `ERCPR`, `WAITP`, `ESIN`, `EATAN`, `EEXP` |

The usual lower NOP is `0x8000033C` (`MOVE` with no components, ps2tek's encoding).

## Routines read for the effects

Read 2026-10-12 from `vu-dis` listings, for the rendering rows of [deviations.md](../deviations.md).

**Kind 3, pairs 1857–1916: the trails' and the wake's strip pair.** The batch's header at TOP + 1 holds (the second strip's offset in x, the section count in y, the fade step in z, the fade start in w). It copies the first strip's vertices (3 qwords each: ST/Q, RGBA as integers, XYZ) out to TOP + 219, then interleaves it with the second into TOP + 2: a₀ b₀ a₁ b₁ …, multiplying **only the alpha** (the colour qword's w: `ITOF0`, × clamp(start + k × step, 0, 1), `FTOI0`) of each pair; R, G and B pass as they are. It doubles the count in the header and branches to 599, the strip routine. So a flat pass (PRIM 4, the trails' footprint with start and step 0) draws in the last vertex's colour with alpha 0: the trails' first three passes write the frame's alpha (and Z) only through their registers, never a colour (`docs/code/render.md`, *The board trails*).

**Kind 3, pairs 413–444: the environment coordinates.** Per vertex the normal (`ITOF15` of the V3-16 at positions + 2n) through the x and y columns of VU 10–12 plus VU 13's (`MULAX`/`MADDAY`/`MADDAZ`/`MADDW`), stored `FTOI12` into the UV slot; pairs 1644–1663 read the slot back (`ITOF12`), set z and w to 1 and multiply all four by the first pass's Q (the output's `+0x03` w), over the ST of the packet the first pass built.

**Kind 4, pairs 652–803: the sparkles.** As [render.md](../code/render.md) (*Sparkles*); its light direction takes VU 2, which for a kind-4 state set after another kind is the guard band's clip matrix (`0x364798`).

