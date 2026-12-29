// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The nearest existing names to a mistaken one.

const MOST: usize = 5;

/// ` similar: ...` names, the nearest first; nothing when no name is near.
pub(crate) fn similar<'n>(wrong: &str, names: impl Iterator<Item = &'n str>) -> Vec<&'n str> {
    let limit = wrong.chars().count().div_ceil(3);
    let mut found: Vec<_> = names
        .filter(|name| *name != wrong)
        .filter_map(|name| Some((difference(wrong, name, limit)?, name)))
        .collect();
    found.sort_unstable();
    found.dedup();
    found.truncate(MOST);
    found.into_iter().map(|(_, name)| name).collect()
}

/// Smaller for nearer names; `None` for those that have nothing in common.
fn difference(wrong: &str, name: &str, limit: usize) -> Option<usize> {
    let edits = edits(wrong, name);
    if edits <= limit {
        return Some(edits);
    }
    let (shorter, longer) = if wrong.len() < name.len() {
        (wrong, name)
    } else {
        (name, wrong)
    };
    let is_part = shorter.trim_matches('_').len() > 3 && longer.contains(shorter.trim_matches('_'));
    is_part.then(|| limit + longer.len() - shorter.len())
}

/// The number of inserted, removed and replaced characters between two names.
fn edits(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (position, from) in left.chars().enumerate() {
        let mut diagonal = position;
        let mut before = position + 1;
        let mut next = vec![before];
        for (to, above) in right.iter().zip(row.iter().skip(1)) {
            let replaced = diagonal + usize::from(from != *to);
            before = replaced.min(above + 1).min(before + 1);
            diagonal = *above;
            next.push(before);
        }
        row = next;
    }
    row.last().copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_name_is_first() {
        let names = ["write", "action_confirm", "_action_confirm", "partner_id"];
        assert_eq!(
            similar("_acton_confirm", names.into_iter()),
            ["_action_confirm", "action_confirm"]
        );
        assert_eq!(edits("kitten", "sitting"), 3);
    }
}
