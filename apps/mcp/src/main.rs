//! Maham MCP server.
//!
//! Speaks the Model Context Protocol over stdio, exposes the local workspace as
//! tools and resources, and routes every mutation through `maham-engine`.

mod extra;
mod extra_defs;
mod server;
mod workspace;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut root: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--workspace" | "-w" => {
                let Some(path) = args.next() else {
                    eprintln!("maham-mcp: --workspace needs a path");
                    return ExitCode::FAILURE;
                };
                root = Some(PathBuf::from(path));
            }
            "--help" | "-h" => {
                println!(
                    "maham-mcp: Model Context Protocol stdio server for Maham\n\
                     Usage: maham-mcp [--workspace <path>]\n\
                     The workspace can also be set with MAHAM_WORKSPACE."
                );
                return ExitCode::SUCCESS;
            }
            "--version" | "-V" => {
                println!("maham-mcp {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("maham-mcp: unknown argument '{other}'");
                return ExitCode::FAILURE;
            }
        }
    }

    let root = workspace::resolve(root.as_deref());
    match server::Server::new(root).run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("maham-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}
