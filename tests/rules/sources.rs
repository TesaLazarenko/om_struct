// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A tiny Odoo with modules written by a test.

use std::fs;
use std::path::{Path, PathBuf};

use om_struct::{Gap, Lookup, ModelRef, Project, Snapshot, View};
use tempfile::TempDir;

const MODELS: &str = "
class MetaModel(type):
    pass

class BaseModel(metaclass=MetaModel):
    _name = None
    _inherit = ()
    _inherits = {}
    _abstract = True
    _transient = False
    _auto = False
    _register = False

    def write(self, vals):
        pass

    def _compute_display_name(self):
        pass
";
const MODEL: &str = "
class Model(AbstractModel):
    _auto = True
    _abstract = False
    _register = False
";
const TRANSIENT: &str = "
class TransientModel(Model):
    _transient = True
    _register = False
";
const FIELDS: &str = "
class Field:
    type = None
    string = help = related = compute = inverse = search = None
    store = True
    readonly = False
    required = False
    copy = True
    company_dependent = False

    def __init__(self, string=None, **kwargs):
        pass

class Integer(Field):
    type = 'integer'

class Id(Field):
    type = 'integer'

class Char(Field):
    type = 'char'

class Html(Char):
    type = 'html'

class Datetime(Field):
    type = 'datetime'

class Selection(Field):
    type = 'selection'

    def __init__(self, selection=None, string=None, **kwargs):
        pass

class Monetary(Field):
    type = 'monetary'
    currency_field = None

class Many2one(Field):
    type = 'many2one'

    def __init__(self, comodel_name=None, string=None, **kwargs):
        pass

class One2many(Field):
    type = 'one2many'

    def __init__(self, comodel_name=None, inverse_name=None, string=None, **kwargs):
        pass

class Many2oneReference(Integer):
    type = 'many2one_reference'
";
const BASE: &str = "
from odoo import fields, models

class Base(models.AbstractModel):
    _name = 'base'

    def read(self, fields=None):
        pass

class Users(models.Model):
    _name = 'res.users'

    login = fields.Char()

class Partner(models.Model):
    _name = 'res.partner'

    name = fields.Char()
";

/// Files on a disk that are removed after the test.
pub(crate) struct Sources {
    directory: TempDir,
}

impl Sources {
    /// Odoo of the version with the module `base`.
    pub(crate) fn new(version: &str) -> Self {
        let sources = Self {
            directory: tempfile::tempdir().unwrap(),
        };
        let major = version.split('.').next().unwrap();
        let sources = sources.file(
            "odoo/odoo/release.py",
            &format!("version_info = ({major}, 0, 0, 'final', 0, '')\n"),
        );
        let sources = if matches!(version, "17.0" | "18.0") {
            let models = format!("{MODELS}\nAbstractModel = BaseModel\n{MODEL}{TRANSIENT}");
            sources
                .file("odoo/odoo/models.py", &models)
                .file("odoo/odoo/fields.py", FIELDS)
        } else {
            let id = "    id = Id()\n    display_name = Char(compute='_compute_display_name')\n";
            let models = format!(
                "from .fields import Char, Id\n{MODELS}{id}\nAbstractModel = BaseModel\n{MODEL}"
            );
            let transient = format!("from .models import Model\n{TRANSIENT}");
            sources
                .file("odoo/odoo/orm/models.py", &models)
                .file("odoo/odoo/orm/models_transient.py", &transient)
                .file("odoo/odoo/orm/fields.py", FIELDS)
                .file(
                    "odoo/odoo/models/__init__.py",
                    "from odoo.orm.models import AbstractModel, BaseModel, Model\n\
                     from odoo.orm.models_transient import TransientModel\n",
                )
                .file(
                    "odoo/odoo/fields/__init__.py",
                    "from odoo.orm.fields import Char, Datetime, Field, Html, Id, Integer, Many2one, Many2oneReference, Monetary, One2many, Selection\n",
                )
        };
        sources
            .file("odoo/odoo/addons/base/__manifest__.py", "{'name': 'Base'}")
            .file(
                "odoo/odoo/addons/base/__init__.py",
                "from . import models\n",
            )
            .file("odoo/odoo/addons/base/models.py", BASE)
    }

    /// Writes a file; the path is relative to the directory of the test.
    pub(crate) fn file(self, path: &str, text: &str) -> Self {
        self.bytes(path, text.as_bytes())
    }

    pub(crate) fn bytes(self, path: &str, bytes: &[u8]) -> Self {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        self
    }

    /// A module in `addons` with one file of models.
    pub(crate) fn module(self, name: &str, depends: &[&str], models: &str) -> Self {
        let models = format!("from odoo import fields, models\n{models}");
        self.manifest(name, &format!("{{'depends': {depends:?}}}"))
            .file(
                &format!("addons/{name}/__init__.py"),
                "from . import models\n",
            )
            .file(&format!("addons/{name}/models.py"), &models)
    }

    /// A module in `addons` with only a manifest.
    pub(crate) fn manifest(self, name: &str, text: &str) -> Self {
        self.file(&format!("addons/{name}/__manifest__.py"), text)
    }

    pub(crate) fn path(&self, path: &str) -> PathBuf {
        self.directory.path().join(path)
    }

    pub(crate) fn odoo(&self) -> PathBuf {
        self.path("odoo")
    }

    pub(crate) fn project(&self) -> Project {
        fs::create_dir_all(self.path("addons")).unwrap();
        Project::open(self.odoo(), [self.path("addons")]).unwrap()
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.project().snapshot()
    }

    pub(crate) fn view(&self, module: &str) -> View {
        self.snapshot().view(module).unwrap()
    }
}

/// The model that must exist.
pub(crate) fn model<'v>(view: &'v View, name: &str) -> ModelRef<'v> {
    match view.model(name) {
        Lookup::Found(model) => model,
        other => panic!("{name} is {other:?}"),
    }
}

/// The classes of addons in the order of attribute lookup: `sale.Order`.
pub(crate) fn classes(model: ModelRef<'_>) -> Vec<String> {
    let classes = model.linearization().filter_map(|class| {
        let module = class.module()?.name();
        Some(format!("{module}.{}", class.class_name()))
    });
    classes.collect()
}

/// Short answers for comparing.
pub(crate) fn answer<T>(lookup: Lookup<T>) -> String {
    match lookup {
        Lookup::Found(_) => "found".into(),
        Lookup::Absent => "absent".into(),
        Lookup::Unknown(gaps) => {
            let kinds: Vec<_> = gaps.iter().map(Gap::kind).collect();
            kinds.join(" ")
        }
    }
}

/// The file name of a location.
pub(crate) fn file_name(path: &Path) -> &str {
    path.file_name().unwrap().to_str().unwrap()
}
