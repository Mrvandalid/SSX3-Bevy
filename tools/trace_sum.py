"""Sums a Chrome trace's spans by name (ssx3-game built with bevy/trace_chrome; AGENTS.md).

python -I tools/trace_sum.py trace-*.json <from fraction> <how many>: the
spans that start after that fraction of the recording (0.5: its second half,
past the loading), their time per frame and count per frame (a frame being
one `update` span), the longest first. Streams the file: traces run to
gigabytes.
"""
import collections
import json
import os
import re
import sys


def edge_ts(path, last):
    """The first (or last) event's timestamp, read from the file's ends."""
    with open(path, 'rb') as f:
        if last:
            f.seek(max(0, os.path.getsize(path) - 65536))
        chunk = f.read(65536).decode('utf-8', 'replace')
    found = re.findall(r'"ts":([\d.]+)', chunk)
    return float(found[-1] if last else found[0])


def main():
    path, frac, top = sys.argv[1], float(sys.argv[2]), int(sys.argv[3])
    t0, t1 = edge_ts(path, False), edge_ts(path, True)
    cut = t0 + (t1 - t0) * frac
    stacks = collections.defaultdict(list)
    total = collections.Counter()
    count = collections.Counter()
    with open(path, encoding='utf-8', errors='replace') as f:
        for line in f:
            if '"ph":"B"' not in line and '"ph":"E"' not in line:
                continue
            try:
                e = json.loads(line.strip().rstrip(','))
            except ValueError:
                continue
            tid = e['tid']
            if e['ph'] == 'B':
                stacks[tid].append((e['name'], e['ts']))
            elif stacks[tid]:
                name, ts = stacks[tid].pop()
                if ts >= cut:
                    n = re.sub(r'\s+', ' ', name).strip()[:110]
                    total[n] += e['ts'] - ts
                    count[n] += 1
    frames = count.get('update:', 0) or 1
    print(f'window {(t1 - cut) / 1000:.0f} ms, {frames} frames, {(t1 - cut) / 1000 / frames:.2f} ms a frame')
    for n, d in total.most_common(top):
        print(f'{d / 1000 / frames:8.3f} ms/frame  {count[n] / frames:6.1f}/frame  {n}')


if __name__ == '__main__':
    main()
