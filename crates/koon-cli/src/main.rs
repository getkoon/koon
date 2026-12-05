//! The `koon` command.

mod cli;

use std::process::ExitCode;

fn main() -> ExitCode {
    cli::main_with(std::env::args().collect())
}
