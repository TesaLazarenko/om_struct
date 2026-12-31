// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct method`: the methods of a model and everything about one of them.

use om_struct::{Lookup, MemberDefinitionRef, MemberRef, MethodRef, ModelRef};

use crate::Mistake;
use crate::arguments::Request;
use crate::listing::{heading, lines_of, method_line};
use crate::member_commands::{Member, definitions};
use crate::perspective::Perspective;

impl<'v> Member<'v> for MethodRef<'v> {
    const COMMAND: &'static str = "method";

    fn all(model: &ModelRef<'v>) -> impl Iterator<Item = Self> {
        model.methods()
    }

    fn find(model: &ModelRef<'v>, name: &str) -> Option<Self> {
        model.method(name).found()
    }

    fn definitions(&self) -> impl Iterator<Item = MemberDefinitionRef<'v>> {
        self.definitions()
    }

    fn is_delegated(&self) -> bool {
        false
    }

    fn line(&self, seen: &Perspective<'_>, from: Option<&str>) -> String {
        method_line(seen, self, from)
    }

    fn describe(
        seen: &'v Perspective<'_>,
        model: ModelRef<'v>,
        name: &str,
        request: &Request,
    ) -> Result<String, Mistake> {
        let model_name = model.name();
        if let Lookup::Found(method) = model.method(name) {
            let full = format!("{model_name}.{name}");
            let mut text = format!("{model_name}.{}, {}\n", heading(&method), seen.title());
            let title = "defined in, the first is called first";
            text += &definitions(
                seen,
                (model_name, &full),
                MethodRef::definitions(&method),
                request,
                title,
            )?;
            return Ok(text);
        }
        Ok(match model.member(name) {
            Lookup::Found(MemberRef::Attribute(attribute)) => {
                let place = attribute.definitions().next();
                let place = place.map_or_else(String::new, |step| lines_of(seen, &step));
                format!("{model_name}.{name} is an attribute, not a method  {place}\n")
            }
            Lookup::Found(_) => format!(
                "{name} is a field: om-struct field {model_name} {name}{}\n",
                seen.option
            ),
            _ => seen.missing_member(&model, name),
        })
    }
}
