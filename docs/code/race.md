# The race and its events

How a race ends and is scored, and how an event's heats follow one another. The race object is `[[gp−0x848] + 0x84] + 0xC` (`ctx+0xC`): `+0x08` the game tick, `+0x0C` the race's elapsed ticks, `+0x28` the riders, `+0x40` the human players (`+0x7C` of them; each player's rider at its `+0x18`), `+0x80` the rider count − 1.

**The end** (`race_over`, `0x12A250`): the race is over once every human player has a finish time (`Rider+0x470` ≥ 0). The AI riders still on the course don't hold it up; with no human player it's over at once.

**Results** (the event class's method, per rider: `race_results`, `0x23A638`, for heats). A rider's time goes into the heat's row (`+0x58` + (heat − 1) × 0x28 + rider × 4, in ticks): its finish time (`Rider+0x478`), or 360,000 if it didn't finish (`+0x480`, flagged at `0x5360A8`). Once the race is over, for the human player: every rider still racing (`+0x470` < 0) gets a projected time (`rider_projected_time`, `0x122D78`): the elapsed ticks + the distance left (`+0x4D0`) at the average speed so far ((the course length `+0x4D8` − the distance left) / the elapsed ticks), or at (30 − its grid slot) cm a tick (`+0x6C0` vtable `+0x3C`) if that's faster. The times are ranked (`0x238AD0`, `0x536040` → the places at `0x536130`), and by the player's place (the event's state at `[gp−0x4A0]`, the `GameModeMan` ([gameflow.md](gameflow.md)): `+0x00` the heat, 1–3, `+0x10` the rider count − 1, `+0x70` the next state, `+0x74` the last):
- **First three:** through. The next heat (`+0x70` = heat + 1); `Rider+0x100` = 1 (the finish reaction cheers, [rails.md](rails.md) `rider_reaction`); after the final (heat 3) the event is won (`+0x84` = 1, `+0x70` = 3). Winning by more than 600 ticks in heat 1, 300 in heat 2 or 180 in the final counts for a statistic (`0x147D20`).
- **Otherwise:** the same heat again (`+0x70` = heat; the results object's `+0x08`, `+0x0C` set), `Rider+0x100` = 0; a statistic (`0x147E18`) in heat 1, in heat 2 placed 5th or 6th, in the final placed last (6th).
- After the final the event is done (`+0x9C` = 1). A reward value goes to the player's object (`+0x40` → `+0x18` → `+0x2F8`) for first or second place (`gp−0x5164`, `gp−0x5160`), else 0.

Only the human player's `Rider+0x100` is ever set: AI riders' stay 0.

`0x23B7A0` is a race kind where only first place counts (`+0x100` = 1 for a win with no DNF), `0x23ACD8` another (not read). The score events: `0x239108` (heats ranked by the run score `trick+0x198`, banked when the rider finishes; summed across heats 1 and 2; the first three go through as above) and `0x23BC90`; a rider still on the course is projected (`rider_projected_score`, `0x122E50`): (score + 1) + max(0, distance left − 1,000) × (score + 1) / max(distance covered, 1).

## The port

`Race::results` (`ssx3_ride::race`): over when the player has finished (with no player, when everyone has), riders still racing projected as above, fastest first; the HUD lists them, projected times starred. The port runs one race, not an event's heats.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x12A250` | `race_over` | read | Above. |
| `0x122D78` | `rider_projected_time` | read | Above. |
| `0x122E50` | `rider_projected_score` | read | Above. |
| `0x113130` | — | read | `Rider+0x4D8`, the course length along the rider's path. |
| `0x23A638` | `race_results` | read | Heats. Above. |
| `0x23B7A0` | `race_results_win` | skim | First place only. |
| `0x239108` | `score_results` | read | Score heats. Above. |
| `0x23ACD8`, `0x23BC90` | — | to read | Other event kinds' results. |
| `0x238AD0`, `0x238A48` | — | skim | Rank the times (for 10 riders) and the scores. |
