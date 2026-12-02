# Writes tests/fixtures/theme-mermaid-12.3.txt from the theme oracle dump:
# `>>> theme<TAB>overrides JSON`, then `name<TAB>String(value)` lines.
# usage: python3 theme/fixture.py oracle.json ../../tests/fixtures/theme-mermaid-12.3.txt
import json, sys
out = []
for c in json.load(open(sys.argv[1])):
    out.append('>>> %s\t%s' % (c['theme'], json.dumps(c['overrides'])))
    for k, v in c['vars'].items():
        out.append('%s\t%s' % (k, v.replace('\\', '\\\\').replace('\n', '\\n')))
open(sys.argv[2], 'w').write('\n'.join(out) + '\n')
