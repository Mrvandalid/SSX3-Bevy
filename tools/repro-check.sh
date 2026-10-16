#!/bin/bash
# Checks that `--screenshot` renders are reproducible: renders the same
# frame three times and compares the PNGs byte for byte (a count of the
# differing pixels when they differ). Run from the repo root after
# `cargo build --release -p ssx3-game`:
#
#   tools/repro-check.sh [game args…]    (default: --ride 8 --auto --frames 900)
#
# $SSX3_GAME names the executable (default target/release/ssx3-game[.exe]).
# Exits 1 when any two renders differ.
set -u
GAME=${SSX3_GAME:-target/release/ssx3-game}
[ -x "$GAME" ] || GAME="$GAME.exe"
[ $# -gt 0 ] || set -- --ride 8 --auto --frames 900
OUT=$(mktemp -d)
for i in 1 2 3; do
    timeout 600 "$GAME" --no-settings --no-pad "$@" --screenshot "$OUT/$i.png" >"$OUT/$i.log" 2>&1
    [ -f "$OUT/$i.png" ] || { echo "run $i made no picture (log: $OUT/$i.log)"; exit 1; }
done
status=0
for i in 2 3; do
    if cmp -s "$OUT/1.png" "$OUT/$i.png"; then
        echo "run $i: identical"
    else
        status=1
        python -I - "$OUT/1.png" "$OUT/$i.png" <<'EOF'
import sys
from PIL import Image
a, b = (Image.open(p).convert('RGBA') for p in sys.argv[1:3])
if a.size != b.size:
    print(f'differs: sizes {a.size} and {b.size}')
else:
    pa, pb = a.tobytes(), b.tobytes()
    n = sum(pa[i:i + 4] != pb[i:i + 4] for i in range(0, len(pa), 4))
    print(f'differs: {n} of {a.size[0] * a.size[1]} pixels')
EOF
    fi
done
[ $status -eq 0 ] && rm -rf "$OUT" || echo "pictures kept in $OUT"
exit $status
