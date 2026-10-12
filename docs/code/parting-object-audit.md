# Parting object hits (PAL 1.0, 2026-10-10)

Rechecked `rider_instance_push` (`0x1057B8`) and `rider_hit_wall` (`0x105D98`): zero closing speed does not bypass wall evaluation. Airborne floor contacts can crash by posture without a speed threshold. Mass-zero bumps, reset exclusion and plain-air object landings remain separate guards.

The push now reports `Some(0)` instead of bumping immediately. Race detects `None` → `Some(0)` and calls `Tricks::object_wall`; floor evaluation precedes the fallback bump. Tumble hit recording and airborne prediction remain intact. Tests cover sideways/upside-down floor crashes, upright/non-floor fallbacks and a grounded bump's draw occurring only after dispatch.

225 riding unit tests and ride-library clippy pass. Retain a narrower deviation: strongest-event filtering still suppresses an object's zero-speed hit behind a previous positive hit (or an unchanged equal hit). Root should narrow the parting-object clause accordingly; no trace acceptance here.

Ported 2026-10-12: the contact's `rider_hit_wall` calls (the rail obstacle's, the push's) are each judged on their own hit (`Events::wall_hits`, dispatched in order by the race), whatever the step's hardest wall; the reference traces' scores don't move.
