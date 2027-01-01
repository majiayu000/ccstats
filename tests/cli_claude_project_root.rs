mod common;

use common::{run_ccstats, write_file};
use serde_json::Value;

#[test]
fn claude_projects_are_relative_to_the_config_root_even_with_cached_files() {
    let home = tempfile::tempdir().unwrap();
    let outer = home.path();
    let config = outer.join("projects/cfg");
    let cache = outer.join("cache");
    for (log, id, tokens) in [
        ("alpha/main.jsonl", "main", 100),
        ("alpha/subagents/agent-flat.jsonl", "flat", 20),
        (
            "projects/parent/subagents/agent-nested.jsonl",
            "nested",
            200,
        ),
    ] {
        write_file(
            &config.join("projects").join(log),
            &serde_json::json!({
                "timestamp": "2026-02-06T10:00:00Z",
                "message": {
                    "id": id, "model": "claude-sonnet-4-6", "stop_reason": "end_turn",
                    "usage": {"input_tokens": tokens, "output_tokens": 0}
                }
            })
            .to_string(),
        );
    }
    let totals = |root: &std::path::Path| {
        let (ok, stdout, stderr) = run_ccstats(
            &["project", "--source", "claude", "-j", "-O", "--no-cost"],
            &[
                ("HOME", outer),
                ("CLAUDE_CONFIG_DIR", root),
                ("XDG_CACHE_HOME", &cache),
            ],
        );
        assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));
        let rows: Vec<Value> = serde_json::from_slice(&stdout).unwrap();
        rows.into_iter()
            .map(|row| {
                (
                    row["project_path"].as_str().unwrap().to_owned(),
                    row["total_tokens"].as_u64().unwrap(),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };

    // The same files can also be discovered as descendants of the outer project.
    assert_eq!(totals(outer), [("cfg".to_owned(), 320)].into());
    assert_eq!(
        totals(&config),
        [("alpha".to_owned(), 120), ("projects".to_owned(), 200)].into()
    );
    assert_eq!(totals(outer), [("cfg".to_owned(), 320)].into());
}
