mod common;

use common::{run_ccstats, write_file};
use serde_json::{Value, json};

#[test]
fn equal_cost_and_token_projects_have_stable_path_order() {
    let root = tempfile::tempdir().unwrap();
    let codex = root.path().join("codex");
    let cache = root.path().join("cache");
    let model = "gpt-5";
    for (id, cwd, tokens) in [
        ("zeta", "/zeta", 32),
        ("gamma", "/gamma", 32),
        ("alpha", "/alpha", 32),
        ("beta", "/beta", 32),
        ("higher", "/higher", 64),
        ("lower", "/lower", 16),
    ] {
        let rows = [
            json!({"type":"session_meta","timestamp":"2026-10-01T07:00:00Z",
                "payload":{"id":id,"cwd":cwd,"source":"cli"}}),
            json!({"type":"turn_context","timestamp":"2026-10-01T07:00:01Z",
                "payload":{"model":model}}),
            json!({"type":"event_msg","timestamp":"2026-10-01T07:00:02Z",
                "payload":{"type":"token_count","info":{"total_token_usage":{
                    "input_tokens":tokens,"cached_input_tokens":0,"output_tokens":0}}}}),
        ];
        write_file(
            &codex.join(format!("sessions/{id}.jsonl")),
            &rows
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    write_file(
        &cache.join("ccstats/pricing.json"),
        &json!({ (model): {"input_cost_per_token": 0.000001} }).to_string(),
    );
    let envs = [
        ("HOME", root.path()),
        ("CODEX_HOME", codex.as_path()),
        ("XDG_CACHE_HOME", cache.as_path()),
    ];
    for order in ["asc", "desc"] {
        let expected = if order == "asc" {
            ["/lower", "/alpha", "/beta", "/gamma", "/zeta", "/higher"]
        } else {
            ["/higher", "/alpha", "/beta", "/gamma", "/zeta", "/lower"]
        };
        for format in ["--json", "--csv"] {
            let (ok, stdout, stderr) = run_ccstats(
                &[
                    "project",
                    "--source",
                    "codex",
                    "--offline",
                    "--no-cache",
                    "--strict-pricing",
                    "--timezone",
                    "UTC",
                    "--order",
                    order,
                    format,
                ],
                &envs,
            );
            assert!(ok, "{}", String::from_utf8_lossy(&stderr));
            let paths: Vec<String> = if format == "--json" {
                serde_json::from_slice::<Vec<Value>>(&stdout)
                    .unwrap()
                    .iter()
                    .map(|row| row["project_path"].as_str().unwrap().to_string())
                    .collect()
            } else {
                String::from_utf8(stdout)
                    .unwrap()
                    .lines()
                    .skip(1)
                    .filter(|line| !line.starts_with('#'))
                    .map(|line| line.split(',').nth(1).unwrap().to_string())
                    .collect()
            };
            assert_eq!(paths, expected, "{order} {format}");
        }
    }
}
