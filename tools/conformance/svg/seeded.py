# Writes tests/fixtures/svg-seeded/<type>.txt: the cases of tests/fixtures/svg
# whose Mermaid output is random (rough.js shapes, random ids), rendered again
# with `%%{init: {"handDrawnSeed": 1}}%%`, which makes rough.js deterministic.
# Each case is `>>> source` (escaped, directive included) then the FNV-1a 64
# hash and length of the SVG, the hash of the SVG with every path `d`
# attribute emptied (`masked`), and a status:
#
# - `ok`: oxmaid must render the same bytes;
# - `masked`: oxmaid must match everything but the path data;
# - `gap`: a known difference, still to be closed;
# - `random`: Mermaid still differs between two seeded runs, or the output
#   depends on the date (gantt).
#
# Existing statuses are kept for unchanged cases.
# usage: python3 svg/seeded.py oracle.json oracle2.json ../../tests/fixtures/svg-seeded
#   where the oracle inputs come from `svg/seeded.py --inputs ../../tests/fixtures/svg in.json`
import collections, json, os, re, sys

D = '%%{init: {"handDrawnSeed": 1}}%%\n'

def esc(s):
    return s.replace('\\', '\\\\').replace('\n', '\\n').replace('\t', '\\t')

def unesc(s):
    out, i = [], 0
    while i < len(s):
        if s[i] == '\\' and i + 1 < len(s):
            out.append({'n': '\n', 't': '\t'}.get(s[i + 1], s[i + 1]))
            i += 2
        else:
            out.append(s[i])
            i += 1
    return ''.join(out)

def fnv1a64(b):
    h = 0xcbf29ce484222325
    for x in b:
        h = ((h ^ x) * 0x100000001b3) & 0xffffffffffffffff
    return h

def mask(svg):
    return re.sub(r' d="[^"]*"', ' d=""', svg)

def seeded(src):
    m = re.match(r'(\s*---\n.*?\n---[ \t]*\n)(.*)', src, re.S)
    return m.group(1) + D + m.group(2) if m else D + src

if sys.argv[1] == '--inputs':
    cases = []
    for name in sorted(os.listdir(sys.argv[2])):
        lines = open(os.path.join(sys.argv[2], name)).read().split('\n')
        for head, data in zip(lines[::2], lines[1::2]):
            if data.endswith('\trandom'):
                cases.append({'type': name[:-4], 'src': seeded(unesc(head[4:]))})
    json.dump(cases, open(sys.argv[3], 'w'))
    print(len(cases))
    sys.exit()

a, b, out_dir = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), sys.argv[3]
os.makedirs(out_dir, exist_ok=True)
# Gantt charts draw today's date, so their output changes from day to day.
TIME_DEPENDENT = {'gantt'}
by_type = collections.defaultdict(list)
for x, y in zip(a, b):
    if 'svg' not in x:
        continue
    random = x['svg'] != y.get('svg') or x['type'] in TIME_DEPENDENT
    by_type[x['type']].append((x, 'random' if random else None))
for t, cases in sorted(by_type.items()):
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
        data = f"{fnv1a64(body):016x}\t{len(body)}\t{fnv1a64(mask(c['svg']).encode()):016x}"
        lines += [head, f"{data}\t{status or old.get((head, data), 'gap')}"]
    open(path, 'w').write('\n'.join(lines) + '\n')
    print(t, len(cases))
