use crate::{CliError, cargo, value};
use perk_compiler::tooling;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn read(file: &str) -> Result<Value, String> {
    let data = std::fs::read(file).map_err(|e| format!("reading {file}: {e}"))?;
    serde_json::from_slice(&data).map_err(|e| format!("{file}: {e}"))
}

fn contracts(report: &Value) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    for f in report["facts"].as_array().ok_or("missing facts in inspection report")? {
        if f["kind"] == "source" {
            out.insert(json!({"source":f["source"],"args":f["args"],"load":f["load"],"label":f["label"]}).to_string());
        }
    }
    Ok(out)
}

fn fields(report: &Value) -> Result<BTreeSet<&str>, String> {
    report["projection"]
        .as_array()
        .ok_or("missing projection in inspection report")?
        .iter()
        .map(|v| v.as_str().ok_or_else(|| "invalid projection field".into()))
        .collect()
}

fn compare(old: &Value, new: &Value) -> Result<Value, String> {
    if old["schema"] != 1 || old["route"] != new["route"] {
        return Err("expected a saved native inspect report for the same route".into());
    }
    let a = fields(old)?;
    let b = fields(new)?;
    let removed: Vec<_> = a.difference(&b).collect();
    let added: Vec<_> = b.difference(&a).collect();
    let widened: Vec<_> = added
        .iter()
        .filter(|name| a.iter().any(|before| before.starts_with(&format!("{name}."))))
        .collect();
    // A formerly whole record was recursively camelCased, whereas
    // selected keys use the exact spelling requested by the template.
    let mut spelling = Vec::new();
    for name in &added {
        let mut parts = name.split('.');
        let mut prefix = parts.next().unwrap_or_default().to_string();
        let mut whole = false;
        for key in parts {
            whole |= a.contains(prefix.as_str());
            if whole && key.trim_start_matches('_').contains('_') {
                spelling.push(json!({"record":prefix,"key":key,"was":"camelCase"}));
            }
            prefix.push('.');
            prefix.push_str(key);
        }
    }
    let old_sources = contracts(old)?;
    let new_sources = contracts(new)?;
    let changed = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
        a.difference(b)
            .map(|s| serde_json::from_str::<Value>(s).unwrap())
            .collect::<Vec<_>>()
    };
    Ok(
        json!({"removedFields":removed,"addedFields":added,"newWholeValues":widened,"keyChanges":spelling,
        "removedContracts":changed(&old_sources,&new_sources),"addedContracts":changed(&new_sources,&old_sources)}),
    )
}

pub(super) fn main(command: &str, mut args: impl Iterator<Item = String>) -> Result<(), CliError> {
    let (mut package, mut baseline) = (None, None);
    let (mut widgets, mut json) = (false, false);
    let mut legacy = false;
    let mut positional = vec![];
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Err(CliError::Help),
            "-p" | "--package" => package = Some(value(&mut args, &arg)?),
            "--json" => json = true,
            "--widgets" if command == "inspect" => widgets = true,
            "--baseline-0.16" if command == "inspect" => legacy = true,
            "--compare" if command == "inspect" => baseline = Some(value(&mut args, &arg)?),
            v if v.starts_with('-') => return Err(CliError::Usage(format!("unknown option {v}"))),
            _ => positional.push(arg),
        }
    }
    if legacy && (widgets || baseline.is_some() || positional.len() != 1) {
        return Err(CliError::Usage(
            "--baseline-0.16 requires a route and no --compare or --widgets".into(),
        ));
    }
    let report = if legacy {
        let ws = cargo::app(package.as_deref())?;
        tooling::native_baseline_016(ws.dir(), &positional[0])?
    } else if widgets && positional.is_empty() && baseline.is_none() {
        tooling::native_widgets()
    } else {
        if widgets || positional.len() != if command == "inspect" { 1 } else { 2 } {
            return Err(CliError::Usage(format!("invalid arguments for native {command}")));
        }
        let ws = cargo::app(package.as_deref())?;
        let mut compiled = tooling::inspect_native(ws.dir(), &positional[0])?;
        if command == "replay" {
            super::replay::run(&compiled, &read(&positional[1])?)?
        } else {
            if let Some(file) = baseline {
                let old = if file == "0.16" {
                    tooling::native_baseline_016(ws.dir(), &positional[0])?
                } else {
                    read(&file)?
                };
                compiled.report["diff"] = compare(&old, &compiled.report)?;
            }
            compiled.report
        }
    };
    if json {
        println!("{report}");
    } else {
        println!("{report:#}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn widgets_include_supported_bindings_and_events() {
        let widgets = tooling::native_widgets();
        assert!(
            widgets["TextField"]["attributes"]
                .as_array()
                .unwrap()
                .contains(&json!("bind:value"))
        );
        assert!(widgets["Button"]["events"].as_array().unwrap().contains(&json!("onclick")));
    }

    #[test]
    fn comparison_reports_removed_arguments_and_whole_records() {
        let old = json!({"schema":1,"route":"/","projection":["owner.name","owner.id","body"],
            "facts":[{"kind":"source","source":"article","args":{"id":"a"}}]});
        let new = json!({"schema":1,"route":"/","projection":["owner"],
            "facts":[{"kind":"source","source":"article","args":{"slug":"a"}}]});
        let diff = compare(&old, &new).unwrap();
        assert_eq!(diff["newWholeValues"], json!(["owner"]));
        assert_eq!(diff["removedFields"], json!(["body", "owner.id", "owner.name"]));
        assert_eq!(diff["removedContracts"][0]["args"]["id"], "a");
        assert!(compare(&json!({}), &new).is_err());
        let mut selected = new.clone();
        selected["projection"] = json!(["owner.name.full_name"]);
        let diff = compare(&new, &selected).unwrap();
        assert_eq!(diff["keyChanges"][0]["key"], "full_name");
    }
}
