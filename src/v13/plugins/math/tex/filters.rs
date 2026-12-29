//! What MathJax does to the tree once it is read: `FilterUtil.ts` and the filters of packages.

use super::{class, Id, Kind, Refused, Res, Tree, Val};

/// The deepest tree drawn, counting every element.
const MAX_TREE_DEPTH: usize = 120;

pub(super) fn run(tree: &mut Tree, root: Id, display: bool) -> Res {
    check_depth(tree, root)?;
    clean_scripts(tree, root)?;
    fix_prescripts(tree, root);
    tree.inherit(root, &Vec::new(), display, 0, false)?;
    check_script_level(tree, root);
    filter_nonscript(tree, root);
    move_limits(tree, root);
    clean_stretchy(tree, root);
    clean_attributes(tree, root);
    combine_relations(tree, root);
    embolden(tree, root);
    // `\nonscript` may have taken a part away.
    let whole = tree.walk(root).into_iter().all(|id| tree.is_whole(id));
    whole.then_some(()).ok_or(Refused)
}

fn check_depth(tree: &Tree, root: Id) -> Res {
    let mut todo = vec![(root, 0)];
    while let Some((id, depth)) = todo.pop() {
        if depth > MAX_TREE_DEPTH {
            return Err(Refused);
        }
        todo.extend(tree[id].children.iter().flatten().map(|&c| (c, depth + 1)));
    }
    Ok(())
}

/// `getList`: the elements of the tree `keep` wants, in the order they were made.
fn list(tree: &Tree, root: Id, keep: impl Fn(&Tree, Id) -> bool) -> Vec<Id> {
    let mut ids = tree.walk(root);
    ids.retain(|&id| keep(tree, id));
    ids.sort_unstable();
    ids
}

/// `node.attributes = old.attributes`, with its properties.
fn copy_attributes(tree: &mut Tree, from: Id, to: Id) {
    tree[to].attrs = tree[from].attrs.clone();
    for (name, value) in tree[from].props.clone() {
        tree.set_prop(to, name, value);
    }
}

fn swap(tree: &mut Tree, old: Id, new: Id) {
    copy_attributes(tree, old, new);
    if let Some(parent) = tree[old].parent {
        tree.replace(parent, new, old);
    }
}

/// `cleanSubSup`: scripts with only one of two become the simpler element.
fn clean_scripts(tree: &mut Tree, root: Id) -> Res {
    for (kind, low, high) in [
        (Kind::Msubsup, Kind::Msub, Kind::Msup),
        (Kind::Munderover, Kind::Munder, Kind::Mover),
    ] {
        for old in list(tree, root, |tree, id| tree[id].kind == kind) {
            let base = tree.child(old, 0).ok_or(Refused)?;
            let (kind, script) = match (tree.child(old, 1), tree.child(old, 2)) {
                (Some(_), Some(_)) => continue,
                (Some(script), None) => (low, script),
                (None, Some(script)) => (high, script),
                (None, None) => return Err(Refused),
            };
            let new = tree.node(kind, &[base, script]);
            swap(tree, old, new);
        }
    }
    Ok(())
}

fn fix_prescripts(tree: &mut Tree, root: Id) {
    for id in list(tree, root, |tree, id| tree.prop_true(id, "fixPrescript")) {
        let empty = [1, 2].map(|at| tree.child(id, at).is_none());
        if empty == [true, true] {
            tree[id].children.drain(1..3);
            continue;
        }
        for (at, empty) in [1, 2].into_iter().zip(empty) {
            if empty {
                let none = tree.bare(Kind::None);
                tree.set_child(id, at, Some(none));
            }
        }
    }
}

/// `checkScriptlevel`: styles that change nothing go.
fn check_script_level(tree: &mut Tree, root: Id) {
    for id in list(tree, root, |tree, id| tree[id].kind == Kind::Mstyle) {
        let [Some(child)] = tree[tree.holder(id)].children[..] else {
            continue;
        };
        let attrs = &mut tree[id].attrs;
        for name in ["displaystyle", "scriptlevel"] {
            if attrs.has(name) && attrs.explicit(name) == attrs.inherited(name) {
                attrs.unset(name);
            }
        }
        if attrs.explicit.is_empty() {
            if let Some(parent) = tree[id].parent {
                tree.replace(parent, child, id);
            }
        }
    }
}

/// `filterNonscript`: no space in scripts after `\nonscript`.
fn filter_nonscript(tree: &mut Tree, root: Id) {
    for id in list(tree, root, |tree, id| tree.prop_true(id, "nonscript")) {
        let Some(parent) = tree[id].parent else {
            continue;
        };
        let script = matches!(tree[id].attrs.get("scriptlevel"), Some(Val::Num(n)) if *n > 0.0);
        if script {
            tree[parent].children.retain(|c| *c != Some(id));
        } else if tree[id].kind == Kind::Mrow {
            if let Some(child) = tree.child(id, 0) {
                tree.replace(parent, child, id);
            }
        }
    }
}

/// `moveLimits`: limits go beside an operator in running text.
fn move_limits(tree: &mut Tree, root: Id) {
    for (kind, scripts) in [
        (Kind::Munderover, Kind::Msubsup),
        (Kind::Munder, Kind::Msub),
        (Kind::Mover, Kind::Msup),
    ] {
        for old in list(tree, root, |tree, id| tree[id].kind == kind) {
            let Some(base) = tree.child(old, 0) else {
                continue;
            };
            if tree[old].attrs.truthy("displaystyle")
                || !tree.prop_true(base, "movablelimits")
                || tree[tree.core_mo(base)].attrs.has("movablelimits")
            {
                continue;
            }
            let children: Vec<Id> = tree[old].children.iter().copied().flatten().collect();
            let new = tree.node(scripts, &children);
            swap(tree, old, new);
        }
    }
}

/// `cleanStretchy`: the characters typed as they are do not stretch.
fn clean_stretchy(tree: &mut Tree, root: Id) {
    for id in list(tree, root, |tree, id| tree.prop_true(id, "fixStretchy")) {
        if tree
            .form(id)
            .is_some_and(|op| super::super::mml::operator_flag(op, "stretchy"))
        {
            tree.set(id, "stretchy", false);
        }
        tree.remove_prop(id, "fixStretchy");
    }
}

/// `cleanAttributes`: drops the attributes equal to what is inherited.
fn clean_attributes(tree: &mut Tree, root: Id) {
    for id in tree.walk(root) {
        let keep = tree
            .prop(id, "keep-attrs")
            .map_or(String::new(), |v| v.text().into_owned());
        let attrs = &mut tree[id].attrs;
        let same: Vec<&str> = attrs
            .explicit
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| {
                !keep.split(' ').any(|k| k == *name) && attrs.get(name) == attrs.inherited(name)
            })
            .collect();
        for name in same {
            attrs.unset(name);
        }
    }
}

/// `combineRelations`: relations in a row are one.
fn combine_relations(tree: &mut Tree, root: Id) {
    for mo in list(tree, root, |tree, id| tree[id].kind == Kind::Mo) {
        let Some(row) = tree[mo].parent.filter(|&p| tree[p].kind.is_row()) else {
            continue;
        };
        if tree.class(mo) != Some(class::REL) {
            continue;
        }
        let Some(at) = tree[row].children.iter().position(|c| *c == Some(mo)) else {
            continue;
        };
        let variant = tree.prop(mo, "variantForm").cloned();
        while let Some(next) = tree.child(row, at + 1) {
            if tree[next].kind != Kind::Mo || tree.class(next) != Some(class::REL) {
                break;
            }
            if variant != tree.prop(next, "variantForm").cloned() || !same_look(tree, mo, next) {
                if !tree[mo].attrs.has("rspace") {
                    tree.set(mo, "rspace", "0pt");
                }
                if !tree[next].attrs.has("lspace") {
                    tree.set(next, "lspace", "0pt");
                }
                break;
            }
            let text = std::mem::take(&mut tree[next].text);
            tree[mo].text.push_str(&text);
            for name in ["stretchy", "rspace"] {
                if let Some(value) = tree[next].attrs.explicit(name).cloned() {
                    tree.set(mo, name, value);
                }
            }
            for (name, value) in tree[next].props.clone() {
                // Only the operator made bold is known to be.
                if name != "fixBold" {
                    tree.set_prop(mo, name, value);
                }
            }
            tree[row].children.remove(at + 1);
            tree[next].parent = None;
            tree.set_prop(mo, "texClass", f64::from(class::REL));
        }
        let form = tree.forms(mo)[0];
        tree[mo].attrs.set_inherited("form", form);
    }
}

/// `_compareExplicit`.
fn same_look(tree: &Tree, a: Id, b: Id) -> bool {
    let names = |id: Id, space: &str| -> Vec<&'static str> {
        tree[id]
            .attrs
            .explicit
            .iter()
            .filter(|(name, value)| *name != space && (*name != "stretchy" || value.truthy()))
            .map(|(name, _)| *name)
            .collect()
    };
    let (first, second) = (names(a, "lspace"), names(b, "rspace"));
    first.len() == second.len()
        && first
            .iter()
            .all(|name| tree[a].attrs.explicit(name) == tree[b].attrs.explicit(name))
}

/// `rewriteBoldTokens`.
fn embolden(tree: &mut Tree, root: Id) {
    for id in list(tree, root, |tree, id| tree.prop_true(id, "fixBold")) {
        let bold = match &*tree[id].attrs.text("mathvariant") {
            "normal" => "bold",
            "italic" | "-tex-mathit" => "bold-italic",
            "fraktur" => "bold-fraktur",
            "script" => "bold-script",
            "sans-serif" => "bold-sans-serif",
            "-tex-calligraphic" => "-tex-bold-calligraphic",
            "-tex-oldstyle" => "-tex-bold-oldstyle",
            _ => continue,
        };
        tree.set(id, "mathvariant", bold);
        tree.remove_prop(id, "fixBold");
    }
}
