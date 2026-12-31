// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Search for names of groups in a text without parsing it.

use std::ops::Range;

use super::QUESTIONS;
use crate::text::Name;

/// Whether a string holds only names that look like ids of groups.
pub(super) fn is_list_of_groups(text: &str) -> bool {
    text.split(',').all(|name| {
        let name = name.trim().trim_start_matches('!');
        name.contains("group")
            && name.split_once('.').is_some_and(|(module, name)| {
                [module, name]
                    .iter()
                    .all(|part| !part.is_empty() && part.chars().all(is_of_name))
            })
    })
}

fn is_of_name(sign: char) -> bool {
    sign.is_ascii_alphanumeric() || sign == '_'
}

/// The names in quotes that look like ids of groups, also in lists: `"!a.group_b,a.group_c"`.
fn quoted(text: &str) -> impl Iterator<Item = &str> {
    let is_edge =
        |sign: Option<char>| sign.is_some_and(|sign| matches!(sign, '\'' | '"' | '`' | ',' | '!'));
    text.match_indices('.').filter_map(move |(dot, _)| {
        let (before, after) = (text.get(..dot)?, text.get(dot + 1..)?);
        let module = before.trim_end_matches(is_of_name);
        let rest = after.trim_start_matches(is_of_name);
        let name = text.get(module.len()..text.len() - rest.len())?;
        let is_named = is_edge(module.trim_end().chars().next_back())
            && is_edge(rest.trim_start().chars().next());
        (is_named && is_list_of_groups(name)).then_some(name)
    })
}

/// Where a part of a text starts in it.
pub(super) fn offset(text: &str, part: &str) -> usize {
    part.as_ptr().addr() - text.as_ptr().addr()
}

/// Ranges of a text that do not overlap, by their starts.
pub(super) struct Ranges(Vec<Range<usize>>);

impl Ranges {
    /// The arguments of questions and of `ref`.
    fn of_arguments(text: &str) -> Self {
        let methods = QUESTIONS.into_iter().chain(["ref", "hasGroup"]);
        let lists = methods.flat_map(|method| arguments_of(text, method));
        let mut ranges: Vec<_> = lists
            .map(|list| (offset(text, list), list.len()))
            .map(|(start, length)| start..start + length)
            .collect();
        ranges.sort_unstable_by_key(|range| range.start);
        Self(ranges)
    }

    /// Comments of a script or of a template.
    pub(super) fn of_comments(text: &str) -> Self {
        const KINDS: [(&str, &str); 3] = [("//", "\n"), ("/*", "*/"), ("<!--", "-->")];
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for (at, _) in text.match_indices(['/', '<']) {
            let end = ranges.last().map_or(0, |last| last.end);
            let (before, rest) = text.split_at(at);
            let kind = KINDS.iter().find(|(opening, _)| rest.starts_with(opening));
            // `//` of an address and `/*` of a path follow other signs.
            let is_free = at == end || before.chars().next_back().is_none_or(char::is_whitespace);
            if let Some((_, end)) = kind.filter(|_| is_free && at >= end) {
                let length = rest
                    .find(end)
                    .map_or(rest.len(), |length| length + end.len());
                ranges.push(at..at + length);
            }
        }
        Self(ranges)
    }

    pub(super) fn has(&self, place: usize) -> bool {
        let next = self.0.partition_point(|range| range.start <= place);
        let last = next.checked_sub(1).and_then(|last| self.0.get(last));
        last.is_some_and(|range| range.contains(&place))
    }
}

/// The names of groups in quotes that no question and no `ref` takes.
pub(super) fn names_outside_calls(text: &str) -> Vec<&str> {
    let arguments = Ranges::of_arguments(text);
    quoted(text)
        .filter(|name| !arguments.has(offset(text, name)))
        .collect()
}

/// A group that a question names.
pub(super) struct Asked {
    pub(super) group: Name,
    /// Whether `!` leaves its users out.
    pub(super) is_excluded: bool,
}

/// The groups in the argument of a question, `!base.group_portal,base.group_user`.
pub(super) fn asked(list: &str) -> impl Iterator<Item = Asked> {
    let is_foreign = |sign: char| sign.is_whitespace() || "(){}$;'\"`".contains(sign);
    list.split(',')
        .map(str::trim)
        .map(|written| (written.trim_start_matches('!'), written.starts_with('!')))
        .filter(move |(name, _)| !matches!(*name, "" | ".") && !name.contains(is_foreign))
        .map(|(name, is_excluded)| Asked {
            group: name.into(),
            is_excluded,
        })
}

/// The first arguments of the calls of a function in a text, when they are strings.
pub(super) fn arguments_of<'t>(text: &'t str, function: &str) -> impl Iterator<Item = &'t str> {
    let calls = text
        .match_indices(function.to_owned().as_str())
        .filter(|(start, _)| {
            let before = text.get(..*start);
            !before.is_some_and(|before| before.ends_with(is_of_name))
        })
        .map(|(start, name)| start + name.len())
        .collect::<Vec<_>>();
    calls.into_iter().filter_map(move |end| {
        let rest = text
            .get(end..)?
            .trim_start()
            .strip_prefix('(')?
            .trim_start();
        let quote = rest
            .chars()
            .next()
            .filter(|first| matches!(first, '\'' | '"' | '`'))?;
        let (name, after) = rest.get(1..)?.split_once(quote)?;
        let is_whole = after.trim_start().starts_with([')', ',']) && !name.contains("${");
        is_whole.then_some(name)
    })
}
