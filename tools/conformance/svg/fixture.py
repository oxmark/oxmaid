# Writes tests/fixtures/svg/<type>.txt from two oracle runs: for each case
# Mermaid renders, `>>> source` (escaped) then the FNV-1a 64 hash and length
# of the SVG and a status: `gap` until oxmaid matches it (the test rewrites
# statuses with OXMAID_SVG_RESTATUS=1), `random` when the two Mermaid runs
# differ (random ids or layout), in which case it is only checked to render.
# Existing statuses are kept for unchanged cases.
# usage: python3 svg/fixture.py oracle.json oracle2.json ../../tests/fixtures/svg
import collections, json, os, sys

def esc(s):
    return s.replace('\\', '\\\\').replace('\n', '\\n').replace('\t', '\\t')

def fnv1a64(b):
    h = 0xcbf29ce484222325
    for x in b:
        h = ((h ^ x) * 0x100000001b3) & 0xffffffffffffffff
    return h

a, b, out_dir = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), sys.argv[3]
by_type = collections.defaultdict(list)
for x, y in zip(a, b):
    if 'svg' not in x:
        continue
    by_type[x['type']].append((x, 'random' if x.get('svg') != y.get('svg') else None))
for t, cases in by_type.items():
    path = os.path.join(out_dir, t + '.txt')
    old = {}
    if os.path.exists(path):
        lines = open(path).read().split('\n')
        for head, data in zip(lines[::2], lines[1::2]):
            old[(head, data.rsplit('\t', 1)[0])] = data.rsplit('\t', 1)[1]
    lines = []
    for c, status in cases:
        body = c['svg'].encode()
        head = '>>> ' + esc(c['src'])
        data = f'{fnv1a64(body):016x}\t{len(body)}'
        lines += [head, f"{data}\t{status or old.get((head, data), 'gap')}"]
    open(path, 'w').write('\n'.join(lines) + '\n')
    print(t, len(cases))
