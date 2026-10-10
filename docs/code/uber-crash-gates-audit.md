# Uber-grind crash eligibility

`air_touchdown` (`0x139C88`) crashes category 0x14 before marker 2 and category 0x15 before marker 3. Query `0x1446A0` tests the requested bit in instance `+0xB0`. Constructor `0x313230` clears that mask; `anim_start_clip` (`0x311C28`) registers marker ordinals through `anim_add_marker` (`0x313798`). The retail `basic.afl` end clips 354/363/372/381 each have three markers, so bit 3 stays clear. Their end state leaves at marker 0; every represented phase-2 touchdown now selects 0x169 until that handover.

All 32 executable records 0xD5–0xF4 have category 0x15. `rider_hit_wall` (`0x105D98`) treats categories 0x14/0x15 as Uber without a marker gate; all represented grind phases now use that classification, retaining physics/contact gates and random ordering.

Tests cover end handover, airborne zero-speed floor hits without random draws, and ground/nonfloor rejection. Root runs literals and traces.

## Every phase (2026-10-10)

Re-read `air_touchdown` (`0x139C88`): the category test (`anim_current_category` on layer 2) comes ahead of the upside-down, grab and pitch checks and of the board press, and a category 0x15 anim without marker 3 crashes 0x169 with no random draw. In `basic.afl` the Uber grind starts (347–350, 356–359, 365–368, 374–377) have at most two marker entries, the holds (351, 360, 369, 378) and the held poses none, the ends three: no Uber grind anim ever sets bit 3, so a touchdown in any phase of the state crashes. Ported: `Tricks::touch_down` crashes 0x169 while `uber_grind` is set, whatever its phase. Metro City 6887 (a Butt Stand held off the rail's end, the hold 0xE9 on layer 2) now crashes on the game's tick.

Off the rail the model still faces across it: the anims' root turn lasts until `rail_off_stance` or `rider_crash` turns it back, so `Board::rail_model_heading` follows the kept grind stance (`grind_kept`) as well as the rail's. The pose off the rail's end in an Uber grind went from 37 cm to 0.5 cm off the game's bones.
