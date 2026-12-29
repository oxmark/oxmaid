//! Trees as text outlines: `packages/shared/src/ascii/outline.ts`.

/// `OutlineRow`: a node's connectors, those continued on extra label lines, and the ones of a
/// blank row above it.
#[derive(Debug, Clone)]
pub(crate) struct OutlineRow<T> {
    pub node: T,
    pub prefix: String,
    pub continuation: String,
    pub above: String,
}

/// `outlineRows`: each root's tree in display order, given to `visit` row by row.
pub(crate) fn outline_rows<T: Copy, E>(
    roots: &[T],
    children_of: impl Fn(T) -> Vec<T>,
    unicode: bool,
    narrow: bool,
    mut visit: impl FnMut(OutlineRow<T>) -> Result<(), E>,
) -> Result<(), E> {
    let (tee, end, bar, blank, stem) = match (unicode, narrow) {
        (true, false) => ("├── ", "└── ", "│   ", "    ", "│"),
        (true, true) => ("├ ", "└ ", "│ ", "  ", "│"),
        (false, false) => ("|-- ", "`-- ", "|   ", "    ", "|"),
        (false, true) => ("| ", "` ", "| ", "  ", "|"),
    };
    let mut stack: Vec<OutlineRow<T>> = roots
        .iter()
        .rev()
        .map(|&node| OutlineRow {
            node,
            prefix: String::new(),
            continuation: String::new(),
            above: String::new(),
        })
        .collect();
    while let Some(row) = stack.pop() {
        for (i, &child) in children_of(row.node).iter().rev().enumerate() {
            let last = i == 0;
            let c = &row.continuation;
            stack.push(OutlineRow {
                node: child,
                prefix: format!("{c}{}", if last { end } else { tee }),
                continuation: format!("{c}{}", if last { blank } else { bar }),
                above: format!("{c}{stem}"),
            });
        }
        visit(row)?;
    }
    Ok(())
}
