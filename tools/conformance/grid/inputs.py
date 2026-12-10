# Grid step-oracle inputs: the e2e grid corpus and the layout-tests grid cases.
# usage: python3 grid/inputs.py cases.json (with Mermaid checked out at /tmp/mermaid)
import glob, json, os, sys
m = '/tmp/mermaid'
out = []
for f in sorted(glob.glob(f'{m}/e2e/diagrams/grid/**/*.mmd', recursive=True), key=lambda p: os.path.basename(p)):
    out.append({'type': 'grid', 'file': os.path.relpath(f, m + '/e2e/diagrams'), 'src': open(f).read()})
for f in sorted(glob.glob(f'{m}/e2e/platform/dev-diagrams/layout-tests/grid/*.mmd')):
    out.append({'type': 'grid-extra', 'file': os.path.basename(f), 'src': open(f).read()})
json.dump(out, open(sys.argv[1], 'w'))
print(len(out))
