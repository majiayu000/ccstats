mod common;

use common::{run_ccstats, write_file};
use serde_json::{Value, json};
use std::path::Path;

fn chat(root: &Path, input: u64) {
    write_file(
        &root.join("tmp/project/chats/session.json"),
        &json!({"sessionId":"test","messages":[{
            "id":"x","timestamp":"2026-12-29T03:04:05Z","model":"gemini-2.5-pro",
            "tokens":{"input":input,"output":30,"total":input+30}
        }]})
        .to_string(),
    );
}

fn daily(home: &Path, profile: Option<&Path>) -> Value {
    let mut env = vec![("HOME", home)];
    if let Some(path) = profile {
        env.push(("GEMINI_CLI_HOME", path));
    }
    let (ok, stdout, stderr) = run_ccstats(
        &["daily", "--source", "gemini", "--offline", "--json"],
        &env,
    );
    assert!(ok, "{}", String::from_utf8_lossy(&stderr));
    if stdout.starts_with(b"No Gemini CLI usage data found") {
        return Value::Null;
    }
    let rows: Vec<Value> = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(rows.len(), 1);
    rows.into_iter().next().unwrap()
}

#[test]
fn profile_uses_gemini_cli_layout_instead_of_default_or_legacy() {
    let home = tempfile::tempdir().unwrap();
    let profile = home.path().join("work [1]");
    chat(&home.path().join(".gemini"), 620);
    chat(&profile.join(".gemini"), 120);
    assert_eq!(daily(home.path(), None)["total_tokens"], 650);
    assert_eq!(daily(home.path(), Some(&profile))["total_tokens"], 150);
    chat(&profile, 920);
    assert_eq!(daily(home.path(), Some(&profile))["total_tokens"], 150);
}

#[test]
fn legacy_layout_only_applies_when_preferred_tmp_is_missing() {
    let home = tempfile::tempdir().unwrap();
    let profile = home.path().join("work");
    chat(&profile, 920);
    assert_eq!(daily(home.path(), Some(&profile))["total_tokens"], 950);
    std::fs::create_dir_all(profile.join(".gemini/tmp")).unwrap();
    assert_eq!(daily(home.path(), Some(&profile)), Value::Null);
}

#[test]
fn invalid_preferred_root_does_not_select_legacy_usage() {
    let home = tempfile::tempdir().unwrap();
    let profile = home.path().join("work");
    chat(&profile, 920);
    write_file(&profile.join(".gemini/tmp"), "not a directory");
    let row = daily(home.path(), Some(&profile));
    assert!(row.get("total_tokens").is_none());
    assert!(row["data_quality"]["parse_errors"].as_u64().unwrap() > 0);
}
