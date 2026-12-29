// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Parameters of fields that the parser and the views treat apart.

/// Parameters of a field that always have a value, at least the one of the field class.
pub(crate) const FLAGS: [&str; 5] = ["store", "readonly", "required", "copy", "company_dependent"];

/// Parameters that have a value because of other parameters or fields.
pub(crate) const IMPLIED: [&str; 6] = [
    "aggregator",
    "currency_field",
    "sanitize_attributes",
    "sanitize_conditional_comments",
    "sanitize_output_method",
    "sanitize_tags",
];

/// Parameters that a related field takes from its target unless it has its own.
pub(crate) const TAKEN_FROM_TARGET: [&str; 20] = [
    "string",
    "help",
    "groups",
    "aggregator",
    "group_operator",
    "comodel_name",
    "selection",
    "context",
    "domain",
    "translate",
    "digits",
    "size",
    "trim",
    "sanitize",
    "sanitize_tags",
    "sanitize_attributes",
    "sanitize_style",
    "strip_style",
    "strip_classes",
    "model_field",
];

/// Parameters that Odoo may derive when nobody passes them.
pub(crate) const SET_BY_ODOO: [&str; 3] = ["related", "delegate", "ondelete"];
