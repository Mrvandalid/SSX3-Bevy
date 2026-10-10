# Sixth-round validation (2026-10-10)

Three source fixes: [parting object hits](parting-object-audit.md) now evaluate zero-speed floor contacts before fallback bumps; [board-less tumble](boardless-tumble-audit.md) selects air `0x17F` and ground `0x174`; [held sound placement](held-sound-placement-audit.md) follows the source's base, indexed animated pose, or original-instance selection and audio-frame refresh.

Remaining gaps stay registered: strongest-event filtering can suppress later object contacts; unavailable animated sound poses skip attachment before replacement and stop on refresh; animated followers still use the runtime's static child matrices. The sound catalogue corrects refresh to `0x297CC8` and identifies `+0xD4` as a boolean.

Normal retail-data workspace tests pass: 226 riding and 25 script unit tests, executable literals and all ten unchanged trace baselines. Workspace/game all-target clippy and 22 game tests pass. No baseline acceptance or live PCSX2/audio comparison. The code map was regenerated and the three temporary worktrees removed.
