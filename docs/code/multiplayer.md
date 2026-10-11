# Multiplayer: two players on one console

Two players race on one PS2, the screen split down the middle (read 2026-10-11). This page gathers what the rest of `docs/code/` says about it and adds what was read for the port: the views, the cameras, the HUD per view, the handler and its seating. The front end's side is in [frontend.md](frontend.md) (the main menu, the flow, the bragging rights), the load screens' in [gameflow.md](gameflow.md) (`102MPMatch`, `103MPStat`); online play, one player a console, is [network.md](network.md).

Ported: `ssx3_ride::multiplayer` (the riders, the seating), `ssx3_ride::race::Race::new_players`, `step_players` (each human's pad), `ssx3-game`'s `views.rs` (the views, the second camera, the split), `ride.rs` (player 2's input, camera, autopilot), `hud.rs` and `ssx3_hud::draw` (the HUD per view). Try it with `ssx3-game --ride 8 --players 2` (`--auto` drives both), or `--frontend --players 2` for the main menu's Multi Play.

## The front end

- **The main menu** (`fe_mainmenu_update` `0x194E08`, `fe_mainmenu_predraw` `0x194C28`): Multi Play (`3multi play`, value 22) is greyed and passed over with fewer than two pads present; ported (`ssx3_hud::frontend`), the pads present two with `--players 2`.
- **The flow** (`fe_flow_next`, [frontend.md](frontend.md), *The flow*): 22 sets the set-up's mode to 2 and goes to the character select for player 0; each character setup's Continue goes to player 1's character select, then player 1's setup to the event select; the event select to **the bragging rights** (`cFEStateBraggingRights`, id 20, the handicaps for each player), then the game (`cPreGameLoadScreen`). The multiplayer select (`86sel_multi`, id 22's state) is never built; the multiplayer circuit (`cFEStateMPCircuit`, id 23) is the series of events gp−0x171C turns on (not reached from the main menu: `fe_flow_next` sets it from the select that is never built).
- **The load screens**: `102MPMatch` before the race with both players' stats bars and pictures (`gameload_mp_player`, `0x2466C0`), `103MPStat` after it ([gameflow.md](gameflow.md)).

## The race's set-up

**Handler 8** (`gmhandler_mp_setup`, `0x23AB60`, the handler for Multiplayer's races and its time and points challenges, free ride and missions; handler 9 for its trick events, `0x239C60`, skimmed): the `GameModeMan` (gp−0x4A0) for **four AI riders** (`+0x10` 4, `+0x14` 0: the AI on the course are their difference, as in the other handlers, [events.md](events.md)), so six riders with the two players, the heat 3 (`+0x00`, `+0x70`, `+0x74`: the final alone), `+0x08` (the type) 0, `+0x6C` −1, `+0x88`–`+0x9C` cleared but `+0x98` = 1; then, when the session is networked (`0x534530`), the rider count from the back end's set-up (`0x535604`); the results cleared (`0x415E00` over `+0x04`, 9 × 40 bytes), the handler's own reset (vtable `+0x2C`); the two players' characters (`newplayer_slot_character`, slots 0 and 1) into `+0x18`, `+0x1C` and `0x1474C8`'s two values into `+0x40`, `+0x44`; and, when the handler was just chosen (`+0x84` = 1, then cleared), the seating.

**The seating** (`gmhandler_mp_seat`, `0x23AF80`; checked in the disassembly): the characters 0–9 in a list, shuffled with the race's generator (`race_rng_shuffle`, `0x23C648`, 10 entries); then each entry in turn that is neither player's character (`+0x18`, `+0x1C`) goes to the next slot from 2 (its override `+0x40` + 4k cleared), while the slot is below 10. So slots 2–5, the four AI riders, are the first four others in the shuffled list. Ported: `ssx3_ride::multiplayer::seat`, `ssx3-game`'s `views::mp_riders`.

## The views

**The view list** (`GameViewMan`, GameModule `+0x84`; `cam_list_players_new` `0x22E3A8`, [camera.md](camera.md)): `+0x00` the players, `+0x04`, `+0x08` a camera object each (0x4B0 bytes), `+0x0C` the race state the views were set for, `+0x10` **the views drawn**, `+0x14` the view being drawn, `+0x18` + 0x10·v each view's rectangle (x, y, width, height, floats). Made with `+0x10` = 1 and view 0 the whole screen (the renderer's width and height, vtable `+0x54`, `+0x5C`), `+0x0C` 0; each camera object's set-up planes π/4, 30 and 20,000 with two players (30,000 with one: `gp−0x51D4`, `gp−0x51D0`).

**The split** (`gameviews_split_update`, `0x22E540`; from `gamemodule_state_step` `0x230F30`, after the state step, every tick): when the race's state (GameModule `+0x214`) isn't the one the list was last set for (`+0x0C`), and no replay plays back (the Replay at GameModule `+0x28`: its first word 0 or above 9), the state is kept and, with more than one player:
- **states 3–5** (the countdown, the race, the finish): **two views**: view 0 at (0, 0), view 1 at (W/2, 0), each **W/2 wide and H high** (the screen split down the middle, player 1 on the left); both camera objects' far plane as set up (camera `+0x14`) 20,000 (`gp−0x51C8`); and both stream views' `+0x250` + 0x50·k cleared (from the World's first word);
- **any other state** (the set-up, the screen before the race, the intro, the results): **one view**, player 1's camera on the whole screen, its far plane back to 30,000 (`gp−0x51C4`); the second camera's stream view's word cleared (its slot `+0xB0`).

Ported: `ssx3-game`'s `views::Second::split_update`, which the race's step calls after the hud's tick moved the state.

**Drawing a view.** The GameModule's draw (`0x22AFF8`; disassembled 2026-10-11) loops over the views drawn: for each, the renderer's per-view set-up (`vtable +0x214`), the list's `+0x14` = v, the viewport set to the view's rectangle (`vtable +0xC4` with the list's `+0x18` + 0x10·v), then that view's camera (`+0x04` + 4·v): its matrix (`vtable +0x110`) and projection (`+0xC8` with its fov, near and far), the sky drawn at it ([render.md](render.md), *The sky*), the projection again and `gfx_add_view` (`vtable +0x3A4`). `render_set_projection` (`0x376798`) scales x by half the viewport's width over tan(fov) and y by 4/3 of that, so **a half-width view keeps the horizontal angle** (π/4 each side) and sees 1.5 × tan(π/4) upward, where the whole screen sees 0.75 × (ported: `views::vertical_fov`). The HUD and the overlays are drawn once, over the whole screen ([ui.md](ui.md), *The HUD and the overlays through the letterbox's window*).

**What else counts the views** (from the other pages): the draw policy draws every second tick with two players or more ([main.md](main.md)); `riders_tick` takes the players first in split screen, in an order the camera sets ([main.md](main.md)); `riders_draw` draws only one mission rider in split screen ([race.md](race.md)); the WorldPainter's trigger sounds play once for both views but the crowds per view ([worldpainter.md](worldpainter.md)); the effects step per view (the weather, the anger, the lens effects: [effects.md](effects.md)); the camera's stream prefetch caps the far plane at 15,000 for the stream with two views ([camera.md](camera.md)); the finish's music and DJ act only outside split screen ([finish-sound-audit.md](finish-sound-audit.md)); the PainterLocation (gp+0x788) is set by view 0's effects step only ([camera.md](camera.md)).

## The HUD per view

**The layout table** (`hud_draw` `0x1EC440`, `0x1EC700`–`0x1EC754`): with the view list's `+0x10` at 1 the one-player records (`0x4764F0`), else the split screen's (`0x477030`, records 80–159; the race position's pieces 160–168 shared). The split records are laid out for the **left half**: centred elements at x 160 (the one-player 320), the meter and its pips at the left edge (x 43, where one player's are at the right, 582), the clock at (320, 67), the big message and the countdown at (320, 120) smaller (137 × 53 for GO). Read from the table (`ssx3_formats::hud_layout`).

**Each view** (`hud_draw`'s loop from `0x1ECAF8`): the view's state (`hud+0x48`, 0x8C bytes each) and its rider (the race's rider list by the view's `+0x00`); a view whose rider's player index (`Rider+0x870`) isn't below the number of views is skipped. Its elements take **the view's index** as `hud_place`'s last argument (`hud_draw_finished` `0x21F6A8`, `hud_draw_speed` `0x220108`…), which `hud_align_x` (`0x21E798`) reads as bit 0 **mirror** (x → 640 − x, the alignment flipped) and bit 1 keep the alignment. So the second view's elements are the left half's mirrored onto the right half: its meter at the right edge, its centred texts at x 480. Each of the trick level's letters is placed on its own (`hud_draw_pip`, `0x21ED90`, its view argument the loop's index at the three calls, `0x1ED8BC`, `0x1EF7B8`, `0x1F01C8`), and it takes the letter's record by the view (re-read 2026-10-11): in view 0 record 2i + 30, in any other the byte at `0x46E980` + 4i, the table 36, 34, 32, 30, 46, 44, 42, 40, 38, each word's records from its other end. Mirrored, the places come back in order, so the right view's meter reads SUPER UBER forwards, as the left's. The song box slides up from the bottom with two views (`hud_draw_song_box`, [ui.md](ui.md)); the progress bar with two views is another function (`0x20FB88`, not read).

Ported (`ssx3_hud::Hud::draw_views`, `update_second`, `SecondView`): the table by the views drawn, the second view's state and trick messages kept apart and its elements mirrored; the big message, the countdown and the clock once, from the split table, unmirrored.

**Each view's world** (the GameModule's draw, `0x22AFF8`, runs per view: `world_draw_view_cull` `0x22ADC8` with that view's camera, the sky at its eye, the patch lists filed and drawn, then the passes): ported (`views.rs`, `tess.rs`, `in_view.rs`, `stream.rs`) as a terrain copy per cell for the second view, tessellated by its own eye and reading its own lists' `hidden` buffer (`split_terrain`), the sky's copy at player 2's camera (`split_sky`), the riders and instances tested against each view (shown when in either, as both cameras share the models), the streaming around both cameras (`Streaming` with two views), and each pass drawn into its own view (the geometry passes' viewport, the full-screen passes' rectangle). The holes first seen in player 2's view were the trail pass (`trail.rs`) of player 1's camera drawing over the whole window without its viewport.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x22E3A8` | `cam_list_players_new` | read | The view list: a camera object per player, one view the whole screen ([camera.md](camera.md)). |
| `0x22E540` | `gameviews_split_update` | read, ported | Two views side by side in states 3–5 with more than one player, else one; the far planes. |
| `0x23AB60` | `gmhandler_mp_setup` | read, ported (riders) | Handler 8's set-up: four AI riders besides the two players, the final heat, the players' characters, the seating. |
| `0x23AF80` | `gmhandler_mp_seat` | read, ported | The shuffled characters other than the players' into slots 2–9. |
| `0x21E798` | `hud_align_x` | read, ported | The view's bit 0 mirrors across the screen, bit 1 keeps the alignment. |
| `0x21ED90` | `hud_draw_pip` | read, ported | A trick level letter: view 0 record 2i + 30, other views the table at `0x46E980` (each word reversed). |
| `0x22AFF8` | — | partly read | The GameModule's draw: the views' loop (above); the rest in [render.md](render.md). |

## Open points

- **Who takes which pad**: the inputs are the game's two players' (`+0xA8`–`+0xBC` of the game manager, [main.md](main.md)); how a pad is assigned to a player in the front end (the pads present, the character select for player 1 taking pad 1) isn't read.
- **The bragging rights' screen** (update, input, events: `0x193370`, `0x193688`, `0x193930`) is skimmed, so the front end's Multiplayer stops at the event select in the port.
- **The finish and the results with two humans**: `race_over` waits for every human; the standings (`ov_standings_*`, [ui.md](ui.md)) and `103MPStat` show both players: not ported.
- **The draw of the HUD's glyph texts** (`hud_glyph_text_draw`, the recover hint at record 55, the Uber hint at 73) takes no view; whether the second view's are drawn on the left half isn't checked.
- **Handler 9** (Multiplayer's trick events) and the multiplayer circuit are skimmed.
