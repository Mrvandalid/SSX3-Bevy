# Punch direction audit

PAL `rider_attack` (`0x1163B0`) copies physics-frame side `+0x1A0`
(negative for the left button) into `Rider+0x340` at punch start.
Its own-button-held branch refreshes the direction before and during
wind-up. Assembly `0x116634` skips only power adjustment when layer 0
isn't a punch; `0x11669C` still loads the side and `0x1166C8` stores
the direction. Release retains it.

Held eligibility separately derives side from current animation ID and
stance (`0x116548`–`0x11655C`), rather than the original button.
`rider_sync_frame` (`0x11E098`) writes quaternion X to `+0x1A0`;
the port derives that axis as frame-forward × frame-up. `rider_contact`
(`0x107888`) tests victim direction against cached `+0x340`.

`Fight::direction` now captures those writes; contact uses it. Marker
windows, power, rate, cooldown, impulse and random rules are unchanged.
Regressions cover turning after release, both stances/buttons, held
refresh before/during wind-up and a stance change. Root runs integrated
literals/traces. All 229 library tests, ride all-target clippy and diff
checks pass with absolute main extraction configured.
