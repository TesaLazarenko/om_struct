//! Findings about the sources themselves.

use std::fmt;
use std::path::PathBuf;

use crate::project::Unavailability;
use crate::text::Name;

/// Something wrong with modules or files that does not stop the reading.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Problem {
    /// Two addons directories have a module with one name; Odoo uses the first.
    DuplicateModule {
        /// The name.
        name: Name,
        /// The module that is used.
        used: PathBuf,
        /// The module that is not.
        ignored: PathBuf,
    },
    /// A manifest cannot be read, so the module has no view.
    UnreadableManifest {
        /// The module.
        module: Name,
        /// The manifest.
        path: PathBuf,
        /// The line of the problem.
        line: u32,
        /// What is wrong.
        message: Name,
    },
    /// Odoo would not load the module.
    UnavailableModule {
        /// The module.
        module: Name,
        /// Its directory.
        path: PathBuf,
        /// Why.
        reason: Unavailability,
    },
    /// A Python file is broken; what the parser understood is still used.
    UnreadableFile {
        /// The file.
        path: PathBuf,
        /// The line of the problem.
        line: u32,
        /// What is wrong.
        message: Name,
    },
}

impl Problem {
    /// The name of the kind: `DuplicateModule`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::DuplicateModule { .. } => "DuplicateModule",
            Self::UnreadableManifest { .. } => "UnreadableManifest",
            Self::UnavailableModule { .. } => "UnavailableModule",
            Self::UnreadableFile { .. } => "UnreadableFile",
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateModule {
                name,
                used,
                ignored,
            } => write!(
                formatter,
                "{}: module {name} is already used from {}",
                ignored.display(),
                used.display()
            ),
            Self::UnreadableManifest {
                path,
                line,
                message,
                ..
            }
            | Self::UnreadableFile {
                path,
                line,
                message,
            } => {
                write!(formatter, "{}:{line}: {message}", path.display())
            }
            Self::UnavailableModule {
                module,
                path,
                reason,
            } => {
                write!(
                    formatter,
                    "{}: module {module} is not loaded: {reason}",
                    path.display()
                )
            }
        }
    }
}
