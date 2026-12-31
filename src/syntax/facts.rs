// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What one file says, without anything learnt from other files or from the version of Odoo.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::member::Member;
use crate::member::{MemberContent, MethodFacts};
use crate::member_table::MemberTable;
use crate::text::{Name, Place};
use crate::value::{Argument, Attributes, Value};

/// The facts of one Python file.
#[derive(Debug, Default)]
pub(crate) struct FileFacts {
    pub(crate) steps: Vec<Step>,
    /// Names of the module that do not have one value for as long as the file runs.
    pub(crate) unclear: Arc<BTreeSet<Name>>,
    /// Whether several `import *` may give the same name.
    pub(crate) has_many_stars: bool,
    pub(crate) breakage: Option<Breakage>,
}

/// Why a file was not understood completely.
#[derive(Clone, Debug)]
pub(crate) struct Breakage {
    pub(crate) line: u32,
    pub(crate) message: Name,
    /// Strings of the file that may be names of models; `None` when there is no text at all.
    pub(crate) mentioned: Option<BTreeSet<Name>>,
}

/// A statement of a module that matters for its classes, in execution order.
#[derive(Debug)]
pub(crate) struct Step {
    /// From the outermost; empty when the statement always runs.
    pub(crate) conditions: Vec<Condition>,
    pub(crate) statement: Statement,
}

/// What holds a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Condition {
    /// In a branch of `if`, `match` or a loop.
    Perhaps,
    /// In the body of the `try` with this number.
    Trying(usize),
    /// In a handler of the `try` with this number.
    Failed(usize),
}

#[derive(Debug)]
pub(crate) enum Statement {
    /// `import path` or `import path as alias`.
    Import { path: Name, alias: Option<Name> },
    /// `from .path import name as alias, …`.
    ImportFrom {
        level: u32,
        path: Option<Name>,
        names: Vec<(Name, Option<Name>)>,
        line: u32,
    },
    /// `class …`.
    Class(Box<ClassFacts>),
    /// `name = other.name`.
    Alias { name: Name, target: Name },
    /// `name = 'value'`.
    Constant {
        name: Name,
        value: Arc<Value>,
        /// Names in the value that other files may give.
        outer: Vec<Name>,
    },
    /// Any other assignment or a function: the name does not stand for a class.
    Rebind(Name),
    /// `owner.name = …` for an owner from another file, with the value when it is a dotted name.
    /// `setattr` may compute the name.
    SetAttribute {
        owner: Name,
        name: Option<Name>,
        value: Option<Name>,
    },
    /// Modules are imported by names that code computes.
    DynamicImport { line: u32 },
}

/// One `class` statement.
#[derive(Debug)]
pub(crate) struct ClassFacts {
    pub(crate) name: Name,
    pub(crate) place: Place,
    /// Texts of base classes, dotted names where possible.
    pub(crate) bases: Vec<Name>,
    /// Values of the attributes that build a model.
    pub(crate) attributes: Attributes,
    pub(crate) members: WrittenMembers,
    /// Whether code adds members with computed names.
    pub(crate) has_runtime_members: bool,
}

/// The members that a class body gives.
#[derive(Debug, Default)]
pub(crate) struct WrittenMembers {
    /// All of them as far as one file tells: a call is taken for an attribute.
    pub(crate) all: Arc<MemberTable>,
    /// The calls with the positions of their members.
    pub(crate) calls: Vec<(u32, CallFacts)>,
}

impl WrittenMembers {
    /// Adds a member; a later one with the same name replaces it.
    pub(super) fn set(&mut self, name: Name, place: Place, content: WrittenContent) {
        let is_computed = matches!(content, WrittenContent::Computed);
        let (content, call) = match content {
            WrittenContent::Method(method) => (MemberContent::Method(method), None),
            WrittenContent::Call(call) => (MemberContent::Attribute, Some(*call)),
            WrittenContent::Attribute | WrittenContent::Computed => {
                (MemberContent::Attribute, None)
            }
        };
        let known = self.all.iter().len();
        let position = Arc::make_mut(&mut self.all).set(Member {
            name,
            place,
            is_implicit: false,
            is_computed,
            content,
        });
        let is_replaced = (position as usize) < known;
        if is_replaced {
            self.calls.retain(|(other, _)| *other != position);
        }
        self.calls.extend(call.map(|call| (position, call)));
    }

    pub(super) fn shrink_to_fit(&mut self) {
        Arc::make_mut(&mut self.all).shrink_to_fit();
        self.calls.shrink_to_fit();
    }
}

#[derive(Clone, Debug)]
pub(crate) enum WrittenContent {
    Method(MethodFacts),
    /// A call of a dotted name; whether it is a field is known after imports are resolved.
    Call(Box<CallFacts>),
    Attribute,
    /// Whatever code gives, perhaps a field or a function.
    Computed,
}

#[derive(Clone, Debug)]
pub(crate) struct CallFacts {
    pub(crate) callee: Name,
    pub(crate) arguments: Arc<[Argument]>,
    /// Names in the arguments that other files may give.
    pub(crate) outer: Vec<Name>,
    pub(crate) has_unpack: bool,
}

/// The part of `__manifest__.py` that decides which modules and files are loaded and in what order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ManifestFacts {
    pub(crate) depends: Vec<Name>,
    pub(crate) installable: bool,
    pub(crate) auto_install: AutoInstall,
    pub(crate) version: Option<Name>,
    /// Files of data in the order of loading.
    pub(crate) data: Vec<Name>,
    /// The function that runs before the module is installed.
    pub(crate) pre_init_hook: Option<Name>,
    /// The function that runs after its files of data.
    pub(crate) post_init_hook: Option<Name>,
    /// The function that runs when the module is removed.
    pub(crate) uninstall_hook: Option<Name>,
    pub(crate) category: Option<Name>,
}

impl ManifestFacts {
    /// The functions that run when the module is installed.
    pub(crate) fn hooks(&self) -> impl Iterator<Item = &Name> {
        self.pre_init_hook.iter().chain(&self.post_init_hook)
    }

    /// Whether nothing differs but what the manifest says about files of data.
    pub(crate) fn gives_same_python(&self, other: &Self) -> bool {
        self.depends == other.depends
            && self.installable == other.installable
            && self.auto_install == other.auto_install
            && self.version == other.version
    }
}

/// When Odoo installs a module by itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AutoInstall {
    /// Never.
    No,
    /// As soon as these modules are installed. An empty list means always.
    When(Vec<Name>),
}

/// Why a text cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LineProblem {
    /// The line, counted from 1.
    pub line: u32,
    /// What is wrong.
    pub message: Name,
}
