"""Compacts recorded `routeGridEdges` calls into the router's test fixture.

usage: python3 grid-router-fixture.py out.json calls.json [calls.json ...]

Each input is a list of {file, input: {layout, result}, output|error} as
recorded by patching Mermaid 12.4.1's `routeGridEdges` (see
tests/fixtures/grid/README.md). The output keeps only what the router reads.
"""
import json
import sys


def num(v):
    if isinstance(v, dict) and '$num' in v:
        return v['$num']
    return v


def compact(call):
    layout = call['input']['layout']
    result = call['input']['result']
    nodes = []
    for n in layout['nodes']:
        t = n.get('groupTitleRect')
        nodes.append([
            n['id'], num(n.get('x')), num(n.get('y')), num(n.get('width')), num(n.get('height')),
            1 if n.get('isGroup') else 0, n.get('parentId'),
            [num(t['left']), num(t['right']), num(t['top']), num(t['bottom'])] if t else None,
            1 if n.get('isEdgeLabel') else 0,
        ])
    edges = [[e['id'], e.get('start'), e.get('end')] for e in layout['edges']]
    containers = []
    for cid, c in result['containers']['$map']:
        containers.append([cid] + [num(c[k]) for k in (
            'left', 'top', 'width', 'height', 'contentLeft', 'contentTop', 'contentRight',
            'contentBottom')] + [[num(v) for v in c['verticalCorridors']],
                                 [num(v) for v in c['horizontalCorridors']]])
    items = []
    for iid, m in result['itemMeta']['$map']:
        items.append([iid, m['containerId']] + [num(m[k]) for k in (
            'row', 'column', 'cellLeft', 'cellTop', 'cellWidth', 'cellHeight', 'leftCorridorX',
            'rightCorridorX', 'topCorridorY', 'bottomCorridorY')])
    loops = [[eid] + [num(r[k]) for k in ('along', 'cross', 'startInset', 'endInset',
                                          'requiredAlongSpan')]
             for eid, r in result['labelRequirements']['selfLoops']['$map']]
    out = {'file': call.get('file', ''), 'nodes': nodes, 'edges': edges,
           'containers': containers, 'items': items, 'selfLoops': loops}
    if 'error' in call:
        out['error'] = call['error']
    else:
        out['points'] = [[[num(p['x']), num(p['y'])] for p in (e.get('points') or [])]
                         for e in call['output']['edges']]
    return out


def main():
    cases = []
    for path in sys.argv[2:]:
        for call in json.load(open(path)):
            cases.append(compact(call))
    with open(sys.argv[1], 'w') as f:
        f.write('[\n')
        f.write(',\n'.join(json.dumps(c, separators=(',', ':')) for c in cases))
        f.write('\n]\n')
    print(len(cases), 'calls')


main()
