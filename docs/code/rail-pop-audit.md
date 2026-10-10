# Rail pop denominator (PAL 1.0, 2026-10-10)

The projection deviation is disproved. Rechecked `rail_step` (`0x13AF28`), specifically assembly `0x13BBD8`–`0x13BD44`. With initial pop direction n and velocity v, the code adjusts the direction only when n·v < 0. At `0x13BC18`–`0x13BC34` it sums v's squared components, takes `vsqrt`, and transfers Q to f1. `div.s` at `0x13BC50` divides n·v by that **speed**, not squared speed. The vector multiplication and subtraction at `0x13BC60` and `0x13BC78` produce n − v × ((n·v)/|v|), which the existing Board implementation already uses. Replacing it with a Euclidean projection would change the game.

Below speed 0.001, the rail direction is used. Otherwise the candidate is normalized only when its length is strictly greater than 0.001; at or below that threshold, velocity divided by speed is used. Zero velocity cannot enter the negative-dot branch, so it divides by neither speed nor squared speed. The resulting direction adds a 277.77777 cm/s pop. Executable words `0x49B94C`/`0x49B950` are `0x3A83126F` (0.001); `0x49B954` is `0x438AE38E` (277.77777). These guards and constants match the existing port.

No implementation changes or new tests. All 15 focused rail tests and ride-library clippy pass. Root should remove only the rail out-of-reach projection clause from `docs/deviations.md` and retain the other rail deviations.
