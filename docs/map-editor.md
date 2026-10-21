# The map editor

An in-game editor for the `map-edit` mod's file ([mods.md](mods.md), *map-edit*; what a map mod can reach: [map-mods.md](map-mods.md)). It is a tool of the port's, like the inspection camera: it writes the file, and the race is what the mod makes of it. Its UI is egui (`bevy_egui`), used for the editor only, never for the game's own screens.

```text
ssx3-game --ride 8 --edit my-course.toml
```

`--edit <file>` turns the `map-edit` mod on with that file (a new file is made on the first save). Ctrl+E opens and shuts the editor while riding.

## Using it

- **Open (Ctrl+E):** the game is frozen (as G freezes it) and the main view becomes the fly camera: hold the right mouse button to look, WASD to fly, Q/E down and up, Shift ×10, Ctrl ×0.1. Shutting puts the race's camera back and lets the game go on.
- **Select:** a left click picks the object under the cursor: the smallest box holding the first solid point the ray meets, else the nearest box it enters. The panel lists the others under the cursor to choose from. A click on nothing lets go.
- **Edit:** the panel's X, Y, Z (m, the game's axes, Z up), yaw (degrees about the object's own place) and scale, all from the object's place on the disc. Keys, while egui isn't typing: the arrows move the selection across the view's ground plane, Page Up/Down raise and lower it (Shift ×10 the step), `[` and `]` turn it by the turn step, Delete removes it, Ctrl+D copies it a step along X, Ctrl+Z/Ctrl+Y undo and redo, Ctrl+S saves. *Look at* flies the camera to the selection; *Reset* puts it back where the disc has it; removed objects are put back from the *Removed* list.
- **Paths:** the *Paths* tab draws the race location's race line (yellow, orange where edited), its AI lines (blue, with *Show the AI lines*), start slots (green arrows) and checkpoints (magenta arrows), over the world. A click picks the nearest point or marker within 14 pixels. The panel sets the point's place (m); *Insert after* (Ctrl+D) adds a point half way to the next one (a step on past the last), *Delete* (Delete) takes one out (a path keeps two), *To the ground* drops it onto the first solid surface below, *Look at* flies the camera over it, *Reset* puts the whole path or marker back. The arrows and Page Up/Down move it as they move an object; `[` and `]` turn a marker. The race reads the paths as it loads: ride an edit after *Save & ride*, or try it first with *Check course*.
- **Check course:** rides the edited course with the autopilot on a thread, as `ride-sim` does (the world loaded again with the edits, the race's locations' collision, `ssx3_race::sim::ride`): whether it finishes, the time, the speeds, the walls hit, in about 2 s. It uses the saved and unsaved edits alike.
- **Save & ride:** saves and loads the race again, so the collision, the draw test's boxes and the copies' meshes are built from the edited world (about 2 s, 0.9 s of it the collision).

## What shows before a reload

While editing, the drawn objects follow the edits at once (each root's transform). What the load builds from the world follows only after *Save & ride*:

| | At once | After Save & ride |
|---|---|---|
| A moved, turned or scaled object | drawn there | collides there; the draw test uses its new box |
| A removed object | hidden | gone (drawing, collision) |
| A copy | a blue box | drawn and colliding |
| A path or marker | drawn | the race and the AI follow it (or *Check course* at once) |

Until then a moved object is still culled by its old box, so it can vanish at the edge of the view.

## The file

The editor writes the mod's file as the mod reads it (`ssx3_mods::map_edit`): `[[copy]]`, `[[move]]` and `[[remove]]` tables naming disc instances by `[location, index]`, every place relative to the disc's; `[[path]]` tables with a path's points, all of them (absolute, game cm), and `[[marker]]` tables with a start slot's or checkpoint's place. What a path edit makes again (steps, box, events, the distances to the finish) is in the module's docs. A copy's id in the loaded world is its location's next index in the file's order (`Report::copies`), which is how the editor finds a copy drawn after a reload.

## For agents

The editor's hooks, for screenshots (`--screenshot`, `--frames 160`):

- `SSX3_EDITOR_OPEN=<location>:<index>` opens it 90 frames after the load (the race's fade-in over), that instance selected and looked at (`none`: nothing selected).
- `SSX3_EDITOR_CLICK=<x>,<y>` clicks once as it opens, at those shares of the window.
- `SSX3_EDITOR_TOOL=paths` opens the paths tool, the AI lines shown; `SSX3_EDITOR_PATH=<race|ai>:<index>:<point>` selects that point of the race location's block and looks down on it.

```text
SSX3_EDITOR_OPEN=8:1625 ssx3-game --ride 8 --edit scratch.toml --frames 160 --screenshot shot.png --background --no-save
```

Use a scratch file, never a player's.

## Next

In order: rails (the splines' points), terrain (patch control points; the lightmaps would no longer match), events (the executable's tables, once they have a seam). The collision could also be updated per object in place of a reload (it tracks objects by id).
