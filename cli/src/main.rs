// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The program `om-struct`.

use std::io::{self, ErrorKind, Write};
use std::process::ExitCode;

use om_struct_cli::{Output, WRONG_USAGE};

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let home = std::env::home_dir();
    let output = match std::env::current_dir() {
        Ok(current) => om_struct_cli::run(&words, &current, home.as_deref()),
        Err(error) => Output {
            text: format!("error: the current directory: {error}\n"),
            code: WRONG_USAGE,
        },
    };
    let printed = if output.code == WRONG_USAGE {
        io::stderr().lock().write_all(output.text.as_bytes())
    } else {
        io::stdout().lock().write_all(output.text.as_bytes())
    };
    match printed {
        // A closed pipe, as after `| head`, is not a failure.
        Err(error) if error.kind() != ErrorKind::BrokenPipe => {
            let _ = writeln!(io::stderr(), "error: cannot print the answer: {error}");
            ExitCode::from(WRONG_USAGE)
        }
        _ => ExitCode::from(output.code),
    }
}
