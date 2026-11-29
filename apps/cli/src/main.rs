//! Agent-friendly command line interface for Maham workspaces.
//!
//! The CLI is a thin adapter over `maham-engine`: all reads and writes go
//! through the same command API as the desktop and web apps.

mod args;
mod commands;
mod error;
mod output;
mod tools;
mod workspace;

use std::process::ExitCode;

use clap::Parser;

use crate::args::Cli;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json_output = cli.json;

    match commands::run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if json_output {
                eprintln!(
                    "{}",
                    serde_json::json!({ "ok": false, "error": error.to_string() })
                );
            } else {
                eprintln!("error: {error}");
            }
            ExitCode::FAILURE
        }
    }
}
