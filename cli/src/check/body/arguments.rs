// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names in the arguments of the methods that every model has.

use om_struct::{Lookup, ModelRef};
use ruff_python_ast::{Expr, ExprAttribute, ExprCall, Identifier, Stmt};
use ruff_text_size::{Ranged, TextSize};

use super::bindings::string;
use super::kind::Kind;
use super::parsed;
use super::walker::{Walker, ordered_fields};
use crate::check::may_have_more;

/// What an argument holds.
#[derive(Clone, Copy)]
enum Role {
    /// A path of fields.
    Path,
    Domain,
    /// Values of fields: a dictionary or a list of them.
    Values,
    /// Names of fields, perhaps with a function: `amount:sum`.
    Names,
    /// `date desc, id`.
    Order,
    Other,
}

/// The parameters of a method in their order.
type Parameters = &'static [(&'static str, Role)];

/// Records whose fields are named.
#[derive(Clone, Copy)]
pub(super) struct Owner<'v> {
    pub(super) model: ModelRef<'v>,
    /// The real model may be an heir.
    pub(super) is_self: bool,
}

/// A name that does not exist.
struct Wrong {
    place: TextSize,
    name: String,
    problem: String,
}

/// One value for `create` or `write`.
struct Given<'e> {
    name: &'e str,
    place: TextSize,
    value: &'e Expr,
}

impl Owner<'_> {
    /// Whether the names may belong to unknown heirs.
    pub(super) fn is_open(self) -> bool {
        self.is_self && may_have_more(&self.model)
    }
}

impl<'a, 'v> Walker<'_, 'a, 'v> {
    pub(super) fn arguments(&self, owner: Owner<'v>, method: &str, call: &'a ExprCall) {
        let mut wrong = Vec::new();
        for (position, (parameter, role)) in parameters(method).iter().enumerate() {
            let named = call.arguments.keywords.iter().find(|keyword| {
                let name = keyword.arg.as_ref().map(Identifier::as_str);
                name == Some(*parameter)
                    || matches!(role, Role::Values) && matches!(name, Some("vals" | "values"))
            });
            let given = call.arguments.args.get(position);
            let Some(argument) = given.or(named.map(|keyword| &keyword.value)) else {
                continue;
            };
            match role {
                Role::Path => self.path(owner, argument, &mut wrong),
                Role::Domain => self.domain(owner, argument, &mut wrong),
                Role::Values => self.values(owner, argument, &mut wrong),
                Role::Names => self.names(owner, argument, &mut wrong),
                Role::Order => self.order(owner, argument, &mut wrong),
                Role::Other => {}
            }
        }
        for Wrong {
            place,
            name,
            problem,
        } in wrong
        {
            self.report(place, format!("{method}('{name}'): {problem}"));
        }
    }

    /// `domain=` of a relation; the text of a domain is Python too.
    pub(super) fn domain_of_field(&self, field: &str, call: &ExprCall) {
        let keywords = &call.arguments.keywords;
        let domain = keywords
            .iter()
            .find(|keyword| keyword.arg.as_ref().is_some_and(|name| name == "domain"));
        let model = self.subject.map(|subject| subject.model);
        let comodel = model.and_then(|model| self.scope.related(model, field));
        let (Some(domain), Some(Kind::Records { model, is_self })) = (domain, comodel) else {
            return;
        };
        let owner = Owner { model, is_self };
        let mut wrong = Vec::new();
        match (&domain.value, string(&domain.value)) {
            (_, Some(text)) => {
                if let [Stmt::Expr(domain)] = &parsed(text.trim()).suite()[..] {
                    self.domain(owner, &domain.value, &mut wrong);
                }
            }
            (Expr::Lambda(lambda), _) => self.domain(owner, &lambda.body, &mut wrong),
            (value, _) => self.domain(owner, value, &mut wrong),
        }
        for Wrong { name, problem, .. } in wrong {
            let text = format!("{field} domain('{name}'): {problem}");
            self.report(domain.value.start(), text);
        }
    }

    pub(super) fn problems_of_domain(&self, model: ModelRef<'v>, domain: &Expr) -> Vec<String> {
        let owner = Owner {
            model,
            is_self: false,
        };
        let mut wrong = Vec::new();
        self.domain(owner, domain, &mut wrong);
        wrong.into_iter().map(|wrong| wrong.problem).collect()
    }

    /// Why a path of fields breaks. Names that the method asks about are trusted.
    pub(super) fn broken(&self, owner: Owner<'v>, path: &str) -> Option<String> {
        if path.is_empty() || owner.is_open() || path.split('.').any(|name| self.is_asked(name)) {
            return None;
        }
        let problem = self.check.broken_path(owner.model, path)?;
        let first = path.split('.').next().unwrap_or(path);
        let is_of_heir = owner.is_self && self.check.seen.heirs_have(&owner.model, first);
        (!is_of_heir).then_some(problem)
    }

    fn wrong(&self, owner: Owner<'v>, place: TextSize, path: &str, found: &mut Vec<Wrong>) {
        found.extend(self.broken(owner, path).map(|problem| Wrong {
            place,
            name: path.to_owned(),
            problem,
        }));
    }

    fn path(&self, owner: Owner<'v>, path: &Expr, found: &mut Vec<Wrong>) {
        if let Some(text) = string(path) {
            self.wrong(owner, path.start(), text, found);
        }
    }

    fn names(&self, owner: Owner<'v>, names: &Expr, found: &mut Vec<Wrong>) {
        let names = match names {
            Expr::List(list) => &list.elts[..],
            Expr::Tuple(tuple) => &tuple.elts,
            one => std::slice::from_ref(one),
        };
        for (name, text) in names.iter().filter_map(|name| Some((name, string(name)?))) {
            let field = text.split(':').next().unwrap_or(text);
            if !field.starts_with("__") {
                self.wrong(owner, name.start(), field, found);
            }
        }
    }

    fn order(&self, owner: Owner<'v>, order: &Expr, found: &mut Vec<Wrong>) {
        for name in string(order).into_iter().flat_map(ordered_fields) {
            self.wrong(owner, order.start(), name, found);
        }
    }

    fn domain(&self, owner: Owner<'v>, domain: &Expr, found: &mut Vec<Wrong>) {
        match domain {
            Expr::List(list) => {
                for term in &list.elts {
                    match term {
                        Expr::Tuple(term) => self.term(owner, &term.elts, found),
                        Expr::List(term) => self.term(owner, &term.elts, found),
                        _ => {}
                    }
                }
            }
            Expr::BinOp(both) => {
                self.domain(owner, &both.left, found);
                self.domain(owner, &both.right, found);
            }
            Expr::UnaryOp(negated) => self.domain(owner, &negated.operand, found),
            Expr::Call(call) => self.domain_from_call(owner, call, found),
            _ => {}
        }
    }

    /// `Domain('name', '=', 1)`, `Domain([...])` and `Domain.AND([...])`.
    fn domain_from_call(&self, owner: Owner<'v>, call: &ExprCall, found: &mut Vec<Wrong>) {
        let name = match &*call.func {
            Expr::Name(name) => name.id.as_str(),
            Expr::Attribute(attribute) => attribute.attr.as_str(),
            _ => return,
        };
        match (name, &*call.arguments.args) {
            ("Domain", [domain]) => self.domain(owner, domain, found),
            ("Domain", term) => self.term(owner, term, found),
            ("AND" | "OR", [Expr::List(domains)]) => {
                for domain in &domains.elts {
                    self.domain(owner, domain, found);
                }
            }
            _ => {}
        }
    }

    fn term(&self, owner: Owner<'v>, term: &[Expr], found: &mut Vec<Wrong>) {
        let [left, operator, right] = term else {
            return;
        };
        let Some(path) = string(left) else {
            return;
        };
        self.wrong(owner, left.start(), path, found);
        let is_nested = string(operator)
            .is_some_and(|operator| matches!(operator, "any" | "not any" | "any!" | "not any!"));
        if is_nested && let Some(inner) = self.behind(owner, path) {
            self.domain(inner, right, found);
        }
    }

    /// The records that a path of relations leads to.
    fn behind(&self, owner: Owner<'v>, path: &str) -> Option<Owner<'v>> {
        match self.scope.related(owner.model, path)? {
            Kind::Records { model, is_self } => Some(Owner { model, is_self }),
            _ => None,
        }
    }

    fn values(&self, owner: Owner<'v>, values: &Expr, found: &mut Vec<Wrong>) {
        for given in given_values(values) {
            if !takes_key(&owner.model, given.name) {
                self.wrong(owner, given.place, given.name, found);
            }
            if let Expr::List(commands) = given.value
                && let Some(inner) = self.behind(owner, given.name)
            {
                for values in commands.elts.iter().filter_map(values_of_command) {
                    self.values(inner, values, found);
                }
            }
        }
    }

    /// Names of fields in the arguments of a call whose records are not evident.
    pub(super) fn doubtful_arguments(&self, call: &ExprCall, method: &ExprAttribute) {
        let name = method.attr.as_str();
        let Some(first) = call.arguments.args.first() else {
            return;
        };
        if self.subject.is_none() || self.catching > 0 || !self.is_doubtful(&method.value) {
            return;
        }
        let paths = match name {
            "filtered" | "mapped" | "grouped" => {
                let path = string(first).map(|path| (path, first.start()));
                path.into_iter().collect()
            }
            "create" | "write" => {
                let given = given_values(first).into_iter();
                given.map(|given| (given.name, given.place)).collect()
            }
            _ => Vec::new(),
        };
        let is_any = matches!(self.scope.kind(&method.value), Some(Kind::AnyRecords));
        for (path, place) in paths {
            let owner = self.lines.source(method.value.range());
            let what = format!("{owner}.{name}('{path}')");
            for part in path.split('.').filter(|part| !part.is_empty()) {
                if !(self.is_asked(part) || is_any && self.is_of_base(part)) {
                    let line = self.lines.line(place);
                    self.check.doubt(self.path, line, what.clone(), part);
                }
            }
        }
    }
}

fn parameters(method: &str) -> Parameters {
    match method {
        "filtered" | "mapped" => &[("func", Role::Path)],
        "grouped" => &[("key", Role::Path)],
        "sorted" => &[("key", Role::Order)],
        "search" => &[
            ("domain", Role::Domain),
            ("offset", Role::Other),
            ("limit", Role::Other),
            ("order", Role::Order),
        ],
        "search_count" | "filtered_domain" | "web_search_read" => &[("domain", Role::Domain)],
        "search_fetch" => &[
            ("domain", Role::Domain),
            ("field_names", Role::Names),
            ("offset", Role::Other),
            ("limit", Role::Other),
            ("order", Role::Order),
        ],
        "search_read" => &[
            ("domain", Role::Domain),
            ("fields", Role::Names),
            ("offset", Role::Other),
            ("limit", Role::Other),
            ("order", Role::Order),
        ],
        "read" => &[("fields", Role::Names)],
        "_read_group" | "formatted_read_group" => &[
            ("domain", Role::Domain),
            ("groupby", Role::Names),
            ("aggregates", Role::Names),
        ],
        "read_group" => &[
            ("domain", Role::Domain),
            ("fields", Role::Other),
            ("groupby", Role::Names),
        ],
        "create" => &[("vals_list", Role::Values)],
        "write" | "new" | "update" => &[("values", Role::Values)],
        "copy" => &[("default", Role::Values)],
        _ => &[],
    }
}

/// Whether an override of `create` or `write` names the key: it takes such a key out itself.
fn takes_key(model: &ModelRef<'_>, key: &str) -> bool {
    if !matches!(model.field(key), Lookup::Absent) {
        return false;
    }
    let methods = ["create", "write"].into_iter();
    let methods = methods.filter_map(|name| model.member(name).found());
    let codes = methods
        .flat_map(|method| method.definitions())
        .filter_map(|definition| definition.extent()?.text().ok());
    let written = [format!("'{key}'"), format!("\"{key}\"")];
    codes
        .into_iter()
        .any(|code| written.iter().any(|key| code.contains(key)))
}

/// The values in what `create` and `write` take.
fn given_values(values: &Expr) -> Vec<Given<'_>> {
    let items = match values {
        Expr::List(list) => &list.elts[..],
        Expr::ListComp(list) => std::slice::from_ref(&*list.elt),
        one => std::slice::from_ref(one),
    };
    items.iter().flat_map(values_of_record).collect()
}

fn values_of_record(record: &Expr) -> Vec<Given<'_>> {
    match record {
        Expr::Dict(record) => {
            let items = record.items.iter();
            let given = items.filter_map(|item| {
                let key = item.key.as_ref()?;
                Some(Given {
                    name: string(key)?,
                    place: key.start(),
                    value: &item.value,
                })
            });
            given.collect()
        }
        Expr::Call(call)
            if call
                .func
                .as_name_expr()
                .is_some_and(|name| name.id == "dict") =>
        {
            let keywords = call.arguments.keywords.iter();
            let given = keywords.filter_map(|keyword| {
                Some(Given {
                    name: keyword.arg.as_ref()?.as_str(),
                    place: keyword.start(),
                    value: &keyword.value,
                })
            });
            given.collect()
        }
        _ => Vec::new(),
    }
}

/// The values in `Command.create({...})`, `Command.update(id, {...})` and `(0, 0, {...})`.
fn values_of_command(command: &Expr) -> Option<&Expr> {
    match command {
        Expr::Tuple(command) => command.elts.get(2),
        Expr::Call(call) => {
            let method = call.func.as_attribute_expr()?;
            let owner = match &*method.value {
                Expr::Name(name) => name.id.as_str(),
                Expr::Attribute(attribute) => attribute.attr.as_str(),
                _ => return None,
            };
            let position = match (owner, method.attr.as_str()) {
                ("Command", "create") => 0,
                ("Command", "update") => 1,
                _ => return None,
            };
            call.arguments.args.get(position)
        }
        _ => None,
    }
}
