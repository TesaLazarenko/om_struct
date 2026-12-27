//! Class bodies.

use std::sync::Arc;

use ruff_python_ast::visitor::{Visitor, walk_expr};
use ruff_python_ast::{
    self as ast, Expr, Stmt, StmtAnnAssign, StmtAssign, StmtClassDef, StmtFunctionDef,
};
use ruff_text_size::Ranged;
use rustc_hash::FxHashMap;

use super::evaluate::{Scope, Source, call_facts, dotted_name, evaluate};
use super::facts::{ClassFacts, WrittenContent, WrittenMember};
use crate::member::{Binding, Decorator, MethodFacts, Parameter, ParameterKind, Signature};
use crate::text::Name;
use crate::value::Value;

/// Attributes that decide which model a class builds, and defaults of field classes.
const KEPT_ATTRIBUTES: [&str; 14] = [
    "_name",
    "_inherit",
    "_inherits",
    "_abstract",
    "_transient",
    "_auto",
    "_log_access",
    "_register",
    "type",
    "store",
    "readonly",
    "required",
    "copy",
    "company_dependent",
];

pub(super) fn class_facts(
    source: &Source<'_>,
    class: &StmtClassDef,
    module_names: &FxHashMap<Name, Value>,
) -> ClassFacts {
    let mut body = ClassBody {
        source,
        class_name: class.name.as_str(),
        module_names,
        names: FxHashMap::default(),
        members: Vec::new(),
    };
    body.collect(&class.body);
    let bases = class.arguments.iter().flat_map(|arguments| &arguments.args);
    let attributes = KEPT_ATTRIBUTES
        .into_iter()
        .filter_map(|name| body.names.remove_entry(name))
        .collect();
    ClassFacts {
        name: class.name.as_str().into(),
        place: source.place(class.name.range()),
        bases: bases.map(|base| base_name(source, base)).collect(),
        attributes: Arc::new(attributes),
        members: body.members,
        has_runtime_members: sets_own_members(source, class),
    }
}

/// The dotted name of a base; `Field[int]` is `Field`.
fn base_name(source: &Source<'_>, base: &Expr) -> Name {
    let generic = base
        .as_subscript_expr()
        .map_or(base, |subscript| &subscript.value);
    dotted_name(generic).unwrap_or_else(|| source.expression(base))
}

/// `__name` becomes `_Class__name`, as Python does inside a class.
fn mangled(class_name: &str, name: &str) -> Name {
    let owner = class_name.trim_start_matches('_');
    if name.starts_with("__") && !name.ends_with("__") && !owner.is_empty() {
        format!("_{owner}{name}").into()
    } else {
        name.into()
    }
}

struct ClassBody<'s, 't> {
    source: &'s Source<'t>,
    class_name: &'s str,
    module_names: &'s FxHashMap<Name, Value>,
    names: FxHashMap<Name, Value>,
    members: Vec<WrittenMember>,
}

impl ClassBody<'_, '_> {
    fn collect(&mut self, body: &[Stmt]) {
        for statement in body {
            match statement {
                Stmt::FunctionDef(function) => self.method(function),
                Stmt::Assign(assignment) => self.assignment(assignment),
                Stmt::AnnAssign(assignment) => self.annotated_assignment(assignment),
                Stmt::ClassDef(class) => {
                    self.push(&class.name, class.name.range(), WrittenContent::Attribute);
                }
                Stmt::If(branch) => {
                    self.collect(&branch.body);
                    for clause in &branch.elif_else_clauses {
                        self.collect(&clause.body);
                    }
                }
                Stmt::With(block) => self.collect(&block.body),
                Stmt::Try(block) => {
                    self.collect(&block.body);
                    self.collect(&block.orelse);
                    self.collect(&block.finalbody);
                }
                _ => {}
            }
        }
    }

    fn scope(&self) -> Scope<'_> {
        Scope {
            body: Some(&self.names),
            module: Some(self.module_names),
        }
    }

    /// Adds a member. A repeated name keeps its first position, as in the dictionary of a class.
    fn push(&mut self, name: &str, range: ruff_text_size::TextRange, content: WrittenContent) {
        let name = mangled(self.class_name, name);
        let member = WrittenMember {
            name: name.clone(),
            place: self.source.place(range),
            content,
        };
        match self.members.iter_mut().find(|other| other.name == name) {
            Some(other) => *other = member,
            None => self.members.push(member),
        }
    }

    fn assignment(&mut self, assignment: &StmtAssign) {
        for target in &assignment.targets {
            match target {
                Expr::Name(name) => self.assign(name, &assignment.value),
                Expr::Tuple(tuple) => {
                    for name in tuple.elts.iter().filter_map(Expr::as_name_expr) {
                        self.push(name.id.as_str(), name.range(), WrittenContent::Attribute);
                    }
                }
                _ => {}
            }
        }
    }

    fn annotated_assignment(&mut self, assignment: &StmtAnnAssign) {
        if let (Expr::Name(name), Some(value)) = (&*assignment.target, &assignment.value) {
            self.assign(name, value);
        }
    }

    fn assign(&mut self, target: &ast::ExprName, value: &Expr) {
        let name = target.id.as_str();
        let known = evaluate(self.source, value, self.scope());
        self.names.insert(name.into(), known);
        let content = content_of(self.source, value, self.scope());
        self.push(name, target.range(), content);
    }

    fn method(&mut self, function: &StmtFunctionDef) {
        let name = function.name.as_str();
        self.names
            .insert(name.into(), Value::Computed("def".into()));
        if !is_property_accessor(function) {
            let facts = method_facts(self.source, function);
            self.push(
                name,
                function.name.range(),
                WrittenContent::Method(facts.into()),
            );
        }
    }
}

/// What an assigned expression makes of a member.
pub(super) fn content_of(source: &Source<'_>, value: &Expr, scope: Scope<'_>) -> WrittenContent {
    let call = value
        .as_call_expr()
        .and_then(|call| call_facts(source, call, scope));
    call.map_or(WrittenContent::Attribute, WrittenContent::Call)
}

/// `@name.setter` and its kin change a property that already exists.
fn is_property_accessor(function: &StmtFunctionDef) -> bool {
    function.decorator_list.iter().any(|decorator| {
        let Expr::Attribute(attribute) = &decorator.expression else {
            return false;
        };
        let is_accessor = matches!(attribute.attr.as_str(), "setter" | "deleter" | "getter");
        let owner = attribute
            .value
            .as_name_expr()
            .map(|owner| owner.id.as_str());
        is_accessor && owner == Some(function.name.as_str())
    })
}

fn method_facts(source: &Source<'_>, function: &StmtFunctionDef) -> MethodFacts {
    let decorators: Vec<_> = function
        .decorator_list
        .iter()
        .map(|decorator| decorator_facts(source, &decorator.expression))
        .collect();
    MethodFacts {
        binding: binding(&decorators),
        signature: Signature {
            parameters: parameters(source, &function.parameters),
            returns: function
                .returns
                .as_deref()
                .map(|returns| source.expression(returns)),
        },
        decorators,
    }
}

fn decorator_facts(source: &Source<'_>, expression: &Expr) -> Decorator {
    let call = expression.as_call_expr();
    match call.and_then(|call| call_facts(source, call, Scope::default())) {
        Some(call) => Decorator {
            name: call.callee,
            arguments: call.arguments,
        },
        None => Decorator {
            name: source.expression(expression),
            arguments: Vec::new(),
        },
    }
}

fn binding(decorators: &[Decorator]) -> Binding {
    let mut bindings =
        decorators
            .iter()
            .filter_map(|decorator| match decorator.name.rsplit('.').next()? {
                "classmethod" => Some(Binding::Class),
                "staticmethod" => Some(Binding::Static),
                "property"
                | "cached_property"
                | "lazy_property"
                | "reset_cached_properties"
                | "classproperty"
                | "lazy_classproperty" => Some(Binding::Property),
                _ => None,
            });
    bindings.next_back().unwrap_or(Binding::Instance)
}

fn parameters(source: &Source<'_>, parameters: &ast::Parameters) -> Vec<Parameter> {
    let with_default = |kind| {
        move |parameter: &ast::ParameterWithDefault| Parameter {
            default: parameter
                .default
                .as_deref()
                .map(|default| evaluate(source, default, Scope::default())),
            ..plain_parameter(source, &parameter.parameter, kind)
        }
    };
    let variadic = |parameter: &Option<Box<ast::Parameter>>, kind| {
        parameter
            .as_deref()
            .map(|parameter| plain_parameter(source, parameter, kind))
    };
    let mut result = Vec::with_capacity(parameters.len());
    result.extend(
        parameters
            .posonlyargs
            .iter()
            .map(with_default(ParameterKind::PositionalOnly)),
    );
    result.extend(
        parameters
            .args
            .iter()
            .map(with_default(ParameterKind::PositionalOrKeyword)),
    );
    result.extend(variadic(&parameters.vararg, ParameterKind::VarPositional));
    result.extend(
        parameters
            .kwonlyargs
            .iter()
            .map(with_default(ParameterKind::KeywordOnly)),
    );
    result.extend(variadic(&parameters.kwarg, ParameterKind::VarKeyword));
    result
}

fn plain_parameter(
    source: &Source<'_>,
    parameter: &ast::Parameter,
    kind: ParameterKind,
) -> Parameter {
    Parameter {
        name: parameter.name.as_str().into(),
        kind,
        default: None,
        annotation: parameter
            .annotation
            .as_deref()
            .map(|text| source.expression(text)),
    }
}

/// Whether a method calls `setattr` on the class itself.
fn sets_own_members(source: &Source<'_>, class: &StmtClassDef) -> bool {
    if !source.slice(class.range()).contains("setattr") {
        return false;
    }
    let mut search = OwnSetattr {
        source,
        class_name: class.name.as_str(),
        found: false,
    };
    search.visit_body(&class.body);
    search.found
}

struct OwnSetattr<'s, 't> {
    source: &'s Source<'t>,
    class_name: &'s str,
    found: bool,
}

impl<'a> Visitor<'a> for OwnSetattr<'_, '_> {
    fn visit_expr(&mut self, expression: &'a Expr) {
        if let Expr::Call(call) = expression
            && dotted_name(&call.func).as_deref() == Some("setattr")
            && let Some(target) = call.arguments.args.first()
        {
            let target = self.source.expression(target);
            self.found |= matches!(&*target, "cls" | "type(self)" | "self.__class__")
                || &*target == self.class_name;
        }
        walk_expr(self, expression);
    }
}
