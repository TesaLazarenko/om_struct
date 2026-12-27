// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The C3 algorithm that Python uses for the order of base classes.

use std::hash::Hash;

use rustc_hash::FxHashMap;

/// Merges the orders of the bases and the list of the bases; `None` when no order fits them all.
pub(crate) fn merge<T: Clone + Eq + Hash>(sequences: Vec<Vec<T>>) -> Option<Vec<T>> {
    let mut blocked: FxHashMap<T, usize> = FxHashMap::default();
    for item in sequences
        .iter()
        .flat_map(|sequence| sequence.iter().skip(1))
    {
        *blocked.entry(item.clone()).or_default() += 1;
    }
    let mut rest: Vec<_> = sequences
        .into_iter()
        .map(|sequence| sequence.into_iter().peekable())
        .collect();
    let mut result = Vec::new();
    loop {
        let mut heads = rest
            .iter_mut()
            .filter_map(|sequence| sequence.peek())
            .peekable();
        if heads.peek().is_none() {
            return Some(result);
        }
        let is_free = |head: &&T| blocked.get(*head).is_none_or(|count| *count == 0);
        let next = heads.find(is_free)?.clone();
        for sequence in &mut rest {
            if sequence.next_if_eq(&next).is_some()
                && let Some(head) = sequence.peek()
                && let Some(count) = blocked.get_mut(head)
            {
                *count -= 1;
            }
        }
        result.push(next);
    }
}

/// Merges, or lists every item once in the order of appearance when no order is right.
pub(crate) fn merge_or_list<T: Clone + Eq + Hash>(sequences: Vec<Vec<T>>) -> (Vec<T>, bool) {
    if let Some(order) = merge(sequences.clone()) {
        return (order, true);
    }
    let mut order = Vec::new();
    for item in sequences.into_iter().flatten() {
        if !order.contains(&item) {
            order.push(item);
        }
    }
    (order, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diamond_keeps_the_common_base_last() {
        let order = merge(vec![
            vec!['b', 'a', 'o'],
            vec!['c', 'a', 'o'],
            vec!['b', 'c'],
        ]);
        assert_eq!(order, Some(vec!['b', 'c', 'a', 'o']));
    }

    #[test]
    fn contradicting_orders_do_not_merge() {
        let sequences = vec![vec!['a', 'b'], vec!['b', 'a']];
        assert_eq!(merge(sequences.clone()), None);
        assert_eq!(merge_or_list(sequences), (vec!['a', 'b'], false));
    }
}
