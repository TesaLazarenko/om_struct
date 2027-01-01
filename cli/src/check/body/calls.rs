// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a call evidently gives: by the meaning of the method or by the annotation of the function.

use std::rc::Rc;

use om_struct::{Binding, MemberContent, MemberDefinitionRef, MethodFacts, ModelRef};
use ruff_python_ast::{Expr, ExprCall};

use super::bindings::string;
use super::kind::Kind;
use super::kinds::Scope;
use super::origins::Origin;

impl<'v> Scope<'_, '_, 'v> {
    /// What a method or a property returns by its annotation. When only a definition that is
    /// overridden has one, it does not tell the model for sure.
    pub(super) fn returned<'d>(
        &self,
        definitions: impl Iterator<Item = MemberDefinitionRef<'d>>,
        is_property: bool,
        own: Option<&Kind<'v>>,
    ) -> Option<Kind<'v>> {
        let mut methods = definitions.filter_map(|definition| match definition.content() {
            MemberContent::Method(facts) => Some((definition, facts)),
            _ => None,
        });
        let called = methods.next()?;
        if (called.1.binding() == Binding::Property) != is_property {
            return None;
        }
        let annotated = |(definition, facts): (MemberDefinitionRef<'d>, &MethodFacts)| {
            let annotation = facts.signature().returns()?;
            let file = self.check.names_of(definition.location().path())?;
            Some(self.check.annotated_in(&file, annotation, own))
        };
        match annotated(called) {
            Some(kind) => kind,
            None => methods.find_map(annotated)?.map(Kind::of_any_model),
        }
    }

    /// What the method of the model returns.
    fn returned_by(
        &self,
        model: ModelRef<'v>,
        name: &str,
        own: Option<&Kind<'v>>,
    ) -> Option<Kind<'v>> {
        let called = model.method(name).found()?.definitions();
        self.returned(called, false, own)
    }

    pub(super) fn call(&self, call: &ExprCall) -> Option<Kind<'v>> {
        let arguments = &call.arguments;
        let method = match &*call.func {
            Expr::Name(name) if name.id == "super" => {
                let is_own = match arguments.args.first() {
                    None => true,
                    Some(Expr::Name(class)) => {
                        let own = self.subject.map(|subject| subject.class.class_name());
                        own.is_some_and(|own| class.id == *own)
                    }
                    Some(_) => false,
                };
                return is_own.then_some(Kind::Super);
            }
            // `env(user=...)` is another environment.
            Expr::Attribute(method) if method.attr.as_str() == "env" => {
                return Some(Kind::Environment);
            }
            Expr::Attribute(method) => method,
            function if matches!(self.kind(function), Some(Kind::Environment)) => {
                return Some(Kind::Environment);
            }
            _ => return self.made(call),
        };
        let Some(owner) = self.kind(&method.value) else {
            return self.made(call);
        };
        let name = &*method.attr;
        match &owner {
            Kind::Super => {
                let own = self.own_records();
                if gives_same_model(name) {
                    return own;
                }
                let reached = self.reached.iter().flatten();
                let called = reached.filter_map(|class| class.get().member(name));
                self.returned(called, false, own.as_ref())
            }
            Kind::Records { .. } | Kind::AnyRecords if gives_same_model(name) => Some(owner),
            Kind::Records { model, .. } if name == "mapped" => {
                self.related(*model, string(arguments.args.first()?)?)
            }
            Kind::Records { model, .. } => self.returned_by(*model, name, Some(&owner)),
            Kind::Class(model) => self.returned_by(*model, name, None),
            Kind::AnyRecords => {
                let base = self.check.seen.view.model("base").found()?;
                self.returned_by(base, name, Some(&owner))
            }
            Kind::Foreign => Some(Kind::Foreign),
            Kind::Items(item) if name == "pop" => (**item).clone(),
            Kind::Map(key, value) => match name {
                "get" | "pop" | "setdefault" => {
                    self.or_default((**value).clone(), arguments.args.get(1))
                }
                "keys" => Some(Kind::Items(Rc::clone(key))),
                "values" => Some(Kind::Items(Rc::clone(value))),
                "items" => Some(Kind::items(Some(Kind::tuple([
                    (**key).clone(),
                    (**value).clone(),
                ])))),
                _ => None,
            },
            _ => None,
        }
    }

    /// What a function or a class of a file gives: `Path(...)`, `settings.refresh(env)`.
    fn made(&self, call: &ExprCall) -> Option<Kind<'v>> {
        match self.origin(&call.func) {
            Some(Origin::Foreign) => Some(Kind::Foreign),
            Some(Origin::Odoo(path)) => path.ends_with(".Environment").then_some(Kind::Environment),
            Some(Origin::Function(file, name)) => {
                let annotation = file.functions.get(&name)?.as_ref()?;
                self.check.annotated(&file, annotation, None)
            }
            Some(Origin::Class(file, name)) => self.check.instance_of(&file, &name),
            Some(Origin::Module(_)) => None,
            None => self.made_by_python(call),
        }
    }

    /// The value or the default in its place. An empty default has no kind of its own.
    fn or_default(&self, value: Option<Kind<'v>>, default: Option<&Expr>) -> Option<Kind<'v>> {
        let is_empty =
            |default: &Expr| matches!(default, Expr::Tuple(tuple) if tuple.elts.is_empty());
        let default = default.filter(|default| !is_empty(default));
        match default.and_then(|default| self.kind(default)) {
            Some(default) => value?.joined(default),
            None => value,
        }
    }

    /// What the functions that are always there give.
    fn made_by_python(&self, call: &ExprCall) -> Option<Kind<'v>> {
        let name = call.func.as_name_expr()?;
        if self.has_variable(&name.id) {
            return None;
        }
        let arguments = &call.arguments.args;
        let first = || self.item(arguments.first()?);
        match &*name.id {
            "enumerate" => Some(Kind::items(Some(Kind::tuple([
                Some(Kind::Foreign),
                first(),
            ])))),
            "zip" if !arguments.iter().any(Expr::is_starred_expr) => {
                let items = arguments.iter().map(|argument| self.item(argument));
                Some(Kind::items(Some(Kind::tuple(items))))
            }
            "frozenset" | "iter" | "list" | "reversed" | "set" | "sorted" | "tuple" => {
                Some(Kind::items(first()))
            }
            "next" => self.or_default(first(), arguments.get(1)),
            "bool" | "bytes" | "float" | "int" | "len" | "open" | "range" | "repr" | "str" => {
                Some(Kind::Foreign)
            }
            _ => None,
        }
    }
}

fn gives_same_model(method: &str) -> bool {
    matches!(
        method,
        "browse"
            | "concat"
            | "copy"
            | "create"
            | "ensure_one"
            | "exists"
            | "filtered"
            | "filtered_domain"
            | "new"
            | "search"
            | "search_fetch"
            | "sorted"
            | "sudo"
            | "union"
            | "with_company"
            | "with_context"
            | "with_env"
            | "with_prefetch"
            | "with_user"
    )
}
