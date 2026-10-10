# Seventh-round validation (2026-10-10)

Two source fixes: [punch direction](punch-direction-audit.md) captures the physics-frame side at start and each own-button-held tick, retaining it after release; [Uber-grind crash gates](uber-crash-gates-audit.md) classifies represented category-0x15 grind phases for wall contacts and keeps grind-end touchdown unsafe until the state leaves.

The [camera speed-stage audit](camera-speed-stage-audit.md) disproves the registered lower-clamp mismatch. Its exact constants and stage ordering already match; only the catalogue and deviation register change. The confirmed Ghidra function was named `cam_stage_look_height`.

Earlier Uber-grind phases still need their touchdown marker-3 gates audited and represented. Other contact, animation and camera gaps remain registered.

Normal retail-data workspace tests pass with trace acceptance disabled: 231 riding unit tests, executable literals and all ten baselines. Workspace/game all-target clippy and 22 game tests pass. The code map was regenerated and the three clean temporary worktrees removed. No live PCSX2 comparison.

Trace 10 changes because represented Uber-grind contacts now use the source category and grind-end touchdown gate. The controller remains active after rail pop and clears before post-step at marker-0 handover. All 32 records are category 0x15; wall classification has no marker safety gate. Four scores increase, including 21 new game-mode-1/port-mode-2 rows in state 12. Their remaining cause is not established by this audit; the exact source gates are retained rather than adjusted to the scores. Punch trace 14 and the other eight traces are unchanged.

## Trace-score changes

All 13 deltas are in trace 10. A dash is an absent score (zero rows/stretches). Each entry is recorded, including increases.

| Trace | Score | Before | After |
|---|---|---|---|
| 10 | player: game mode 0, port 1, in state 0 | 1 rows, 1 stretches | - |
| 10 | player: game mode 1, port 2, in state 12 | - | 21 rows, 1 stretches |
| 10 | player: game mode 2, port 1, in state 8 | 56 rows, 1 stretches | - |
| 10 | player: game mode 3, port 1, in state 9 | 38 rows, 1 stretches | - |
| 10 | player: over 10 cm, in state 12 | 29 rows, 1 stretches | 8 rows, 1 stretches |
| 10 | player: over 10 cm, in state 8 | 56 rows, 1 stretches | 112 rows, 2 stretches |
| 10 | player: over 10 cm, in state 9 | - | 38 rows, 1 stretches |
| 10 | value: air normal | 287 rows, 23 stretches | 264 rows, 21 stretches |
| 10 | value: board root | 898 rows, 78 stretches | 863 rows, 78 stretches |
| 10 | value: body | 1091 rows, 96 stretches | 1056 rows, 96 stretches |
| 10 | value: height | 128 rows, 24 stretches | 107 rows, 22 stretches |
| 10 | value: speed cap | 255 rows, 6 stretches | 276 rows, 6 stretches |
| 10 | value: surface | 52 rows, 3 stretches | 2 rows, 2 stretches |
