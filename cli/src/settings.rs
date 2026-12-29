// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Where Odoo and the modules are: `om-struct.toml` and the options.

use std::fs;
use std::path::{Path, PathBuf};

use om_struct::Project;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::Mistake;
use crate::arguments::Request;

const FILE: &str = "om-struct.toml";
const SAMPLE: &str = "odoo = \"../odoo\"       # the directory with odoo/release.py
addons = [\"addons\"]    # the directories that hold your modules; those of Odoo are added";

/// The directories to read.
#[derive(Debug)]
pub(crate) struct Settings {
    odoo: PathBuf,
    addons: Vec<PathBuf>,
}

impl Settings {
    /// The options win over the nearest file at or above the current directory.
    pub(crate) fn find(
        request: &Request,
        current: &Path,
        home: Option<&Path>,
    ) -> Result<Self, Mistake> {
        let odoo = request.odoo.as_ref();
        let odoo = odoo.map(|path| directory(&current.join(path), "--odoo"));
        let addons = request.addons.iter();
        let addons = addons.map(|path| directory(&current.join(path), "--addons"));
        let addons: Vec<_> = addons.collect::<Result<_, _>>()?;
        if let Some(odoo) = odoo {
            let odoo = odoo?;
            let addons = match (addons.is_empty(), nearest_file(current)) {
                (true, Some(file)) => SettingsFile::read(&file, home)?.addons()?,
                _ => addons,
            };
            return Ok(Self { odoo, addons });
        }
        let Some(file) = nearest_file(current) else {
            return Err(Mistake(format!(
                "no {FILE} in {} or above; create it in the root of the project:\n\n{SAMPLE}\n\nor pass --odoo DIR and --addons DIR",
                current.display()
            )));
        };
        let file = SettingsFile::read(&file, home)?;
        Ok(Self {
            odoo: file.odoo()?,
            addons: if addons.is_empty() {
                file.addons()?
            } else {
                addons
            },
        })
    }

    pub(crate) fn open(&self) -> Result<Project, Mistake> {
        Ok(Project::open(&self.odoo, &self.addons)?)
    }
}

/// The values of the file with their lines.
struct SettingsFile<'h> {
    path: PathBuf,
    home: Option<&'h Path>,
    odoo: Option<Written<String>>,
    addons: Option<Vec<Written<String>>>,
}

struct Written<T> {
    value: T,
    line: usize,
}

impl<'h> SettingsFile<'h> {
    fn read(path: &Path, home: Option<&'h Path>) -> Result<Self, Mistake> {
        let text = fs::read_to_string(path)
            .map_err(|error| Mistake(format!("{}: {error}", path.display())))?;
        let line = |start: usize| {
            text.bytes()
                .take(start)
                .filter(|byte| *byte == b'\n')
                .count()
                + 1
        };
        let wrong = |start: usize, message: &str| {
            Mistake(format!("{}:{}: {message}", path.display(), line(start)))
        };
        let table = DeTable::parse(&text)
            .map_err(|error| wrong(error.span().map_or(0, |span| span.start), error.message()))?;
        let mut file = Self {
            path: path.to_owned(),
            home,
            odoo: None,
            addons: None,
        };
        let written = |value: &Spanned<DeValue<'_>>, what: &str| {
            let start = value.span().start;
            let text = value.get_ref().as_str().ok_or_else(|| wrong(start, what))?;
            Ok::<_, Mistake>(Written {
                value: text.to_owned(),
                line: line(start),
            })
        };
        for (key, value) in table.get_ref() {
            match key.get_ref().as_ref() {
                "odoo" => file.odoo = Some(written(value, "odoo must be a string")?),
                "addons" => {
                    let expected = "addons must be an array of strings";
                    let items = value.get_ref().as_array();
                    let items = items.ok_or_else(|| wrong(value.span().start, expected))?;
                    let items = items.iter().map(|item| written(item, expected));
                    file.addons = Some(items.collect::<Result<_, _>>()?);
                }
                other => {
                    let message = format!("no key {other}; there are odoo and addons");
                    return Err(wrong(key.span().start, &message));
                }
            }
        }
        Ok(file)
    }

    fn odoo(&self) -> Result<PathBuf, Mistake> {
        let odoo = self.odoo.as_ref().ok_or_else(|| self.missing("odoo"))?;
        self.directory(odoo, "odoo")
    }

    fn addons(&self) -> Result<Vec<PathBuf>, Mistake> {
        let addons = self.addons.as_ref().ok_or_else(|| self.missing("addons"))?;
        addons
            .iter()
            .map(|path| self.directory(path, "addons"))
            .collect()
    }

    fn missing(&self, key: &str) -> Mistake {
        Mistake(format!(
            "{}: no key {key}; for example:\n\n{SAMPLE}",
            self.path.display()
        ))
    }

    fn directory(&self, written: &Written<String>, key: &str) -> Result<PathBuf, Mistake> {
        let folder = self.path.parent().unwrap_or(&self.path);
        let path = match (written.value.strip_prefix('~'), self.home) {
            (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
                home.join(rest.trim_start_matches('/'))
            }
            _ => folder.join(&written.value),
        };
        directory(
            &path,
            &format!("{}:{}: {key}", self.path.display(), written.line),
        )
    }
}

fn nearest_file(current: &Path) -> Option<PathBuf> {
    let mut folders = current.ancestors();
    folders.find_map(|folder| Some(folder.join(FILE)).filter(|file| file.is_file()))
}

/// The directory without `..` in its path; `origin` says where the path comes from.
fn directory(path: &Path, origin: &str) -> Result<PathBuf, Mistake> {
    let real = fs::canonicalize(path).ok().filter(|path| path.is_dir());
    real.ok_or_else(|| Mistake(format!("{origin}: no directory {}", path.display())))
}
