// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a function assigns to its variables, and which names it asks about before use.

use std::collections::BTreeSet;

use ruff_python_ast::visitor::{Visitor, walk_except_handler, walk_expr, walk_pattern, walk_stmt};
use ruff_python_ast::{CmpOp, ExceptHandler, Expr, ExprCall, Identifier, Pattern, Stmt};

/// What an assignment takes the value from.
#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Value(&'a Expr),
    /// An item of the expression.
    Item(&'a Expr),
    /// An annotation with the value, if there is one.
    Annotated(&'a Expr, Option<&'a Expr>),
    /// Something that is not followed.
    Opaque,
}

/// One assignment to a variable.
#[derive(Clone)]
pub(super) struct Binding<'a> {
    pub(super) source: Source<'a>,
    /// The way to the variable in `first, (second, third) = value`.
    pub(super) positions: Vec<usize>,
}

impl Binding<'_> {
    fn opaque() -> Self {
        Self {
            source: Source::Opaque,
            positions: Vec::new(),
        }
    }

    /// `name: X` without a value.
    pub(super) fn is_declaration(&self) -> bool {
        matches!(self.source, Source::Annotated(_, None))
    }
}

/// The variables of the target of an assignment or a loop.
pub(super) fn targets<'a>(target: &'a Expr, source: Source<'a>) -> Vec<(&'a str, Binding<'a>)> {
    let mut found = Vec::new();
    let whole = Binding {
        source,
        positions: Vec::new(),
    };
    add_targets(target, whole, &mut found);
    found
}

fn add_targets<'a>(
    target: &'a Expr,
    binding: Binding<'a>,
    found: &mut Vec<(&'a str, Binding<'a>)>,
) {
    let parts = match target {
        Expr::Name(name) => return found.push((&name.id, binding)),
        Expr::Starred(starred) => return add_targets(&starred.value, Binding::opaque(), found),
        Expr::Tuple(tuple) => &tuple.elts,
        Expr::List(list) => &list.elts,
        _ => return,
    };
    let has_star = parts.iter().any(Expr::is_starred_expr);
    for (position, part) in parts.iter().enumerate() {
        let mut binding = binding.clone();
        binding.positions.push(position);
        if has_star {
            binding = Binding::opaque();
        }
        add_targets(part, binding, found);
    }
}

#[derive(Default)]
pub(super) struct Bindings<'a> {
    pub(super) found: Vec<(&'a str, Binding<'a>)>,
    /// Names that the code looks for with `hasattr`, `getattr` or `in`.
    pub(super) guarded: BTreeSet<&'a str>,
    pub(super) imported: BTreeSet<&'a str>,
    /// `"name" in variable`: the variable and the name.
    pub(super) guarded_in: BTreeSet<(&'a str, &'a str)>,
    /// Modules that the code asks about before it uses what they add.
    pub(super) optional: BTreeSet<&'a str>,
    /// All texts; they may name modules when the code looks into `ir.module.module`.
    texts: BTreeSet<&'a str>,
    /// Variables of the function around, `nonlocal`, or of the module, `global`.
    outer: BTreeSet<&'a str>,
    /// How many comprehensions are around; their variables are not known here.
    comprehensions: usize,
}

impl<'a> Bindings<'a> {
    pub(super) fn of(body: &'a [Stmt]) -> Self {
        let mut bindings = Self::default();
        bindings.visit_body(body);
        if bindings.texts.contains("ir.module.module") {
            bindings.optional.extend(&bindings.texts);
        }
        let outer = &bindings.outer;
        bindings.found.retain(|(name, _)| !outer.contains(name));
        bindings
    }

    fn bind(&mut self, target: &'a Expr, source: Source<'a>) {
        self.found.extend(targets(target, source));
    }

    fn bind_name(&mut self, name: Option<&'a Identifier>) {
        self.found
            .extend(name.map(|name| (name.as_str(), Binding::opaque())));
    }

    fn statement(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::Assign(assign) if !is_empty_value(&assign.value) => {
                for target in &assign.targets {
                    self.bind(target, Source::Value(&assign.value));
                }
            }
            Stmt::AnnAssign(assign) => {
                let value = assign.value.as_deref();
                let value = value.filter(|value| !is_empty_value(value));
                self.bind(&assign.target, Source::Annotated(&assign.annotation, value));
            }
            Stmt::For(cycle) => self.bind(&cycle.target, Source::Item(&cycle.iter)),
            Stmt::With(with) => {
                for target in with
                    .items
                    .iter()
                    .filter_map(|item| item.optional_vars.as_deref())
                {
                    self.bind(target, Source::Opaque);
                }
            }
            Stmt::Nonlocal(names) => self
                .outer
                .extend(names.names.iter().map(Identifier::as_str)),
            Stmt::Global(names) => self
                .outer
                .extend(names.names.iter().map(Identifier::as_str)),
            Stmt::Import(import) => self.aliases(&import.names),
            Stmt::ImportFrom(import) => self.aliases(&import.names),
            _ => {}
        }
    }

    fn aliases(&mut self, aliases: &'a [ruff_python_ast::Alias]) {
        for alias in aliases {
            let name = alias.asname.as_ref().unwrap_or(&alias.name);
            self.bind_name(Some(name));
            let first = name.split('.').next();
            self.imported.extend(first);
        }
    }

    fn guard(&mut self, call: &'a ExprCall) {
        let is_asking = |name: &str| matches!(name, "hasattr" | "getattr");
        if call
            .func
            .as_name_expr()
            .is_some_and(|name| is_asking(&name.id))
        {
            let asked = call.arguments.args.get(1);
            self.guarded.extend(asked.and_then(string));
        }
        let Some(method) = call.func.as_attribute_expr() else {
            return;
        };
        let Some(asked) = call.arguments.args.first().and_then(string) else {
            return;
        };
        match &*method.attr {
            "get" if names_members(&method.value) => {
                self.guarded.insert(asked);
            }
            "has_group" | "user_has_groups" => {
                self.optional.extend(asked.split('.').next());
            }
            "module_installed" => {
                self.optional.insert(asked);
            }
            "ref" => self.optional.extend(asked.strip_prefix("base.module_")),
            _ => {}
        }
    }

    fn compare(&mut self, name: &'a str, container: &'a Expr) {
        if names_members(container) {
            self.guarded.insert(name);
        } else if let Expr::Name(variable) = container {
            self.guarded_in.insert((&variable.id, name));
        }
    }
}

impl<'a> Visitor<'a> for Bindings<'a> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::FunctionDef(function) => {
                self.bind_name(Some(&function.name));
                let inner = Self::of(&function.body);
                let changed = inner.outer.into_iter();
                self.found
                    .extend(changed.map(|name| (name, Binding::opaque())));
                self.guarded.extend(inner.guarded);
                self.guarded_in.extend(inner.guarded_in);
                self.optional.extend(inner.optional);
                self.texts.extend(inner.texts);
            }
            Stmt::ClassDef(class) => self.bind_name(Some(&class.name)),
            _ => {
                self.statement(statement);
                walk_stmt(self, statement);
            }
        }
    }

    fn visit_except_handler(&mut self, handler: &'a ExceptHandler) {
        let ExceptHandler::ExceptHandler(caught) = handler;
        self.bind_name(caught.name.as_ref());
        walk_except_handler(self, handler);
    }

    fn visit_pattern(&mut self, pattern: &'a Pattern) {
        let name = match pattern {
            Pattern::MatchAs(pattern) => pattern.name.as_ref(),
            Pattern::MatchStar(pattern) => pattern.name.as_ref(),
            Pattern::MatchMapping(pattern) => pattern.rest(),
            _ => None,
        };
        self.bind_name(name);
        walk_pattern(self, pattern);
    }

    fn visit_expr(&mut self, expression: &'a Expr) {
        match expression {
            Expr::ListComp(_) | Expr::SetComp(_) | Expr::DictComp(_) | Expr::Generator(_) => {
                self.comprehensions += 1;
                walk_expr(self, expression);
                self.comprehensions -= 1;
                return;
            }
            Expr::Named(named) if self.comprehensions > 0 => {
                self.bind(&named.target, Source::Opaque);
            }
            Expr::Named(named) => self.bind(&named.target, Source::Value(&named.value)),
            Expr::Call(call) => self.guard(call),
            Expr::StringLiteral(text) => {
                self.texts.insert(text.value.to_str());
            }
            Expr::Attribute(attribute) => {
                self.optional.extend(attribute.attr.strip_prefix("module_"));
            }
            Expr::Compare(compare) => {
                if let ([left, right], [CmpOp::In | CmpOp::NotIn]) =
                    (&*compare.operands, &*compare.ops)
                    && let Some(name) = string(left)
                {
                    self.compare(name, right);
                }
            }
            _ => {}
        }
        walk_expr(self, expression);
    }
}

/// `False` and `None` stand for "no record", so they say nothing about the model.
fn is_empty_value(value: &Expr) -> bool {
    match value {
        Expr::NoneLiteral(_) => true,
        Expr::BooleanLiteral(literal) => !literal.value,
        _ => false,
    }
}

/// Whether `"name" in ...` asks if a field or a model exists.
fn names_members(container: &Expr) -> bool {
    match container {
        Expr::Attribute(attribute) => matches!(&*attribute.attr, "_fields" | "env" | "registry"),
        Expr::Name(name) => matches!(name.id.as_str(), "self" | "env"),
        Expr::Subscript(subscript) => names_members(&subscript.value),
        _ => false,
    }
}

pub(super) fn string(expression: &Expr) -> Option<&str> {
    Some(expression.as_string_literal_expr()?.value.to_str())
}
