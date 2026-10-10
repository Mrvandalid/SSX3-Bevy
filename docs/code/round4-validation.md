# Fourth-round integrated validation (2026-10-10)

Reviewed source fixes: [driven-air revival](air-revival-audit.md), [tumble hit state](tumble-hit-audit.md), and [delayed sound timers](sound-timer-audit.md). Air revival copies eligible instance subclip times and advances fading air instances at their own rates, without end callbacks. Object hits update the crash state's pending hit with post-response velocity before strongest-event filtering; get-up clears that hit without delaying completion. Delayed sounds use integer milliseconds and 100-Hz passes independently of the audio frame, with the original strict firing boundary and pause counter hold.

The phase-2 crash early return was also rechecked and found correct. Its deviation was removed and the source catalogue corrected; no implementation change was needed for that return.

The first integrated retail-data run passes 221 riding unit tests and exact executable literals, then reports the following 120 trace-score changes. Before/after columns are mismatch rows/stretches; a dash means zero/absent. Increases are preserved in the record. Constants were not tuned against traces.

| Trace | Kind | Before | After |
|---|---|---|---|
| 10 | others: in another physics mode | 1210/40 | 1209/39 |
| 10 | others: within 10 cm | 4899/946 | 4900/946 |
| 10 | player: within 10 cm, in state 5 | 35/35 | 36/36 |
| 10 | random state | 543/82 | 541/81 |
| 10 | value: air normal | 226/21 | 287/23 |
| 10 | value: align | 548/28 | 507/28 |
| 10 | value: board root | 995/89 | 898/78 |
| 10 | value: body | 1165/97 | 1091/96 |
| 11 | others: within 10 cm | 4785/874 | 4786/874 |
| 11 | player: game mode 0, port 1, in state 3 | 39/2 | - |
| 11 | player: over 10 cm, in state 3 | 68/6 | 77/4 |
| 11 | player: over 10 cm, in state 7 | 16/5 | 17/5 |
| 11 | player: within 10 cm, in state 3 | 45/4 | 46/4 |
| 11 | player: within 10 cm, in state 7 | 49/9 | 48/9 |
| 11 | value: align | 611/26 | 616/26 |
| 11 | value: board root | 1438/76 | 1328/73 |
| 11 | value: body | 1751/101 | 1638/103 |
| 11 | value: crouch | 221/9 | 196/7 |
| 11 | value: height | 275/26 | 234/22 |
| 11 | value: lean | 109/4 | 69/4 |
| 11 | value: speed cap | 312/10 | 261/9 |
| 12 | others: within 10 cm | 4612/1089 | 4610/1090 |
| 12 | player: game mode 2, port 0, in state 8 | 1/1 | - |
| 12 | player: over 10 cm, in state 8 | 192/3 | 192/4 |
| 12 | player: within 10 cm, in state 0 | 126/109 | 126/108 |
| 12 | player: within 10 cm, in state 8 | 34/3 | 35/4 |
| 12 | random state | 531/71 | 529/70 |
| 12 | value: align | 333/24 | 329/23 |
| 12 | value: board root | 730/82 | 646/72 |
| 12 | value: body | 671/93 | 630/89 |
| 12 | value: height | 164/41 | 174/42 |
| 12 | value: speed cap | 1/1 | - |
| 13 | player: within 10 cm, in state 0 | 135/129 | 137/131 |
| 13 | player: within 10 cm, in state 4 | 6/4 | 5/3 |
| 13 | player: within 10 cm, in state 5 | 67/67 | 68/68 |
| 13 | player: within 10 cm, in state 8 | 193/6 | 188/6 |
| 13 | player: within 10 cm, in state 9 | 39/1 | 20/1 |
| 13 | value: air normal | 649/49 | 651/49 |
| 13 | value: align | 934/52 | 948/52 |
| 13 | value: board root | 1783/159 | 1626/138 |
| 13 | value: body | 1680/178 | 1577/178 |
| 13 | value: height | 222/58 | 222/54 |
| 13 | value: meter | 62/2 | 63/2 |
| 14 | others: in another physics mode | 1225/89 | 1226/88 |
| 14 | others: over 10 cm | 2913/75 | 2915/75 |
| 14 | player: game mode 0, port 1, in state 0 | 4/4 | 3/3 |
| 14 | player: game mode 1, port 0, in state 5 | 2/2 | 3/3 |
| 14 | player: within 10 cm, in state 0 | 213/213 | 214/214 |
| 14 | player: within 10 cm, in state 2 | 32/16 | 33/17 |
| 14 | player: within 10 cm, in state 5 | 61/61 | 60/60 |
| 14 | random state | 870/106 | 868/105 |
| 14 | value: air normal | 797/45 | 851/47 |
| 14 | value: align | 740/44 | 715/44 |
| 14 | value: board root | 2018/128 | 1863/109 |
| 14 | value: body | 1803/203 | 1674/204 |
| 14 | value: height | 232/41 | 233/41 |
| 5 | others: in another physics mode | 1533/59 | 1534/60 |
| 5 | others: over 10 cm | 2251/49 | 2250/48 |
| 5 | others: within 10 cm | 6450/840 | 6450/842 |
| 5 | player: game mode 4, port 0, in state 7 | 100/1 | 99/1 |
| 5 | player: game mode 4, port 1, in state 7 | 23/1 | 24/1 |
| 5 | player: over 10 cm, in state 8 | 233/4 | 234/4 |
| 5 | player: within 10 cm, in state 0 | 129/129 | 130/130 |
| 5 | player: within 10 cm, in state 5 | 41/41 | 40/40 |
| 5 | player: within 10 cm, in state 8 | 218/4 | 217/4 |
| 5 | value: air normal | 613/44 | 513/43 |
| 5 | value: board root | 1942/115 | 1774/104 |
| 5 | value: brake | 101/1 | 100/1 |
| 5 | value: height | 337/39 | 353/46 |
| 5 | value: lean | 74/2 | 72/2 |
| 5 | value: surface | 301/5 | 300/5 |
| 6 | others: in another physics mode | 1003/57 | 904/54 |
| 6 | others: over 10 cm | 1836/51 | 1778/51 |
| 6 | others: within 10 cm | 6557/566 | 6560/563 |
| 6 | player: game mode 1, port 4, in state 4 | - | 1/1 |
| 6 | player: over 10 cm, in state 5 | 8/8 | 9/9 |
| 6 | player: within 10 cm, in state 0 | 114/113 | 113/112 |
| 6 | player: within 10 cm, in state 4 | 1/1 | - |
| 6 | player: within 10 cm, in state 5 | 48/47 | 49/48 |
| 6 | random state | 752/125 | 744/122 |
| 6 | value: board root | 1845/126 | 1711/110 |
| 6 | value: height | 428/46 | 416/46 |
| 6 | value: meter | 156/6 | 157/6 |
| 6 | value: speed cap | 446/12 | 447/12 |
| 7 | others: within 10 cm | 7260/1734 | 7257/1734 |
| 7 | value: board root | 2745/119 | 2685/116 |
| 7 | value: body | 2924/203 | 2870/207 |
| 8 | others: in another physics mode | 765/75 | 764/74 |
| 8 | others: within 10 cm | 7232/1381 | 7233/1380 |
| 8 | player: over 10 cm, in state 3 | 75/3 | 70/4 |
| 8 | player: over 10 cm, in state 8 | 366/5 | 367/5 |
| 8 | player: within 10 cm, in state 0 | 154/151 | 152/149 |
| 8 | player: within 10 cm, in state 2 | 25/25 | 24/24 |
| 8 | player: within 10 cm, in state 3 | 40/3 | 45/4 |
| 8 | player: within 10 cm, in state 4 | 1/1 | 2/2 |
| 8 | player: within 10 cm, in state 5 | 60/60 | 62/62 |
| 8 | player: within 10 cm, in state 8 | 102/4 | 101/4 |
| 8 | random state | 466/92 | 462/90 |
| 8 | value: align | 720/44 | 706/44 |
| 8 | value: board root | 1727/125 | 1550/113 |
| 8 | value: body | 2173/189 | 1899/179 |
| 8 | value: height | 231/34 | 195/25 |
| 8 | value: lean | 32/1 | 21/1 |
| 8 | value: meter | 161/9 | 163/9 |
| 8 | value: pitch | 36/4 | 5/3 |
| 9 | others: in another physics mode | 727/52 | 727/50 |
| 9 | others: over 10 cm | 1619/44 | 1618/43 |
| 9 | others: within 10 cm | 4631/998 | 4629/1000 |
| 9 | player: game mode 0, port 1, in state 0 | 2/2 | 1/1 |
| 9 | player: over 10 cm, in state 8 | 236/5 | 238/5 |
| 9 | player: within 10 cm, in state 0 | 104/94 | 102/92 |
| 9 | player: within 10 cm, in state 2 | 18/18 | 19/19 |
| 9 | player: within 10 cm, in state 5 | 40/38 | 41/39 |
| 9 | player: within 10 cm, in state 8 | 101/6 | 99/6 |
| 9 | random state | 434/77 | 429/73 |
| 9 | value: air normal | 330/30 | 315/28 |
| 9 | value: align | 570/33 | 594/33 |
| 9 | value: board root | 908/88 | 715/54 |
| 9 | value: body | 1258/127 | 1101/129 |
| 9 | value: height | 60/17 | 106/37 |

## Isolation and acceptance rationale

Independent checks in the two isolated source worktrees replay the same ten traces against the unchanged round-three baseline. Air-animation revival alone changes 110 scores; tumble-hit state alone changes 22. They are not additive: corrected pose geometry changes collision contacts, while pending tumble hits affect recovery, state duration and later AI/random scheduling. Sound timer changes do not execute in ride-trace.

The tumble-only replay removes trace 12's one-row game-mode-2/port-mode-0 crash-state mismatch and its one-row speed-cap mismatch. It reduces trace 6's other-rider mode mismatches from 1003/57 to 912/55, while increasing its other-rider over-10-cm mismatches from 1836/51 to 1860/54. It also increases trace 12's body rows from 671 to 695. These increases stay: the object hit now marks the crash state before strongest-event filtering, with the source's post-response velocity, and phase readers consume that flag at their verified point.

The animation-only replay removes trace 11's 39-row/two-stretch game-mode-0/port-mode-1 mismatch in state 3, but adds one trace-6 game-mode-1/port-mode-4 fall-state row and increases some position/normal/height scores. Correctly advancing fading subclips and reviving their snapshot changes the posed collision geometry. The integrated board-root row score decreases in all ten traces; body rows decrease in every trace that records them. The total row delta across changed scores is -2493 for values, -49 for player mode/position, -158 for other riders and -23 for random state; these mixed metrics are not a single accuracy percentage.

The baseline accepts the combined source-backed snapshot/rate and pending-hit changes, without tuning to erase remaining mismatches. Same-tick air revival selection/update phase ordering, non-air driven temporal owners, shared sound timer slots, independent-driver dispatch and playing-audio pause stay explicitly registered. No live PCSX2/audio comparison was made.

Final verification: normal workspace tests pass with the retail ISO and extraction and baseline acceptance disabled, including 221 riding unit tests, 63 audio tests, 48 HUD tests, exact executable literals and all ten trace baselines. Workspace and game all-target clippy pass; 22 game tests pass. The code map was regenerated and the three round worktrees removed.
