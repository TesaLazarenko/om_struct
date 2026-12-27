//! Values of the names that one body assigns.

use ruff_python_ast::{Expr, ExprList, ExprName, ExprTuple, Operator, Stmt, StmtAugAssign, StmtIf};
use rustc_hash::FxHashMap;

use super::bindings::Bindings;
use super::evaluate::{Scope, Source, evaluate, sum};
use crate::text::Name;
use crate::value::{MAX_WEIGHT, Value};

/// What the names of a module or of a class stand for. A value that depends on a branch or that
/// something changes in place is computed.
pub(super) struct Names<'s> {
    bindings: &'s Bindings<'s>,
    values: FxHashMap<Name, Value>,
}

impl<'s> Names<'s> {
    pub(super) fn new(bindings: &'s Bindings<'s>) -> Self {
        Self {
            bindings,
            values: FxHashMap::default(),
        }
    }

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
        if is_unclear || self.bindings.is_changed(name) || !value.fits(&mut budget) {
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
        let Some(name) = statement.target.as_name_expr() else {
            return;
        };
        let name = name.id.as_str();
        let scope = Scope {
            body: Some(&self.values),
            module,
        };
        let added = evaluate(source, &statement.value, scope);
        let is_sum = is_certain && statement.op == Operator::Add;
        let old = self.values.get(name).filter(|_| is_sum);
        match old.and_then(|old| sum(old.clone(), added)) {
            Some(value) => self.set(name, value, true),
            None => self.forget(name),
        }
    }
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
