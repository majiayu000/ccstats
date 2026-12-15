mod common;
use common::{run_ccstats, write_file};
use serde_json::{Value, json};

#[test]
fn daily_weekly_and_monthly_exports_round_cache_hit_rate_like_json() {
    let root = tempfile::tempdir().unwrap();
    let codex = root.path().join("codex");
    let session = codex.join("sessions/rounding.jsonl");
    let rows = [
        json!({"type":"session_meta","timestamp":"2026-10-01T07:00:00Z",
            "payload":{"id":"rounding","cwd":"/demo","source":"cli"}}),
        json!({"type":"turn_context","timestamp":"2026-10-01T07:00:01Z",
            "payload":{"model":"model-fixture"}}),
        json!({"type":"event_msg","timestamp":"2026-10-01T07:00:02Z",
            "payload":{"type":"token_count","info":{"total_token_usage":{
                "input_tokens":32,"cached_input_tokens":1,"output_tokens":1}}}}),
    ];
    write_file(
        &session,
        &rows
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let envs = [("HOME", root.path()), ("CODEX_HOME", codex.as_path())];
    // One cache hit in 32 input tokens is exactly 3.125%, a rounding tie.
    for command in ["daily", "weekly", "monthly"] {
        for breakdown in [false, true] {
            let export = |format: &str| {
                let mut args = vec![
                    command,
                    "--source",
                    "codex",
                    "--offline",
                    "--no-cost",
                    "--no-cache",
                    "--timezone",
                    "UTC",
                    format,
                ];
                if breakdown {
                    args.push("--breakdown");
                }
                let (ok, stdout, stderr) = run_ccstats(&args, &envs);
                assert!(ok, "{}", String::from_utf8_lossy(&stderr));
                String::from_utf8(stdout).unwrap()
            };
            let report: Value = serde_json::from_str(&export("--json")).unwrap();
            let json_row = if breakdown {
                &report[0]["breakdown"][0]
            } else {
                &report[0]
            };
            assert_eq!(json_row["cache_hit_rate"], json!(3.13));
            let csv = export("--csv");
            let mut lines = csv.lines();
            // This synthetic model ID and each data field are comma-free.
            let headers = lines.next().unwrap().split(',').collect::<Vec<_>>();
            let values = lines.next().unwrap().split(',').collect::<Vec<_>>();
            let field = |name: &str| values[headers.iter().position(|h| *h == name).unwrap()];
            assert_eq!(field("total_tokens"), "33");
            if breakdown {
                assert_eq!(field("model"), json_row["model"].as_str().unwrap());
            }
            assert_eq!(
                field("cache_hit_rate"),
                "3.13",
                "{command}, breakdown={breakdown}"
            );
        }
    }
}
