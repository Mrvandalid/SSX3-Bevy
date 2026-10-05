# The game's code (`SLES_516.97`, PAL 1.0)

A catalogue of what the executable does, read in Ghidra (PLAN.md §5): one entry per function read, in our own words, with its address and the name we gave it in the Ghidra project. The port transcribes from these notes, not from decompiler output.

**Scale:** about 12,000 functions, code at `0x100000`–`0x43xxxx`. gp = `0x4A2A70` (set in `entry` at `0x100008`). Allocation tags (the string passed to the allocator `0x317A98`) name many objects: `RiderModel`, `RiderAnim`, `AirPredictor`, `LoadList`, `RiderSphereTree`.

**Method:** start from what the port needs, follow calls and data, and record every function read here, even when it turns out to be unrelated, so nothing is read twice. Library code (Sony SDK, maths, C runtime) gets one line per family once identified.

**Files:**
- [anim.md](anim.md): the animation system (controllers, layers, blending, the anim database).
- [rider.md](rider.md): the rider object: setup, per-frame update, pose, IK.
- [tricks.md](tricks.md): tricks, their scoring and the meter; the control map.
- [ai.md](ai.md): the AI riders: paths, events, strategies, steering.
- [crash.md](crash.md): wipeouts: what starts them, the crash state, the tumble.
- [presses.md](presses.md): nose and tail presses, pivots, butters.
- [rivals.md](rivals.md): riders against riders: bumps, punches, knocks, the AI's rivals.
- [camera.md](camera.md): the chase camera, its algorithms and controller, the ground clearance, the course camera triggers.
- [stalls.md](stalls.md): handplants and handsprings on stall spots: the jump to the spot, the arc, the balance.
- [rails.md](rails.md): catching rails, the grind state, the rail step.
- [physics.md](physics.md): the board physics: the ground and air steps, the speed cap, the surface records, rider stats.
- [race.md](race.md): the race's end, results and projected times, an event's heats.
- [world.md](world.md): world objects (their types, modifier blocks).
- [sound.md](sound.md): the sound object, starting sounds, the 3D update, the riders' board loops and one-shots.
- [scripts.md](scripts.md): the world scripts (Luno VM, the kind-16 blocks, events and activation, the natives) and model object animation.

**Progress:** see each file's table. Functions read so far: listed there with status (*read* = understood, *skim* = purpose known, details not).

## Conventions

- Addresses are virtual addresses in `SLES_516.97`. Data addresses in the static image can be read from the ELF at `va − 0x100000 + 0x1000`.
- Object fields are written `Rider+0x784`: the offset from the object's start.
- Floats in the code are given as decimal values; the raw hex is given only when it matters.
