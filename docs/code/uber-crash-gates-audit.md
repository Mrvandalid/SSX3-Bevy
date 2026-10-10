# Uber-grind crash eligibility

`air_touchdown` (`0x139C88`) crashes category 0x14 before marker 2 and category 0x15 before marker 3. Query `0x1446A0` tests the requested bit in instance `+0xB0`. Constructor `0x313230` clears that mask; `anim_start_clip` (`0x311C28`) registers marker ordinals through `anim_add_marker` (`0x313798`). The retail `basic.afl` end clips 354/363/372/381 each have three markers, so bit 3 stays clear. Their end state leaves at marker 0; every represented phase-2 touchdown now selects 0x169 until that handover.

All 32 executable records 0xD5–0xF4 have category 0x15. `rider_hit_wall` (`0x105D98`) treats categories 0x14/0x15 as Uber without a marker gate; all represented grind phases now use that classification, retaining physics/contact gates and random ordering.

Earlier grind phases' touchdown marker-3 eligibility remains unported. Tests cover end handover, airborne zero-speed floor hits without random draws, and ground/nonfloor rejection. Root runs literals and traces.
