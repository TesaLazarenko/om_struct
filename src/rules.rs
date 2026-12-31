// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Everything that differs between the supported versions of Odoo.

use std::fmt;
use std::sync::Arc;

use crate::model_name::ModelName;
use crate::text::Name;
use crate::value::{Argument, Value};

/// A supported version of Odoo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Version {
    /// 17.0
    V17,
    /// 18.0
    V18,
    /// 19.0
    V19,
    /// 20.0
    V20,
}

/// The fields that keep who changed a record and when.
const LOG_FIELDS: [&str; 4] = ["create_uid", "create_date", "write_uid", "write_date"];

/// A field that Odoo adds to a class by itself.
#[derive(Debug)]
pub(crate) struct ImplicitField {
    pub(crate) name: Name,
    /// The class in `odoo.fields`.
    pub(crate) class: &'static str,
    pub(crate) arguments: Arc<[Argument]>,
    /// Whether it replaces a field of the same name in the class body.
    pub(crate) replaces: bool,
    /// Whether only models with `_log_access` have it.
    pub(crate) is_log: bool,
}

fn named(arguments: impl IntoIterator<Item = (&'static str, Value)>) -> Arc<[Argument]> {
    let arguments = arguments.into_iter().map(|(name, value)| Argument {
        name: Some(name.into()),
        value,
    });
    arguments.collect()
}

/// What a class body says about its model.
pub(crate) struct WrittenModel<'c> {
    pub(crate) class_name: &'c str,
    pub(crate) name: Option<&'c Value>,
    pub(crate) inherit: Option<&'c Value>,
}

impl Version {
    /// Every supported version, the oldest first.
    pub(crate) const ALL: [Self; 4] = [Self::V17, Self::V18, Self::V19, Self::V20];

    /// The version by its series: `18.0`.
    #[must_use]
    pub fn from_series(series: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|version| version.series() == series)
    }

    /// The series as Odoo writes it: `18.0`.
    #[must_use]
    pub fn series(self) -> &'static str {
        match self {
            Self::V17 => "17.0",
            Self::V18 => "18.0",
            Self::V19 => "19.0",
            Self::V20 => "20.0",
        }
    }

    /// 19.0 moved the ORM to `odoo.orm` and changed several rules with it.
    fn has_new_orm(self) -> bool {
        self >= Self::V19
    }

    /// Whether one model, `ir.access`, holds what `ir.model.access` and `ir.rule` hold before.
    #[must_use]
    pub fn has_joint_access_model(self) -> bool {
        self >= Self::V20
    }

    /// Whether access to a model needs the same access to the parents of `_inherits`. Where it does
    /// not, only the rules of the parents apply.
    #[must_use]
    pub fn asks_access_to_parents(self) -> bool {
        self >= Self::V20
    }

    /// Whether `model_id` in a CSV file is the name of a model and not an external id.
    #[must_use]
    pub fn names_models_in_tables(self) -> bool {
        self >= Self::V20
    }

    /// Whether groups imply `base.group_user_regular` by themselves.
    pub(crate) fn has_regular_groups(self) -> bool {
        self >= Self::V20
    }

    /// Whether an empty `depends` means `['base']`.
    pub(crate) fn empty_depends_means_base(self) -> bool {
        self.has_new_orm()
    }

    /// Whether `test_*` modules are loaded right after their last dependency.
    pub(crate) fn loads_tests_early(self) -> bool {
        self.has_new_orm()
    }

    /// Whether `delegate=True` of a field adds a parent to `_inherits` during the setup of models.
    pub(crate) fn delegates_through_fields(self) -> bool {
        !self.has_new_orm()
    }

    /// Whether Odoo of this version accepts a module with such `version` in the manifest.
    pub(crate) fn accepts_module_version(self, version: &str) -> bool {
        let series = self.series();
        if self.has_new_orm() && version == series {
            return false;
        }
        let own = version
            .strip_prefix(series)
            .and_then(|rest| rest.strip_prefix('.'));
        let numbers = own.unwrap_or(version).split('.');
        let count = numbers.clone().count();
        let is_number =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        let is_numeric = numbers.clone().all(is_number);
        let is_short = matches!(count, 2 | 3);
        if self.has_new_orm() {
            is_numeric && (is_short || (own.is_some() && count == 1))
        } else {
            is_numeric && is_short
        }
    }

    /// The dotted name of the class that every model inherits from.
    pub(crate) fn base_model(self) -> &'static str {
        if self.has_new_orm() {
            "odoo.orm.models.BaseModel"
        } else {
            "odoo.models.BaseModel"
        }
    }

    /// The module of Odoo whose functions build models; a module that assigns into it changes them.
    pub(crate) const MODEL_CLASSES: &'static str = "odoo.orm.model_classes";

    /// The dotted name of the class that every field inherits from.
    pub(crate) fn base_field(self) -> &'static str {
        if self.has_new_orm() {
            "odoo.orm.fields.Field"
        } else {
            "odoo.fields.Field"
        }
    }

    /// The model that a class builds and the models it inherits from, as the metaclass decides.
    pub(crate) fn model_name(self, class: &WrittenModel<'_>) -> ModelName {
        let inherit = class.inherit.map_or(Some(Vec::new()), Value::names);
        let single = class
            .inherit
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty());
        match class.name {
            Some(Value::Str(name)) if !name.is_empty() => ModelName::Literal(name.clone()),
            Some(Value::Computed(_)) => ModelName::Dynamic,
            Some(_) if !self.has_new_orm() => ModelName::Dynamic,
            _ => self.default_model_name(class, single, inherit.as_deref()),
        }
    }

    fn default_model_name(
        self,
        class: &WrittenModel<'_>,
        single: Option<&str>,
        inherit: Option<&[Name]>,
    ) -> ModelName {
        if let Some(name) = single {
            return ModelName::Literal(name.into());
        }
        match (self.has_new_orm(), inherit) {
            (_, None) => ModelName::Dynamic,
            (false, Some([only])) => ModelName::Literal(only.clone()),
            (false, _) => ModelName::Literal(class.class_name.into()),
            (true, _) => ModelName::Literal(dotted_class_name(class.class_name)),
        }
    }

    /// The fields that the metaclass adds to a class that declares a model with a table.
    pub(crate) fn implicit_fields(self) -> Vec<ImplicitField> {
        let mut fields = Vec::new();
        if !self.has_new_orm() {
            fields.push(ImplicitField {
                name: "id".into(),
                class: "Id",
                arguments: named([("automatic", Value::Bool(true))]),
                replaces: true,
                is_log: false,
            });
            fields.push(self.display_name());
        }
        fields.extend(LOG_FIELDS.into_iter().map(|name| self.log_field(name)));
        fields
    }

    fn display_name(self) -> ImplicitField {
        let mut arguments = vec![
            ("string", Value::Str("Display Name".into())),
            ("automatic", Value::Bool(true)),
            ("compute", Value::Str("_compute_display_name".into())),
        ];
        if self == Self::V18 {
            arguments.push(("search", Value::Str("_search_display_name".into())));
        }
        ImplicitField {
            name: "display_name".into(),
            class: "Char",
            arguments: named(arguments),
            replaces: false,
            is_log: false,
        }
    }

    fn log_field(self, name: &'static str) -> ImplicitField {
        let label = match name {
            "create_uid" => "Created by",
            "create_date" => "Created on",
            "write_uid" => "Last Updated by",
            _ => "Last Updated on",
        };
        let mut arguments = vec![
            ("string", Value::Str(label.into())),
            ("readonly", Value::Bool(true)),
        ];
        if !self.has_new_orm() {
            arguments.push(("automatic", Value::Bool(true)));
        }
        let is_user = name.ends_with("_uid");
        if is_user {
            arguments.push(("comodel_name", Value::Str("res.users".into())));
        }
        let class = if is_user { "Many2one" } else { "Datetime" };
        ImplicitField {
            name: name.into(),
            class,
            arguments: named(arguments),
            replaces: false,
            is_log: true,
        }
    }

    /// The older name of a parameter that Odoo still accepts and renames.
    pub(crate) fn old_argument(self, argument: &str) -> Option<&'static str> {
        let is_renamed = argument == "aggregator" && matches!(self, Self::V18 | Self::V19);
        is_renamed.then_some("group_operator")
    }

    /// The value of a parameter as `Field._get_attrs` decides: the one that is `written` in the
    /// definitions or the one that Odoo derives from other parameters.
    pub(crate) fn field_argument<'f>(
        self,
        field: &str,
        argument: &str,
        written: &impl Fn(&str) -> Option<&'f Value>,
    ) -> Option<Value> {
        let is_given = |name| written(name).is_some_and(|value| value.truth() != Some(false));
        let is_true = |name| written(name).and_then(Value::truth) == Some(true);
        let is_related = || is_given("related");
        let is_computed = || is_given("compute") && !(self >= Self::V20 && is_related());
        let is_company_dependent = || is_given("company_dependent");
        // `base_sparse_field` keeps such fields inside another one.
        let is_sparse = || is_given("sparse");
        let derived = match argument {
            "store" => (is_computed() || is_related()).then_some(false),
            "readonly" if is_computed() => Some(!is_given("inverse")),
            "readonly" => is_related().then_some(true),
            "copy" => {
                let is_editable =
                    is_true("store") && written("readonly").and_then(Value::truth) == Some(false);
                let is_reset = field == "state"
                    || is_related()
                    || is_company_dependent()
                    || is_sparse()
                    || (is_computed() && !is_editable);
                is_reset.then_some(false)
            }
            _ => None,
        };
        match argument {
            "store" if is_sparse() || (self == Self::V17 && is_company_dependent()) => {
                Some(Value::Bool(false))
            }
            "compute" if self >= Self::V20 && is_related() => None,
            _ if argument.starts_with("sanitize") && self.sanitizes_for_emails(written) => {
                self.sanitizing_for_emails(argument, written(argument))
            }
            _ => written(argument).cloned().or(derived.map(Value::Bool)),
        }
    }

    /// `sanitize='email_outgoing'` stands for several parameters.
    fn sanitizes_for_emails<'f>(self, written: &impl Fn(&str) -> Option<&'f Value>) -> bool {
        self >= Self::V18 && written("sanitize").and_then(Value::as_str) == Some("email_outgoing")
    }

    fn sanitizing_for_emails(self, argument: &str, written: Option<&Value>) -> Option<Value> {
        let method = if self >= Self::V20 { "html" } else { "xml" };
        let implied = match argument {
            "sanitize" => return Some(Value::Bool(true)),
            "sanitize_output_method" => Some(Value::Str(method.into())),
            "sanitize_tags" | "sanitize_attributes" | "sanitize_conditional_comments" => {
                Some(Value::Bool(false))
            }
            _ => None,
        };
        written.cloned().or(implied)
    }

    /// Whether models get this field from Odoo unless they are abstract.
    pub(crate) fn is_implicit_field(self, name: &str) -> bool {
        LOG_FIELDS.contains(&name) || (!self.has_new_orm() && matches!(name, "id" | "display_name"))
    }

    /// Attributes that every model has although no class body assigns them.
    pub(crate) fn service_attributes(self) -> impl Iterator<Item = &'static str> {
        let own: &[&str] = if self.has_new_orm() {
            &NEW_SERVICE
        } else {
            &OLD_SERVICE
        };
        let newest: &[&str] = if self >= Self::V20 {
            &SERVICE_SINCE_20
        } else {
            &[]
        };
        COMMON_SERVICE
            .iter()
            .chain(own)
            .chain(newest)
            .chain(&OBJECT_ATTRIBUTES)
            .copied()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.series())
    }
}

/// `ResPartner` becomes `res.partner`: a dot goes before a capital that follows any character
/// except an underscore.
pub(crate) fn dotted_class_name(class_name: &str) -> Name {
    let mut result = String::with_capacity(class_name.len() + 4);
    let mut previous = None;
    for character in class_name.chars() {
        if character.is_ascii_uppercase() && previous.is_some_and(|before| before != '_') {
            result.push('.');
        }
        result.extend(character.to_lowercase());
        previous = Some(character);
    }
    result.into()
}

const COMMON_SERVICE: [&str; 12] = [
    "env",
    "pool",
    "_ids",
    "_prefetch_ids",
    "_fields",
    "_original_module",
    "_inherit_module",
    "_inherit_children",
    "_inherits_children",
    "_field_definitions",
    "_log_access",
    "_model_classes__",
];
const OLD_SERVICE: [&str; 3] = [
    "_BaseModel__base_classes",
    "_local_sql_constraints",
    "_setup_done",
];
const NEW_SERVICE: [&str; 4] = [
    "_base_classes__",
    "_fields__",
    "_setup_done__",
    "_table_object_definitions",
];
const SERVICE_SINCE_20: [&str; 2] = ["_fields_update_order__", "_inherit__"];

/// What every Python object has.
const OBJECT_ATTRIBUTES: [&str; 18] = [
    "__annotations__",
    "__class__",
    "__delattr__",
    "__dir__",
    "__doc__",
    "__format__",
    "__getattribute__",
    "__getstate__",
    "__init_subclass__",
    "__module__",
    "__ne__",
    "__new__",
    "__reduce__",
    "__reduce_ex__",
    "__setattr__",
    "__sizeof__",
    "__str__",
    "__subclasshook__",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_version_belongs_to_one_series() {
        for version in [Version::V17, Version::V18, Version::V19, Version::V20] {
            assert!(version.accepts_module_version("1.0"));
            assert!(version.accepts_module_version("1.0.3"));
            assert!(version.accepts_module_version("1.0.202401151230"));
            assert!(version.accepts_module_version(&format!("{version}.1.0.0")));
            assert!(!version.accepts_module_version("16.0.1.0.0"));
            assert!(!version.accepts_module_version("1.0.0.0"));
            assert!(!version.accepts_module_version("one.two"));
            assert!(!version.accepts_module_version("1."));
            assert!(!version.accepts_module_version("1"));
            // The series alone is a short version until 18; from 19 it may have one number after it.
            let series = version.to_string();
            assert_eq!(
                version.accepts_module_version(&series),
                !version.has_new_orm()
            );
            let one_more = format!("{series}.1");
            assert_eq!(
                version.accepts_module_version(&one_more),
                version.has_new_orm()
            );
        }
    }
}
