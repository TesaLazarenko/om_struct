// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What an annotation tells about a value.

use std::rc::Rc;

use om_struct::{DefinitionRef, ModelName};
use ruff_python_ast::{Expr, ExprSubscript, Operator, Stmt};

use super::kind::Kind;
use super::names::FileNames;
use super::origins::Origin;
use super::parsed;
use crate::check::Check;

impl<'v> Check<'v> {
    /// The kind of a value with this annotation in the file; `own` is what `Self` means there.
    pub(super) fn annotated(
        &self,
        file: &Rc<FileNames>,
        annotation: &Expr,
        own: Option<&Kind<'v>>,
    ) -> Option<Kind<'v>> {
        match annotation {
            Expr::StringLiteral(text) => self.annotated_in(file, text.value.to_str(), own),
            Expr::BinOp(union) if union.op == Operator::BitOr => {
                self.one_of(file, &[&union.left, &union.right], own)
            }
            Expr::Subscript(generic) => self.generic(file, generic, own),
            Expr::Name(_) | Expr::Attribute(_) => self.instance(file, annotation, own),
            _ => None,
        }
    }

    pub(super) fn annotated_in(
        &self,
        file: &Rc<FileNames>,
        text: &str,
        own: Option<&Kind<'v>>,
    ) -> Option<Kind<'v>> {
        match &parsed(text.trim()).suite()[..] {
            [Stmt::Expr(annotation)] => self.annotated(file, &annotation.value, own),
            _ => None,
        }
    }

    fn one_of(
        &self,
        file: &Rc<FileNames>,
        choices: &[&Expr],
        own: Option<&Kind<'v>>,
    ) -> Option<Kind<'v>> {
        let choices = choices
            .iter()
            .filter(|choice| !choice.is_none_literal_expr());
        Kind::common(choices.map(|choice| self.annotated(file, choice, own)))
    }

    /// `list[X]`, `X[Y]` and the like.
    fn generic(
        &self,
        file: &Rc<FileNames>,
        generic: &ExprSubscript,
        own: Option<&Kind<'v>>,
    ) -> Option<Kind<'v>> {
        let arguments = match &*generic.slice {
            Expr::Tuple(tuple) => &tuple.elts[..],
            one => std::slice::from_ref(one),
        };
        let argument = |position: usize| self.annotated(file, arguments.get(position)?, own);
        match last_name(&generic.value)? {
            "Optional" | "Annotated" | "Final" => argument(0),
            "Union" => self.one_of(file, &arguments.iter().collect::<Vec<_>>(), own),
            "Literal" => Some(Kind::Foreign),
            "tuple" | "Tuple" if !matches!(arguments, [_, Expr::EllipsisLiteral(_)]) => {
                let parts = arguments.iter();
                Some(Kind::tuple(
                    parts.map(|part| self.annotated(file, part, own)),
                ))
            }
            "tuple" | "Tuple" | "list" | "List" | "set" | "Set" | "frozenset" | "FrozenSet"
            | "AbstractSet" | "Collection" | "Generator" | "Iterable" | "Iterator"
            | "MutableSequence" | "MutableSet" | "Reversible" | "Sequence" | "deque" => {
                Some(Kind::items(argument(0)))
            }
            "dict" | "Dict" | "Mapping" | "MutableMapping" | "OrderedDict" | "defaultdict" => {
                Some(Kind::Map(Rc::new(argument(0)), Rc::new(argument(1))))
            }
            _ => self.instance(file, &generic.value, own),
        }
    }

    /// The kind of the objects of a class.
    fn instance(
        &self,
        file: &Rc<FileNames>,
        class: &Expr,
        own: Option<&Kind<'v>>,
    ) -> Option<Kind<'v>> {
        if last_name(class)? == "Self" {
            return own.cloned();
        }
        match self.origin(file, class) {
            Some(Origin::Foreign) => Some(Kind::Foreign),
            Some(Origin::Odoo(path)) => of_odoo(path.rsplit('.').next()?),
            Some(Origin::Class(file, name)) => self.instance_of(&file, &name),
            Some(Origin::Module(_) | Origin::Function(..)) => None,
            None => {
                let name = class.as_name_expr()?;
                let is_plain = matches!(
                    &*name.id,
                    "bool" | "bytes" | "complex" | "float" | "int" | "str"
                );
                is_plain.then_some(Kind::Foreign)
            }
        }
    }

    pub(super) fn instance_of(&self, file: &FileNames, class: &str) -> Option<Kind<'v>> {
        let view = &self.seen.view;
        let Some(module) = view.snapshot().module_of(&file.path) else {
            return of_odoo(class);
        };
        let is_it = |definition: &DefinitionRef<'_>| {
            definition.class_name() == class && definition.location().path() == file.path
        };
        // The last class with the name hides the others.
        let Some(definition) = module.definitions().rfind(is_it) else {
            return Some(Kind::Object);
        };
        let ModelName::Literal(name) = definition.model() else {
            return None;
        };
        let model = view.model(name).found()?;
        Some(Kind::Records {
            model,
            is_self: true,
        })
    }
}

/// What the objects of a class of Odoo itself are. Type variables stand for anything.
fn of_odoo<'v>(class: &str) -> Option<Kind<'v>> {
    match class {
        "Environment" => Some(Kind::Environment),
        "BaseModel" | "Model" | "AbstractModel" | "TransientModel" => Some(Kind::AnyRecords),
        _ if class.ends_with('T') || class.len() == 1 => None,
        _ => Some(Kind::Object),
    }
}

/// `Self` of `typing.Self`.
fn last_name(expression: &Expr) -> Option<&str> {
    match expression {
        Expr::Name(name) => Some(&name.id),
        Expr::Attribute(attribute) => Some(&attribute.attr),
        _ => None,
    }
}
