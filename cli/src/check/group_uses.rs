// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names of groups in menus, actions, views and code.

use om_struct::{GroupUse, GroupUseKind, Lookup, ModuleRef};

use super::Check;
use crate::path::comodel;

impl Check<'_> {
    pub(super) fn group_uses(&self, module: ModuleRef<'_>) {
        for one in module.group_uses() {
            let group = one.group();
            let is_test = one.extent().path().starts_with(module.path().join("tests"));
            if is_test || !self.takes_groups(&one) {
                continue;
            }
            let is_code = match one.kind() {
                GroupUseKind::Code | GroupUseKind::Script => true,
                GroupUseKind::Record => is_question(&one),
                _ => false,
            };
            // Code may ask about a group of a module that is perhaps not installed.
            if is_code && !matches!(self.seen.everything().group(group), Lookup::Absent) {
                continue;
            }
            if let Some(problem) = self.missing_group(group) {
                let place = one.extent();
                let text = format!("{}: {problem}", one.used_by());
                self.report(place.path(), place.start_line(), text);
            }
        }
    }

    /// Fields with the usual names of links to groups may link to something else.
    fn takes_groups(&self, one: &GroupUse) -> bool {
        let (GroupUseKind::Record, Some(model)) = (one.kind(), one.model()) else {
            return true;
        };
        if matches!(model, "ir.ui.menu" | "ir.ui.view") || is_question(one) {
            return true;
        }
        let model = self.seen.view.model(model).found();
        let field = model.and_then(|model| model.field(one.used_by()).found());
        let comodel = field.and_then(|field| comodel(&self.seen.view, &field));
        comodel.is_some_and(|comodel| comodel.name() == "res.groups")
    }
}

/// Whether the group is in a call like `has_group` and not in a link.
fn is_question(one: &GroupUse) -> bool {
    !one.used_by().starts_with("group")
}
