# Held sound placement

Native 31 (`0x2FFDD0`) passes instance, sound and object (default −1) to `0x297678`. Attach and refresh (`0x297CC8`, correcting `0x297CC0`) select: −1 → current base via +C4 (`0x355B40`); +D4 true → posed matrix +EC (`0x360BA8`); otherwise original instance +0x40. +D4 is boolean: AnimObject/AnimTeeter return 1 (`0x360B58`); other represented wrappers return 0 (`0x360458`). +EC updates stale poses before returning the indexed world matrix.

The port uses represented motion/animation transforms, refreshes on audio frames, and stops released objects. Native 30, replacement ordering for resolved poses, event gates and ranges remain unchanged. Unresolved animated models/indices skip attach before replacement and stop on refresh; they never substitute static bones. Animated followers retain `poses_at`’s existing unanimated child matrices; this remains unresolved.

All 25 script unit tests and library clippy pass, including motion, indexed animation, fallback and missing-pose cases. Root checks game integration.
