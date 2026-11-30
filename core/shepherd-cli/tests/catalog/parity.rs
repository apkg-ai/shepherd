use std::collections::{BTreeMap, BTreeSet};

use clap::CommandFactory;
use serde_json::Value;
use shepherd_cli::Cli;

use crate::contract::{self, DEFERRED};

fn api() -> clap::Command {
    let mut cli = Cli::command();
    cli.build();
    cli.find_subcommand("api").unwrap().clone()
}

fn subcommands() -> BTreeSet<String> {
    api()
        .get_subcommands()
        .map(|command| command.get_name().to_string())
        .filter(|name| name != "help")
        .collect()
}

#[test]
fn api_subcommands_are_the_served_operations() {
    assert_eq!(subcommands(), contract::served());
}

#[test]
fn adapter_map_cli_entries_are_the_api_subcommands_but_the_deferred_pair() {
    let served = contract::served();
    let mut mapped = BTreeSet::new();
    for entry in contract::adapter_map().as_array().unwrap() {
        let op = entry["operation_id"].as_str().unwrap();
        assert_eq!(entry["cli"], format!("shepherd api {op}"));
        mapped.insert(op.to_string());
    }
    for op in DEFERRED {
        assert!(mapped.remove(op), "{op} left the adapter map");
        assert!(!served.contains(op), "#97 serves {op} again: add it");
    }
    assert_eq!(mapped, subcommands());
}

#[test]
fn api_flags_are_the_contract_parameters() {
    let api = api();
    let spec = contract::spec();
    for op in contract::operations(&spec) {
        let name = op["operationId"].as_str().unwrap();
        let command = api.find_subcommand(name).unwrap();
        let actual: BTreeMap<String, bool> = command
            .get_arguments()
            .filter(|arg| !arg.is_global_set() && arg.get_id() != "help")
            .map(|arg| {
                let flag = arg
                    .get_long()
                    .unwrap_or_else(|| panic!("{name}: positional"));
                (flag.to_string(), arg.is_required_set())
            })
            .collect();
        assert_eq!(actual, expected_flags(name, op), "{name}");
    }
}

/// Flag name → required. Protocol headers pass through unchecked: the daemon answers 428.
fn expected_flags(name: &str, op: &Value) -> BTreeMap<String, bool> {
    let mut flags = BTreeMap::new();
    for param in op["parameters"].as_array().unwrap() {
        let param_name = param["name"].as_str().unwrap();
        let required = param["required"].as_bool().unwrap_or(false);
        let flag = match (param["in"].as_str().unwrap(), param_name) {
            ("path" | "query", _) => (param_name.replace('_', "-"), required),
            ("header", "If-Match") => ("if-match".into(), false),
            ("header", "Idempotency-Key") => ("idempotency-key".into(), false),
            ("header", "X-Lease-Token") => ("lease-file".into(), false),
            ("header", "X-CSRF-Token") => continue,
            other => panic!("{name}: unmapped parameter {other:?}"),
        };
        flags.insert(flag.0, flag.1);
    }
    let body = &op["requestBody"]["content"]["application/json"]["schema"]["$ref"];
    if body.is_string() && body != "#/components/schemas/EmptyInput" {
        flags.insert("body-file".into(), true);
    }
    if name == "claimTask" {
        flags.insert("save-lease".into(), true);
    }
    flags
}

#[test]
fn no_database_crate_is_reachable_from_the_cli() {
    let tree = std::process::Command::new(env!("CARGO"))
        .args([
            "tree",
            "--offline",
            "--package",
            "shepherd-cli",
            "--edges",
            "normal",
        ])
        .args(["--prefix", "none", "--format", "{p}"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(tree.status.success(), "{tree:?}");
    let tree = String::from_utf8(tree.stdout).unwrap();
    let reachable: BTreeSet<&str> = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(reachable.contains("shepherd-client"), "{reachable:?}");
    for database in ["shepherd-core", "sqlx", "libsqlite3-sys", "rusqlite"] {
        assert!(!reachable.contains(database), "{database} is reachable");
    }
}
