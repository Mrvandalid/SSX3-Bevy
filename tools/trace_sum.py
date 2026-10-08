"""Sums a Chrome trace's spans by name (ssx3-game built with bevy/trace_chrome; AGENTS.md).

python -I tools/trace_sum.py trace-*.json <from fraction> <how many>: the
spans that start after that fraction of the recording (0.5: its second half,
past the loading), their total time and count, the longest first.
"""
import sys, json, collections, re
path = sys.argv[1]
# first pass: time range
evs = []
stacks = collections.defaultdict(list)
total = collections.Counter(); count = collections.Counter()
tmin, tmax = None, None
with open(path, encoding='utf-8') as f:
    for line in f:
        line = line.strip().rstrip(',')
        if not line.startswith('{'): continue
        try: e = json.loads(line)
        except Exception: continue
        ph = e.get('ph')
        if ph not in ('B', 'E'): continue
        ts = e['ts']; tid = e['tid']
        if tmin is None: tmin = ts
        tmax = ts
        if ph == 'B': stacks[tid].append((e['name'], ts))
        elif stacks[tid]:
            name, t0 = stacks[tid].pop()
            evs.append((t0, ts - t0, name, tid))
cut = tmin + (tmax - tmin) * float(sys.argv[2])
span = tmax - cut
for t0, d, name, tid in evs:
    if t0 < cut: continue
    n = re.sub(r'\s+', ' ', name)[:110]
    total[n] += d; count[n] += 1
frames = count.get('main app', 0) or max(1, count.get('frame', 0))
print('window %.1f ms' % (span / 1000), 'frames(main app spans):', count.get('main app'), 'render spans:', count.get('render app'))
for n, d in total.most_common(int(sys.argv[3])):
    print('%9.1f ms  %6d  %s' % (d / 1000, count[n], n))
