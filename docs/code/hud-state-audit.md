# HUD countdown and visibility audit

PAL `SLES_516.97`, source rechecked 2026-10-10. All three claims in
*The HUD, open points (audit 2026-10-09)* are incorrect deviation entries.
The existing port implements these rules; no behavior changes are needed.

## Countdown

`hud_draw` starts at `0x1EC440`. `0x1F0228` is an interior instruction
address in its Uber-hint section, not a standalone function or the countdown.
The full draw exceeds the decompiler's practical limit; its relevant
disassembly was read instead.

At `0x1F0A80`–`0x1F0AD0`, the draw loads `race+0x1C`, skips the countdown
when it is nonpositive, divides the positive tick count by 60 using signed
`div`, then obtains the remainder with `mfhi` and quotient with `mflo`.
The digit is quotient plus one iff the remainder is nonzero. Its share is
the remainder converted to float and multiplied by gp−0x5590. Thus it is
`ticks % 60` times `0.016666668`, exactly the port's formula. There is no
replacement of a zero remainder with 60. As ticks decrease, this share
decreases to zero, then wraps to 59/60: at 120 ticks digit 2 is transparent
with share zero; at 119 ticks digit 2 has share 59/60. A claim that the
digit's share must instead run from 1 through 1/60 would change the game.

At `0x1F0AE0`–`0x1F0B20`, alpha is share × 10 below 0.1,
`1 − (share − 0.6) × 1.6666666` above 0.6, otherwise 1. Size at
`0x1F0B68`–`0x1F0B90` is `share × 0.6 + 0.4`.
The gp words were read directly from the main checkout's ELF:

| Address | Bits | Exact Rust float | Use |
|---|---|---|---|
| `0x49D4E0` | `0x3C888889` | `0.016666668` | tick fraction |
| `0x49D4E4` | `0x3DCCCCCD` | `0.1` | low-share fade threshold |
| `0x49D4E8` | `0x3F19999A` | `0.6` | high-share fade threshold |
| `0x49D4EC` | `0x3FD55555` | `1.6666666` | high-share fade rate |
| `0x49D4F0` | `0x3F19999A` | `0.6` | size gain |
| `0x49D4F4` | `0x3ECCCCCD` | `0.4` | base size |

## Race over and big messages

`hud_update` (`0x1EA978`) calls `race_over` at `0x1EB964`. The predicate
(`0x12A250`, re-read) returns true when every player rider's finish timer
`+0x470` is nonnegative (also true with no player riders). On true,
`0x1EB970` loads `0x17` into the upper half of a register: **`0x170000`**,
not `0x70000`. `0x1EB974`–`0x1EB97C` masks HUD flags with that register.
The finish/icon bit `0x100000` remains alongside the song/message bits.
This is the port's existing `flags::AFTER_RACE`.

At `0x1EC1C4`–`0x1EC1E4`, the same update compares the big-message ID
`HUD+0x3C4` with `0x50` (none). With any other ID, it masks the flags with
`0xFFEFFFFF`, explicitly clearing finish/icon bit `0x100000`. The rule
applies to GO as well as other big messages. The view masks are combined
with HUD flags in the draw at `0x1ECB4C`–`0x1ECB64`, then that bit gates
finished/time-up displays; the trick-icon branches use the same view flag.
The port's existing post-view-update clear is therefore source-backed.

Shared documentation corrections: remove the entire three-claim deviation
row; correct `ui.md`'s countdown prose to the remainder/wrap rule and its
race-over prose to include the finish/icon flag; add the explicit big-message
suppression rule. These are catalogue corrections, not removed stand-ins.

Validation: all 48 existing `ssx3-hud` tests pass with `SSX3_EXTRACTED`
pointing to the main checkout's extracted data, so the retail drawing tests
run rather than skip. HUD all-target clippy and `git diff --check` also pass.
No Bevy build or new implementation-mirroring tests were needed.
