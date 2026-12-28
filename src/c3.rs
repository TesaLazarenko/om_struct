// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The C3 algorithm that Python uses for the order of base classes.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::hash::Hash;
use std::iter::successors;

use rustc_hash::FxHashMap;

/// An item of the merged sequences.
struct Item<T> {
    value: T,
    /// The first sequence that has the item.
    sequence: usize,
    /// How many items have to be taken before this one.
    blocked: usize,
    /// The last of the links to the items that stand right after this one.
    link: Option<usize>,
}

struct Link {
    item: usize,
    previous: Option<usize>,
}

/// Which item stands right after which one in the sequences.
struct Graph<T> {
    /// In the order of appearance.
    items: Vec<Item<T>>,
    links: Vec<Link>,
}

/// Merges the orders of the bases and the list of the bases; true when they agree. Otherwise lists
/// every item once in the order of appearance.
///
/// C3 takes the first head of the sequences that is in no tail. All sequences with such an item
/// have it as their head, so this is the unblocked item with the smallest first sequence.
pub(crate) fn merge_or_list<T: Clone + Eq + Hash>(
    sequences: impl IntoIterator<Item = impl IntoIterator<Item = T>>,
) -> (Vec<T>, bool) {
    let mut graph = Graph::new(sequences);
    let mut order = graph.sort();
    let is_exact = order.len() == graph.items.len();
    if !is_exact {
        order = (0..graph.items.len()).collect();
    }
    let items = order.into_iter().filter_map(|item| graph.items.get(item));
    (items.map(|item| item.value.clone()).collect(), is_exact)
}

impl<T: Clone + Eq + Hash> Graph<T> {
    fn new(sequences: impl IntoIterator<Item = impl IntoIterator<Item = T>>) -> Self {
        let mut graph = Self {
            items: Vec::new(),
            links: Vec::new(),
        };
        let mut positions = FxHashMap::default();
        for (sequence, values) in sequences.into_iter().enumerate() {
            let values = values.into_iter();
            let expected = values.size_hint().1.unwrap_or_default();
            positions.reserve(expected);
            graph.items.reserve(expected);
            graph.links.reserve(expected);
            let mut before = None;
            for value in values {
                let item = *positions.entry(value).or_insert_with_key(|value| {
                    graph.items.push(Item {
                        value: value.clone(),
                        sequence,
                        blocked: 0,
                        link: None,
                    });
                    graph.items.len() - 1
                });
                if let Some(before) = before {
                    graph.link(before, item);
                }
                before = Some(item);
            }
        }
        graph
    }
}

impl<T> Graph<T> {
    fn link(&mut self, before: usize, after: usize) {
        let Some(item) = self.items.get_mut(before) else {
            return;
        };
        let previous = item.link.replace(self.links.len());
        self.links.push(Link {
            item: after,
            previous,
        });
        if let Some(item) = self.items.get_mut(after) {
            item.blocked += 1;
        }
    }

    /// Positions of the items in the merged order; those that block each other are left out.
    fn sort(&mut self) -> Vec<usize> {
        let mut order = Vec::with_capacity(self.items.len());
        let free = self.items.iter().enumerate();
        let mut free: BinaryHeap<_> = free
            .filter(|(_, item)| item.blocked == 0)
            .map(|(position, item)| Reverse((item.sequence, position)))
            .collect();
        while let Some(Reverse((_, position))) = free.pop() {
            order.push(position);
            let last = self.items.get(position).and_then(|item| item.link);
            let last = last.and_then(|link| self.links.get(link));
            for link in successors(last, |link| self.links.get(link.previous?)) {
                let Some(item) = self.items.get_mut(link.item) else {
                    continue;
                };
                item.blocked -= 1;
                if item.blocked == 0 {
                    free.push(Reverse((item.sequence, link.item)));
                }
            }
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(sequences: &[&str]) -> (String, bool) {
        let (order, is_exact) = merge_or_list(sequences.iter().map(|sequence| sequence.chars()));
        (order.into_iter().collect(), is_exact)
    }

    #[test]
    fn a_diamond_keeps_the_common_base_last() {
        assert_eq!(merged(&["bao", "cao", "bc"]), ("bcao".into(), true));
    }

    #[test]
    fn the_first_sequence_with_a_free_head_goes_on() {
        assert_eq!(
            merged(&["axo", "byo", "cxo", "abc"]),
            ("abycxo".into(), true)
        );
    }

    #[test]
    fn contradicting_orders_are_listed() {
        assert_eq!(merged(&["ab", "ba"]), ("ab".into(), false));
        assert_eq!(merged(&["cab", "ba"]), ("cab".into(), false));
        assert_eq!(merged(&["b", "b", "bb"]), ("b".into(), false));
    }
}
