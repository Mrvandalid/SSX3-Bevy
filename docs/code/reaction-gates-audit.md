# Reaction eligibility audit

PAL `0x115B58`: category 5/10 or busy layer 1 returns before request
consumption; negative scheduled age waits; eligible expired requests clear
without randomness. Callers: ride `0x131620`, press `0x12FC80`, grind
`0x131D30`, finish `0x12C678` phase 2 (rate bits `0x3F400000`), never
crouch. Rail crouch now waits; active catches suppress reactions, faded
catches do not. Catch IDs `0x44`–`0x46` have category 10 at
`0x446D00/1C/38`. Finish eligibility remains independent of grounded.
Regressions check pending requests, expiry, randomness, catch replacement
and airborne finish. 223 tests and all-target clippy pass. Root handles
integrated literals/traces.
2026-10-21: the ask's order (`rider_land_tricks` asks, then `rider_meter_add`
may replace it with kind 5), the crash leave's parity by `game_tick`, and the
ride input's returns before the call (the jump's hand-over) ported.
