# Copies the bodies of `constructor()` and `updateColors()` of Mermaid's theme
# classes into src/theme/js/, without comments, for the theme interpreter in
# src/theme/js.rs. `calculate()` and the helpers are ported in Rust.
# usage: python3 extract.py <mermaid checkout>
# Mermaid is MIT licensed, (c) Knut Sveidqvist and contributors.
import os, re, sys

THEMES = ['base', 'dark', 'default', 'forest', 'neutral', 'neo', 'neo-dark',
          'redux', 'redux-dark', 'redux-color', 'redux-dark-color']
src_dir = os.path.join(sys.argv[1], 'packages/mermaid/src/themes')
out_dir = os.path.join(os.path.dirname(__file__), '../../src/theme/js')

def strip_comments(s):
    out, i, q = [], 0, None
    while i < len(s):
        c = s[i]
        if q:
            out.append(c)
            if c == '\\':
                out.append(s[i + 1]); i += 2; continue
            if c == q:
                q = None
        elif c in '\'"`':
            q = c; out.append(c)
        elif s.startswith('//', i):
            while i < len(s) and s[i] != '\n':
                i += 1
            continue
        elif s.startswith('/*', i):
            i = s.index('*/', i) + 2
            continue
        else:
            out.append(c)
        i += 1
    return ''.join(out)

def body(s, head):
    start = s.index(head)
    i = s.index('{', start)
    depth = 0
    for j in range(i, len(s)):
        if s[j] == '{':
            depth += 1
        elif s[j] == '}':
            depth -= 1
            if depth == 0:
                return s[i + 1:j]
    raise ValueError(head)

def tidy(s):
    return '\n'.join(l.strip() for l in s.splitlines() if l.strip())

for name in THEMES:
    s = strip_comments(open(os.path.join(src_dir, f'theme-{name}.js')).read())
    consts = {}
    for k, v in re.findall(r"export const (\w+) = '([^']*)'", strip_comments(
            open(os.path.join(src_dir, 'erDiagram-oldHardcodedValues.ts')).read())):
        consts[k] = v
    text = tidy(body(s, 'constructor()')) + '\n@@\n' + tidy(body(s, 'updateColors()')) + '\n'
    for k, v in consts.items():
        text = re.sub(r'\b%s\b' % k, repr(v), text)
    open(os.path.join(out_dir, f'{name}.js'), 'w').write(text)
    print(name, len(text))
