//! Merge against the last common snapshot. Never replay a user's undo or cut on another device.
use super::files::Content;
use crate::canvas::{CanvasDoc, Edge, Node};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct SaveCopies {
    local: bool,
    remote: bool,
}

fn rows<'a, T: Clone + PartialEq>(
    base: &'a [T],
    local: &'a [T],
    remote: &'a [T],
    id: impl Fn(&'a T) -> &'a str,
    save: &mut SaveCopies,
) -> Vec<T> {
    let index = |items: &'a [T]| -> HashMap<&str, &T> {
        items.iter().map(|item| (id(item), item)).collect()
    };
    let (b, l, r) = (index(base), index(local), index(remote));
    // The stacking order from the side that reordered wins. Append new items once.
    let common = |x: &&str| b.contains_key(*x) && l.contains_key(*x) && r.contains_key(*x);
    let order = |items: &'a [T]| items.iter().map(&id).filter(common).collect::<Vec<_>>();
    let (bo, lo, ro) = (order(base), order(local), order(remote));
    let (first, second) = if lo != bo && ro == bo {
        (local, remote)
    } else {
        if lo != bo && lo != ro {
            save.local = true;
        }
        (remote, local)
    };
    let mut seen = HashSet::new();
    first
        .iter()
        .chain(second)
        .filter_map(|item| {
            let key = id(item);
            if !seen.insert(key) {
                return None;
            }
            let (before, ours, theirs) = (b.get(key), l.get(key), r.get(key));
            let chosen = if ours == before || ours == theirs {
                theirs
            } else if theirs == before {
                ours
            } else if ours.is_none() {
                // Keep the deletion on the board but recover the simultaneous edit.
                save.remote = true;
                None
            } else {
                save.local = true;
                theirs
            };
            chosen.copied().cloned()
        })
        .collect()
}

/// Returns the current board and whole snapshots to keep as recoverable conflict boards.
pub(super) fn merge(
    base: Option<&Content>,
    local: Option<&Content>,
    remote: Option<&Content>,
) -> (Option<Content>, Vec<Content>) {
    if local == remote || local == base {
        return (remote.cloned(), vec![]);
    }
    if remote == base {
        return (local.cloned(), vec![]);
    }
    if let (None, Some(l), Some(r)) = (base, local, remote) {
        // An interrupted initial upload was edited on both sides. The remote
        // board remains live. Retain our unconfirmed edits in a separate copy.
        return (Some(r.clone()), vec![l.clone()]);
    }
    let (Some(b), Some(l), Some(r)) = (base, local, remote) else {
        return (None, local.into_iter().chain(remote).cloned().collect());
    };
    let mut save = SaveCopies::default();
    let nodes = rows(
        &b.doc.nodes,
        &l.doc.nodes,
        &r.doc.nodes,
        |n: &Node| &n.id,
        &mut save,
    );
    let mut edges = rows(
        &b.doc.edges,
        &l.doc.edges,
        &r.doc.edges,
        |e: &Edge| &e.id,
        &mut save,
    );
    let live: HashSet<_> = nodes.iter().map(|n| &n.id).collect();
    let deleted: HashSet<_> = b
        .doc
        .nodes
        .iter()
        .map(|n| &n.id)
        .filter(|id| !live.contains(id))
        .collect();
    edges.retain(|e| {
        if deleted.contains(&e.from_node) || deleted.contains(&e.to_node) {
            save.local |= l.doc.edges.contains(e);
            save.remote |= r.doc.edges.contains(e);
            return false;
        }
        true
    });
    let title = if r.title == b.title {
        l.title.clone()
    } else {
        save.local |= l.title != b.title && l.title != r.title;
        r.title.clone()
    };
    let extra = if r.doc.extra == b.doc.extra {
        l.doc.extra.clone()
    } else {
        save.local |= l.doc.extra != b.doc.extra && l.doc.extra != r.doc.extra;
        r.doc.extra.clone()
    };
    let mut copies = Vec::new();
    if save.local {
        copies.push(l.clone());
    }
    if save.remote {
        copies.push(r.clone());
    }
    (
        Some(Content {
            title,
            doc: CanvasDoc {
                nodes,
                edges,
                extra,
            },
        }),
        copies,
    )
}
