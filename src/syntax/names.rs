//! Values of the names that one body assigns.

use ruff_python_ast::{Expr, ExprList, ExprName, ExprTuple, Operator, Stmt, StmtAugAssign, StmtIf};
use rustc_hash::FxHashMap;

use super::evaluate::{Scope, Source, evaluate, sum};
use crate::text::Name;
use crate::value::Value;

/// Names of longer values are left as text: a value made of its own copies grows without limit.
const MAX_WEIGHT: usize = 200_000;

/// What the names of a module or of a class stand for. A value that depends on a branch or that
/// was changed in place is computed.
#[derive(Default)]
pub(super) struct Names {
    values: FxHashMap<Name, Value>,
}

impl Names {
    pub(super) fn values(&self) -> &FxHashMap<Name, Value> {
        &self.values
    }

    pub(super) fn into_values(self) -> FxHashMap<Name, Value> {
        self.values
    }

    /// Sets a value; `is_certain` is false in a branch that may not run.
    pub(super) fn set(&mut self, name: &str, value: Value, is_certain: bool) {
        let differs = |known: &Value| *known != value;
        let is_unclear = !is_certain && self.values.get(name).is_some_and(differs);
        let mut budget = MAX_WEIGHT;
        if is_unclear || !fits(&value, &mut budget) {
            self.forget(name);
        } else {
            self.values.insert(name.into(), value);
        }
    }

    /// From now on nothing is known about the value.
    pub(super) fn forget(&mut self, name: &str) {
        self.values
            .insert(name.into(), Value::Computed(name.into()));
    }

    /// `name += value`.
    pub(super) fn add(
        &mut self,
        source: &Source<'_>,
        statement: &StmtAugAssign,
        module: Option<&FxHashMap<Name, Value>>,
        is_certain: bool,
    ) {
        let Some(name) = owner(&statement.target) else {
            return;
        };
        let scope = Scope {
            body: Some(&self.values),
            module,
        };
        let added = evaluate(source, &statement.value, scope);
        let old = self.values.get(name).filter(|_| {
            is_certain && statement.target.is_name_expr() && statement.op == Operator::Add
        });
        match old.and_then(|old| sum(old.clone(), added)) {
            Some(value) => self.set(name, value, true),
            None => self.forget(name),
        }
    }

    /// Forgets the values that a statement may change in place: `name.append(…)`,
    /// `name[key] = …`, `del name[key]`.
    pub(super) fn note_changes(&mut self, statement: &Stmt) {
        let changed = match statement {
            Stmt::Expr(statement) => statement
                .value
                .as_call_expr()
                .and_then(|call| call.func.as_attribute_expr())
                .into_iter()
                .filter_map(|function| owner(&function.value))
                .collect(),
            Stmt::Assign(statement) => changed_names(&statement.targets),
            Stmt::Delete(statement) => changed_names(&statement.targets),
            _ => Vec::new(),
        };
        for name in changed {
            if self.values.contains_key(name) {
                self.forget(name);
            }
        }
    }
}

/// Takes the characters and the items of a value from the budget; false when it is too small.
fn fits(value: &Value, budget: &mut usize) -> bool {
    let own = match value {
        Value::Str(text) | Value::Computed(text) => text.len(),
        _ => 1,
    };
    let Some(rest) = budget.checked_sub(own) else {
        return false;
    };
    *budget = rest;
    match value {
        Value::List(items) | Value::Tuple(items) => items.iter().all(|item| fits(item, budget)),
        Value::Dict(items) => items
            .iter()
            .all(|(key, value)| fits(key, budget) && fits(value, budget)),
        _ => true,
    }
}

fn changed_names(targets: &[Expr]) -> Vec<&str> {
    let subscripts = targets.iter().filter(|target| target.is_subscript_expr());
    subscripts.filter_map(owner).collect()
}

/// `name` of `name` and `name[key]`.
fn owner(expression: &Expr) -> Option<&str> {
    let name = expression
        .as_subscript_expr()
        .map_or(expression, |subscript| &subscript.value);
    Some(name.as_name_expr()?.id.as_str())
}

/// The names that an assignment sets, with their values where they can be told apart.
pub(super) fn assigned<'e>(
    target: &'e Expr,
    value: Option<&'e Expr>,
) -> Vec<(&'e ExprName, Option<&'e Expr>)> {
    if let Expr::Name(name) = target {
        return vec![(name, value)];
    }
    let targets = items(target).unwrap_or_default();
    let is_plain = |items: &&[Expr]| !items.iter().any(Expr::is_starred_expr);
    let values = value
        .and_then(items)
        .filter(is_plain)
        .filter(|values| values.len() == targets.len() && is_plain(&targets));
    let found = targets.iter().enumerate().flat_map(|(position, target)| {
        let target = match target {
            Expr::Starred(starred) => &starred.value,
            _ => target,
        };
        assigned(target, values.and_then(|values| values.get(position)))
    });
    found.collect()
}

/// The parts of a tuple or a list.
pub(super) fn items(expression: &Expr) -> Option<&[Expr]> {
    match expression {
        Expr::Tuple(ExprTuple { elts, .. }) | Expr::List(ExprList { elts, .. }) => Some(elts),
        _ => None,
    }
}

/// The bodies of `if` that may run: those for type checkers never do.
pub(super) fn branches<'s>(source: &Source<'_>, branch: &'s StmtIf) -> Vec<&'s [Stmt]> {
    let test = source.expression(&branch.test);
    let is_for_checkers = matches!(&*test, "TYPE_CHECKING" | "typing.TYPE_CHECKING");
    let first = (!is_for_checkers).then_some(&*branch.body);
    let others = branch.elif_else_clauses.iter().map(|clause| &*clause.body);
    first.into_iter().chain(others).collect()
}
