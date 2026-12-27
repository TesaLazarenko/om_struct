//! Statements of a module.

use ruff_python_ast::{Expr, ExprCall, Stmt, StmtAssign, StmtIf, StmtImport, StmtImportFrom};
use ruff_text_size::Ranged;
use rustc_hash::FxHashMap;

use super::class::{class_facts, content_of};
use super::evaluate::{Scope, Source, dotted_name, evaluate};
use super::facts::{ClassFacts, Statement, WrittenContent, WrittenMember};
use crate::text::Name;
use crate::value::Value;

pub(super) fn statements(source: &Source<'_>, body: &[Stmt]) -> Vec<Statement> {
    let mut module = ModuleBody {
        source,
        names: FxHashMap::default(),
        contents: FxHashMap::default(),
        classes: FxHashMap::default(),
        statements: Vec::new(),
    };
    module.collect(body);
    module.statements
}

struct ModuleBody<'s, 't> {
    source: &'s Source<'t>,
    names: FxHashMap<Name, Value>,
    /// What an assigned name would be as a member: `setattr(Model, 'x', name)`.
    contents: FxHashMap<Name, WrittenContent>,
    /// Positions of classes in `statements`.
    classes: FxHashMap<Name, usize>,
    statements: Vec<Statement>,
}

impl ModuleBody<'_, '_> {
    fn collect(&mut self, body: &[Stmt]) {
        for statement in body {
            match statement {
                Stmt::Import(import) => self.import(import),
                Stmt::ImportFrom(import) => self.import_from(import),
                Stmt::ClassDef(class) => {
                    let facts = class_facts(self.source, class, &self.names);
                    self.names.remove(&facts.name);
                    self.classes
                        .insert(facts.name.clone(), self.statements.len());
                    self.statements.push(Statement::Class(facts));
                }
                Stmt::FunctionDef(function) => self.rebind(function.name.as_str()),
                Stmt::Assign(assignment) => self.assignment(assignment),
                Stmt::AnnAssign(assignment) => {
                    if let (Expr::Name(name), Some(value)) =
                        (&*assignment.target, &assignment.value)
                    {
                        self.assign(name.id.as_str(), value);
                    }
                }
                Stmt::Expr(statement) => {
                    if let Expr::Call(call) = &*statement.value {
                        self.call(call);
                    }
                }
                Stmt::If(branch) => self.branches(branch),
                Stmt::With(block) => self.collect(&block.body),
                Stmt::For(block) => self.collect(&block.body),
                Stmt::While(block) => self.collect(&block.body),
                Stmt::Try(block) => {
                    self.collect(&block.body);
                    self.collect(&block.orelse);
                    self.collect(&block.finalbody);
                }
                _ => {}
            }
        }
    }

    /// Reads every branch: which one runs is not known. Type checkers' branches never run.
    fn branches(&mut self, branch: &StmtIf) {
        let test = self.source.expression(&branch.test);
        if !matches!(&*test, "TYPE_CHECKING" | "typing.TYPE_CHECKING") {
            self.collect(&branch.body);
        }
        for clause in &branch.elif_else_clauses {
            self.collect(&clause.body);
        }
    }

    fn import(&mut self, import: &StmtImport) {
        for alias in &import.names {
            self.statements.push(Statement::Import {
                path: alias.name.as_str().into(),
                alias: alias.asname.as_ref().map(|name| name.as_str().into()),
            });
        }
    }

    fn import_from(&mut self, import: &StmtImportFrom) {
        let names = import.names.iter().map(|alias| {
            let renamed = alias.asname.as_ref().map(|name| name.as_str().into());
            (alias.name.as_str().into(), renamed)
        });
        self.statements.push(Statement::ImportFrom {
            level: import.level,
            path: import.module.as_ref().map(|path| path.as_str().into()),
            names: names.collect(),
        });
    }

    fn rebind(&mut self, name: &str) {
        self.names.remove(name);
        self.classes.remove(name);
        self.statements.push(Statement::Rebind(name.into()));
    }

    fn assignment(&mut self, assignment: &StmtAssign) {
        for target in &assignment.targets {
            match target {
                Expr::Name(name) => self.assign(name.id.as_str(), &assignment.value),
                Expr::Attribute(attribute) => {
                    let Some(owner) = dotted_name(&attribute.value) else {
                        continue;
                    };
                    let content = self.content(&assignment.value);
                    let place = self.source.place(attribute.attr.range());
                    let name = Name::from(attribute.attr.as_str());
                    self.set_member(
                        &owner,
                        WrittenMember {
                            name: name.clone(),
                            place,
                            content,
                        },
                    );
                    let value = dotted_name(&assignment.value);
                    self.statements
                        .push(Statement::SetAttribute { owner, name, value });
                }
                _ => {}
            }
        }
    }

    fn assign(&mut self, name: &str, value: &Expr) {
        self.rebind(name);
        let scope = Scope {
            body: None,
            module: Some(&self.names),
        };
        let known = evaluate(self.source, value, scope);
        self.contents
            .insert(name.into(), content_of(self.source, value, scope));
        self.names.insert(name.into(), known);
        if let Some(target) = dotted_name(value) {
            self.statements.push(Statement::Alias {
                name: name.into(),
                target,
            });
        }
    }

    fn content(&self, value: &Expr) -> WrittenContent {
        let assigned = value
            .as_name_expr()
            .and_then(|name| self.contents.get(name.id.as_str()));
        let scope = Scope {
            body: None,
            module: Some(&self.names),
        };
        assigned
            .cloned()
            .unwrap_or_else(|| content_of(self.source, value, scope))
    }

    /// A call may add members to the classes of this file that it receives.
    fn call(&mut self, call: &ExprCall) {
        let callee = dotted_name(&call.func).unwrap_or_default();
        if let ("setattr", [Expr::Name(class), Expr::StringLiteral(name), value]) =
            (&*callee, &*call.arguments.args)
        {
            let member = WrittenMember {
                name: name.value.to_str().into(),
                place: self.source.place(name.range()),
                content: self.content(value),
            };
            self.set_member(class.id.as_str(), member);
            return;
        }
        if callee.ends_with(".__set_name__") {
            return;
        }
        for argument in call.arguments.args.iter().filter_map(Expr::as_name_expr) {
            if let Some(class) = self.class_mut(argument.id.as_str()) {
                class.has_runtime_members = true;
            }
        }
    }

    fn set_member(&mut self, class: &str, member: WrittenMember) {
        let Some(class) = self.class_mut(class) else {
            return;
        };
        match class
            .members
            .iter_mut()
            .find(|other| other.name == member.name)
        {
            Some(other) => *other = member,
            None => class.members.push(member),
        }
    }

    fn class_mut(&mut self, name: &str) -> Option<&mut ClassFacts> {
        let position = *self.classes.get(name)?;
        match self.statements.get_mut(position) {
            Some(Statement::Class(class)) => Some(class),
            _ => None,
        }
    }
}
