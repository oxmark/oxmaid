# Mermaid theme classes

Each file is the body of one of Mermaid 12.3's theme classes
(`packages/mermaid/src/themes/theme-*.js`, MIT licensed, © Knut Sveidqvist
and contributors): the constructor, a `@@` line, then `updateColors`.
`src/theme/js.rs` runs them to derive theme variables exactly as Mermaid does.

Regenerate them with `python3 tools/themes/extract.py <mermaid checkout>`;
do not edit them by hand.
