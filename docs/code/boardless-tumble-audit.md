# Board-less tumble animation audit

PAL source rechecked: `phys_tumble_launch` (`0x136DE0`) sets velocity/spin,
not animation. `crash_pick_tumble` (`0x12DA88`) already maps crashes
`0x168/0x169` to ground `0x174` or air `0x17F` correctly.

`crash_tumble_to_air` (`0x12DCB0`) first checks `Rider+0x150 == 1`
(board lost), selecting `0x17F` regardless of the previous ID.
`crash_tumble_to_ground` (`0x12DD98`) similarly selects `0x174`.
The port omitted these overrides; they now accompany every corresponding
transition. Retained-board switch ranges remain unchanged, including
fall-through for `0x174/0x17F`.

Both no-board loops have category 25 (ELF `0x448E40/0x448F74`). Touchdown
`0x12E468` maps `0x17F` to `0x184`, already correct; its later return to
ground now selects `0x174`. No phase guards, hit consumption, recovery,
randomness or pacing changed. Regression covers both no-board initial
launches, repeated air/ground transitions, touchdown-loop override and
retained-board comparison. Integrated literals/traces belong to root.
All 224 library tests, ride all-target clippy and diff checks pass;
tests use the main extraction through absolute `SSX3_EXTRACTED`.
