// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Whether a method takes the arguments that it may get.

use om_struct::{Binding, MethodFacts, Parameter, ParameterKind};

/// The parameters without `self`.
struct Taken<'m> {
    /// Those that take arguments by position.
    ordered: Vec<&'m Parameter>,
    by_keyword: Vec<&'m Parameter>,
    has_rest: bool,
    has_named_rest: bool,
}

impl<'m> Taken<'m> {
    fn by(method: &'m MethodFacts) -> Self {
        let is_bound = matches!(method.binding(), Binding::Instance | Binding::Class);
        let parameters = method.signature().parameters();
        let of_kind = |kinds: &[ParameterKind]| -> Vec<&'m Parameter> {
            parameters
                .iter()
                .filter(|parameter| kinds.contains(&parameter.kind))
                .collect()
        };
        let mut ordered = of_kind(&[
            ParameterKind::PositionalOnly,
            ParameterKind::PositionalOrKeyword,
        ]);
        if is_bound && !ordered.is_empty() {
            ordered.remove(0);
        }
        Self {
            ordered,
            by_keyword: of_kind(&[ParameterKind::KeywordOnly]),
            has_rest: !of_kind(&[ParameterKind::VarPositional]).is_empty(),
            has_named_rest: !of_kind(&[ParameterKind::VarKeyword]).is_empty(),
        }
    }

    fn has(&self, name: &str) -> bool {
        let mut all = self.ordered.iter().chain(&self.by_keyword);
        all.any(|parameter| *parameter.name == *name)
    }
}

/// Why calls that suit the overridden method do not suit the override.
pub(super) fn misfit(method: &MethodFacts, overridden: &MethodFacts) -> Option<String> {
    let (own, next) = (Taken::by(method), Taken::by(overridden));
    // `**kwargs` takes the optional ones: they are mostly passed by name.
    let mut lost = next.ordered.iter().skip(own.ordered.len());
    let lost = lost.find(|parameter| parameter.default.is_none() || !own.has_named_rest);
    if let Some(parameter) = lost.filter(|_| !own.has_rest) {
        return Some(format!("does not take {}", parameter.name));
    }
    let extra = own
        .ordered
        .iter()
        .enumerate()
        .find(|(position, parameter)| {
            let same = next.ordered.get(*position);
            let is_always_given = same.is_some_and(|same| same.default.is_none());
            parameter.default.is_none() && !is_always_given && !(same.is_none() && next.has_rest)
        });
    if let Some((_, parameter)) = extra {
        return Some(format!(
            "needs {}, which callers may not pass",
            parameter.name
        ));
    }
    let lost = next
        .by_keyword
        .iter()
        .find(|parameter| !own.has(&parameter.name));
    if let Some(parameter) = lost.filter(|_| !own.has_named_rest) {
        return Some(format!("does not take {}", parameter.name));
    }
    let mut required = own
        .by_keyword
        .iter()
        .filter(|parameter| parameter.default.is_none());
    let extra = required.find(|parameter| !next.has(&parameter.name) && !next.has_named_rest)?;
    Some(format!("needs {}, which callers may not pass", extra.name))
}

/// Why a method does not take a call with so many arguments by position and these by name.
pub(super) fn refusal(method: &MethodFacts, given: usize, names: &[&str]) -> Option<String> {
    let taken = Taken::by(method);
    let most = taken.ordered.len();
    if given > most && !taken.has_rest {
        return Some(format!(
            "takes at most {most} arguments, {given} are passed"
        ));
    }
    if let Some(name) = names
        .iter()
        .find(|name| !taken.has(name) && !taken.has_named_rest)
    {
        return Some(format!("does not take {name}"));
    }
    let left = taken.ordered.iter().skip(given).chain(&taken.by_keyword);
    let mut missing =
        left.filter(|parameter| parameter.default.is_none() && !names.contains(&&*parameter.name));
    missing
        .next()
        .map(|parameter| format!("needs {}", parameter.name))
}
