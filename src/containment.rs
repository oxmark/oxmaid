//! `containment.ts` (Mermaid 12.4.1): keeps a container from being nested
//! inside itself, which made the layouts loop forever.

use std::collections::HashMap;

/// `wouldCreateContainmentCycle`: true when `parent` is `child` itself or
/// one of its descendants, so making `parent` the parent of `child` would
/// close a containment cycle.
pub(crate) fn would_create_cycle(
    child: &str,
    parent: &str,
    parents: &HashMap<String, String>,
) -> bool {
    let mut visited = std::collections::HashSet::new();
    let mut current = Some(parent);
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        if id == child {
            return true;
        }
        current = parents.get(id).map(String::as_str);
    }
    false
}
