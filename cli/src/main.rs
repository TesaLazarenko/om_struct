// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The program `om-struct`.

use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let current = std::env::current_dir().unwrap_or_default();
    let home = std::env::home_dir();
    let output = om_struct_cli::run(&words, &current, home.as_deref());
    // A closed pipe, as after `| head`, is not a failure.
    let _ = io::stdout().lock().write_all(output.text.as_bytes());
    ExitCode::from(output.code)
}
