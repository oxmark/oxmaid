# Builds the SVG conformance inputs: every `.mmd` file of Mermaid's e2e corpus
# for the diagram types checked by tests/svg_conformance.rs (MIT licensed,
# (c) Knut Sveidqvist and contributors).
# Cases of our own, laid out like the corpus, follow from svg/extra/.
# usage: python3 svg/inputs.py <mermaid checkout> inputs.json
import glob, json, os, sys

# e2e corpus directory -> fixture name (tests/fixtures/svg/<name>.txt)
TYPES = {
    'agentflow': 'agentflow', 'architecture': 'architecture', 'block': 'block', 'c4': 'c4',
    'class-diagram': 'class', 'cynefin': 'cynefin', 'er-diagram': 'er', 'eventmodeling': 'event_modeling',
    'flowchart': 'flowchart', 'gantt': 'gantt', 'git': 'gitgraph', 'grid': 'grid', 'info': 'info', 'ishikawa': 'ishikawa',
    'journey': 'journey', 'kanban': 'kanban', 'mindmap': 'mindmap', 'packet': 'packet',
    'pie': 'pie', 'quadrant-chart': 'quadrant_chart', 'radar': 'radar', 'railroad': 'railroad',
    'requirement': 'requirement', 'sankey': 'sankey', 'sequence': 'sequence', 'state-diagram': 'state',
    'state-diagram-v2': 'state', 'swimlanes': 'swimlane', 'timeline': 'timeline',
    'tree-view': 'tree_view', 'treemap': 'treemap', 'usecase': 'usecase', 'venn': 'venn',
    'wardley': 'wardley', 'xychart': 'xychart',
}
root = os.path.join(sys.argv[1], 'e2e/diagrams')
extra = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'extra')
out = []
for d, name in TYPES.items():
    for base in (root, extra):
        for f in sorted(glob.glob(f'{base}/{d}/**/*.mmd', recursive=True)):
            out.append({'type': name, 'file': os.path.relpath(f, base), 'src': open(f).read()})
json.dump(out, open(sys.argv[2], 'w'))
print(len(out))
