# Stage 10 speed clamp

The suspected mismatch is disproven. `0x162C00` compares zero with speed minus the threshold (`0x162C1C`); branch/moves at `0x162C24`–`0x162C2C` select zero when negative. It multiplies by the scale and executes `min.S` with 1 (`0x162C48`). Thus the existing port formula is correct: `min(1, max(0, speed − 1388.8889) × 0.000_514_285_7)`.

ELF words at `gp−0x6AE8`/`gp−0x6AE4` (`0x49BF88`/`0x49BF8C`) are `0x44AD9C72`/`0x3A06D121`, matching both port literals. DEFAULT_3 compute (`0x176E80`) calls this stage after stage 9 and before landing bump/pivot. The stage stores the filtered height, adds it to look-at Z, then calls sanity (`0x1681C0`), matching the port ordering. No behavior change is needed; correct the catalogue’s missing lower clamp and retire the corresponding deviation. Ghidra renamed the confirmed function `cam_stage_look_height`.

All 14 camera unit tests and ride library clippy pass.
