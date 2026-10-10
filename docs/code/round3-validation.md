# Third-round integrated validation (2026-10-10)

Three source fixes were reviewed and integrated: [frozen-reset smoothing](frozen-reset-smoothing-audit.md), [placement animations](placement-anims-audit.md), and [event-dependent world sounds](world-sound-gates-audit.md). None is an audit-only correction. Shared catalogue corrections distinguish instance playback rate at +0x90 from blend weight at +0x94, and selected event ID from event kind/location.

The first retail-data workspace run passes 210 riding unit tests and executable literals, then detects these nine reference-score changes. Rows/stretches are mismatches, not successes:

| Trace | Kind | Before | After |
|---|---|---|---|
| 6 | board root | 1857/126 | 1845/126 |
| 7 | board root | 2746/118 | 2745/119 |
| 7 | body | 2926/201 | 2924/203 |
| 8 | align | 703/43 | 720/44 |
| 8 | board root | 1732/125 | 1727/125 |
| 8 | body | 2183/189 | 2173/189 |
| 13 | align | 915/51 | 934/52 |
| 13 | board root | 1808/159 | 1783/159 |
| 13 | body | 1707/178 | 1680/178 |

All other score kinds across the ten traces are unchanged, including physics-mode and position scores. The new baseline follows the original's retained-aim smoothing during frozen reset, controller clearing at placement, synchronous pose update, ID 0x11F selection and playback-rate hold/resume. Increases in alignment rows and pose stretches are retained: these changes follow executable ordering and animation semantics, with no constants tuned to the traces. Broader phase order, ten smoothing records outside Board, and general animation revival remain registered.

Integrated game repairs use the existing audio extraction helper and construct the animation viewer's default controller before setting public fields, preserving the new private placement-ID bookkeeping. No live PCSX2 or audio comparison was made.

Final verification: normal workspace tests pass with the retail ISO and extraction, including 210 riding unit tests, 63 audio tests, 48 HUD tests, executable literals and all ten reference baselines. Workspace and game all-target clippy pass; 21 game tests pass. The code map was regenerated and the three round worktrees removed.
