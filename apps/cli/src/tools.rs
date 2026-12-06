//! Machine-readable command definitions for agents.
//!
//! The manifest is generated from clap's command tree, so it stays in sync
//! with the actual parser instead of being a hand-maintained second source of
//! truth.

use clap::{Arg, ArgAction, Command, CommandFactory};
use serde_json::{json, Value};

use crate::args::Cli;
use crate::error::Result;
use crate::output;

pub fn print() -> Result<()> {
    output::print_json(&build_manifest())
}

fn build_manifest() -> Value {
    let mut command = Cli::command();
    command.build();
    let global_args: Vec<Value> = command
        .get_arguments()
        .filter(|arg| is_user_arg(arg))
        .map(arg_value)
        .collect();
    let mut commands = Vec::new();
    collect_commands(&command, &[], true, &mut commands);

    json!({
        "name": "maham-cli",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Read and mutate Maham tasks and lists. Writes go through the Maham engine.",
        "output": "Human-readable by default. Pass --json for stable JSON on stdout. Errors are printed to stderr and are JSON when --json is set.",
        "exit_codes": {
            "0": "success",
            "1": "runtime error",
            "2": "usage error",
        },
        "global_args": global_args,
        "commands": commands,
    })
}

fn collect_commands(command: &Command, path: &[String], is_root: bool, out: &mut Vec<Value>) {
    let mut current = path.to_vec();
    if !is_root {
        current.push(command.get_name().to_owned());
    }

    let subcommands: Vec<&Command> = command
        .get_subcommands()
        .filter(|subcommand| subcommand.get_name() != "help")
        .collect();
    if subcommands.is_empty() {
        if !is_root {
            out.push(command_value(command, &current.join(" ")));
        }
        return;
    }

    for subcommand in subcommands {
        collect_commands(subcommand, &current, false, out);
    }
}

fn command_value(command: &Command, name: &str) -> Value {
    let args: Vec<Value> = command
        .get_arguments()
        .filter(|arg| is_user_arg(arg))
        .filter(|arg| !matches!(arg.get_id().as_str(), "workspace" | "json"))
        .map(arg_value)
        .collect();
    let aliases: Vec<String> = command.get_visible_aliases().map(str::to_owned).collect();

    let mut usage_command = command.clone();
    let rendered_usage = usage_command.render_usage().to_string();
    let usage = rendered_usage.replacen(
        &format!("Usage: {}", command.get_name()),
        &format!("Usage: maham-cli {name}"),
        1,
    );

    let mut value = json!({
        "name": name,
        "usage": usage,
        "args": args,
    });
    if let Some(about) = command.get_about() {
        value["about"] = json!(about.to_string());
    }
    if let Some(about) = command.get_long_about() {
        value["long_about"] = json!(about.to_string());
    }
    if !aliases.is_empty() {
        value["aliases"] = json!(aliases);
    }
    value
}

fn arg_value(arg: &Arg) -> Value {
    let long = arg.get_long();
    let short = arg.get_short();
    let takes_value = !matches!(
        arg.get_action(),
        ArgAction::SetTrue
            | ArgAction::SetFalse
            | ArgAction::Count
            | ArgAction::Help
            | ArgAction::Version
    );
    let value_names: Vec<String> = if takes_value {
        let names: Vec<String> = arg
            .get_value_names()
            .map(|names| names.iter().map(ToString::to_string).collect())
            .unwrap_or_default();
        if names.is_empty() && arg.get_index().is_some() {
            vec![arg.get_id().as_str().to_uppercase()]
        } else {
            names
        }
    } else {
        Vec::new()
    };
    let possible_values: Vec<Value> = if takes_value {
        arg.get_possible_values()
            .iter()
            .filter(|value| !value.is_hide_set())
            .map(|value| {
                let mut item = json!({ "name": value.get_name() });
                let aliases: Vec<&str> = value.get_name_and_aliases().skip(1).collect();
                if !aliases.is_empty() {
                    item["aliases"] = json!(aliases);
                }
                if let Some(help) = value.get_help() {
                    item["help"] = json!(help.to_string());
                }
                item
            })
            .collect()
    } else {
        Vec::new()
    };

    let mut value = json!({
        "id": arg.get_id().as_str(),
        "name": long
            .map(|long| format!("--{long}"))
            .unwrap_or_else(|| arg.get_id().as_str().to_owned()),
        "short": short.map(|short| format!("-{short}")),
        "positional": long.is_none() && arg.get_index().is_some(),
        "required": arg.is_required_set(),
        "takes_value": takes_value,
        "value_names": value_names,
        "possible_values": possible_values,
    });

    if let Some(help) = arg.get_help() {
        value["help"] = json!(help.to_string());
    }
    if let Some(index) = arg.get_index() {
        value["index"] = json!(index);
    }
    let defaults: Vec<String> = arg
        .get_default_values()
        .iter()
        .map(|value| value.to_string_lossy().into_owned())
        .collect();
    if !defaults.is_empty() {
        value["default"] = json!(defaults);
    }

    value
}

fn is_user_arg(arg: &Arg) -> bool {
    !arg.is_hide_set() && !matches!(arg.get_id().as_str(), "help" | "version")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_lists_the_agent_facing_commands() {
        let manifest = build_manifest();
        let names: Vec<&str> = manifest["commands"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|command| command["name"].as_str())
            .collect();

        assert!(names.contains(&"tasks list"));
        assert!(names.contains(&"tasks create"));
        assert!(names.contains(&"tasks move"));
        assert!(names.contains(&"lists list"));
        assert!(names.contains(&"summary"));
        assert!(names.contains(&"audit list"));
        assert!(names.contains(&"tools"));
    }
}
