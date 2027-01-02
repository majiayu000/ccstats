mod common;

use common::{run_ccstats, unique_temp_dir, write_file};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn claude_row(root: &Path, timestamp: &str, tokens: i64, model: &str, id: usize) {
    let row = json!({
        "timestamp": timestamp,
        "message": {
            "id": format!("msg_{id}"),
            "model": model,
            "stop_reason": "end_turn",
            "usage": {"input_tokens": tokens, "output_tokens": 0}
        }
    });
    write_file(
        &root.join(format!(".claude/projects/test/session-{id}.jsonl")),
        &format!("{row}\n"),
    );
}

fn write_week_fixture(root: &Path) {
    for (i, date) in [
        "2024-12-28",
        "2024-12-29",
        "2024-12-30",
        "2024-12-31",
        "2025-01-01",
        "2025-01-02",
        "2025-01-03",
        "2025-01-04",
        "2025-01-05",
        "2025-01-06",
    ]
    .iter()
    .enumerate()
    {
        let tokens = if i == 0 || i == 9 { 999 } else { 10 * i as i64 };
        let model = if i % 2 == 0 {
            "claude-3-opus-20240229"
        } else {
            "claude-3-5-sonnet-20241022"
        };
        claude_row(root, &format!("{date}T12:00:00Z"), tokens, model, i);
    }
}

fn output(args: &[&str], root: &Path) -> Vec<u8> {
    let (ok, stdout, stderr) = run_ccstats(args, &[("HOME", root)]);
    assert!(ok, "{args:?}: {}", String::from_utf8_lossy(&stderr));
    stdout
}

fn json_output(args: &[&str], root: &Path) -> Value {
    serde_json::from_slice(&output(args, root)).expect("structured output")
}

fn week_rows(value: &Value) -> Vec<(&str, i64)> {
    value
        .as_array()
        .expect("week rows")
        .iter()
        .map(|row| {
            (
                row["week"].as_str().unwrap(),
                row["total_tokens"].as_i64().unwrap(),
            )
        })
        .collect()
}

const CLAUDE_ARGS: &[&str] = &[
    "weekly",
    "--source",
    "claude",
    "-O",
    "--no-cost",
    "--no-color",
    "--no-cache",
    "--timezone",
    "UTC",
    "--since",
    "2024-12-29",
    "--until",
    "2025-01-05",
];

#[test]
fn all_weekdays_preserve_prefiltered_tokens_and_model_breakdown() {
    let root = unique_temp_dir("week-start-seven");
    write_week_fixture(&root);
    let mut default_args = CLAUDE_ARGS.to_vec();
    default_args.extend(["--json", "--breakdown"]);
    let default = output(&default_args, &root);
    for (start, first, second, first_tokens, second_tokens) in [
        ("monday", "2024-12-23", "2024-12-30", 10, 350),
        ("tuesday", "2024-12-24", "2024-12-31", 30, 330),
        ("wednesday", "2024-12-25", "2025-01-01", 60, 300),
        ("thursday", "2024-12-26", "2025-01-02", 100, 260),
        ("friday", "2024-12-27", "2025-01-03", 150, 210),
        ("saturday", "2024-12-28", "2025-01-04", 210, 150),
        ("sunday", "2024-12-29", "2025-01-05", 280, 80),
    ] {
        let mut args = default_args.clone();
        args.extend(["--start-of-week", start]);
        let actual = output(&args, &root);
        if start == "monday" {
            assert_eq!(actual, default, "explicit and implicit Monday differ");
        }
        let value: Value = serde_json::from_slice(&actual).unwrap();
        assert_eq!(
            week_rows(&value),
            [(first, first_tokens), (second, second_tokens)]
        );
        if start == "sunday" {
            let mut model_totals: Vec<_> = value[0]["breakdown"]
                .as_array()
                .unwrap()
                .iter()
                .map(|model| model["total_tokens"].as_i64().unwrap())
                .collect();
            model_totals.sort_unstable();
            assert_eq!(model_totals, [120, 160]);
            assert_eq!(value[1]["breakdown"].as_array().unwrap().len(), 1);
            assert_eq!(value[1]["breakdown"][0]["total_tokens"], 80);
        }
        for row in value.as_array().unwrap() {
            let total = row["total_tokens"].as_i64().unwrap();
            let models: i64 = row["breakdown"]
                .as_array()
                .unwrap()
                .iter()
                .map(|model| model["total_tokens"].as_i64().unwrap())
                .sum();
            assert_eq!(models, total);
        }
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn sunday_csv_and_table_use_same_year_boundary_and_filter() {
    let root = unique_temp_dir("week-start-formats");
    write_week_fixture(&root);
    let mut args = CLAUDE_ARGS.to_vec();
    args.extend(["--start-of-week", "sunday"]);
    let table = String::from_utf8(output(&args, &root)).unwrap();
    for (date, tokens) in [("2024-12-29", "280"), ("2025-01-05", "80")] {
        let line = table.lines().find(|line| line.contains(date)).unwrap();
        assert!(line.contains(tokens), "{line}");
    }
    assert!(!table.contains("2024-12-23"));
    args.push("--csv");
    let csv = String::from_utf8(output(&args, &root)).unwrap();
    let mut lines = csv.lines();
    let header: Vec<_> = lines.next().unwrap().split(',').collect();
    assert_eq!(header[0], "week");
    let column = header.iter().position(|s| *s == "total_tokens").unwrap();
    let rows: Vec<_> = lines
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let cells: Vec<_> = line.split(',').collect();
            (cells[0], cells[column])
        })
        .collect();
    assert_eq!(rows, [("2024-12-29", "280"), ("2025-01-05", "80")]);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn local_civil_date_controls_sunday_week_at_dst_and_leap_day() {
    let root = unique_temp_dir("week-start-local-date");
    for (i, (timestamp, tokens)) in [
        ("2026-03-08T04:30:00Z", 10), // Saturday in New York
        ("2026-03-08T05:30:00Z", 20), // Sunday before DST change
        ("2026-03-08T07:30:00Z", 30), // Sunday after DST change
        ("2024-02-29T12:00:00Z", 40), // leap day, Thursday
    ]
    .iter()
    .enumerate()
    {
        claude_row(&root, timestamp, *tokens, "claude-3-5-sonnet-20241022", i);
    }
    let base = [
        "weekly",
        "--source",
        "claude",
        "-O",
        "--no-cost",
        "--json",
        "--timezone",
        "America/New_York",
        "--no-cache",
    ];
    let mut dst = base.to_vec();
    dst.extend([
        "--since",
        "2026-03-07",
        "--until",
        "2026-03-08",
        "--start-of-week",
        "sunday",
    ]);
    assert_eq!(
        week_rows(&json_output(&dst, &root)),
        [("2026-03-01", 10), ("2026-03-08", 50)]
    );
    let mut leap = base.to_vec();
    leap.extend([
        "--since",
        "2024-02-29",
        "--until",
        "2024-02-29",
        "--start-of-week",
        "friday",
    ]);
    assert_eq!(week_rows(&json_output(&leap, &root)), [("2024-02-23", 40)]);
    let _ = fs::remove_dir_all(root);
}

fn codex_row(root: &Path, timestamp: &str, tokens: i64, id: usize) {
    let usage = json!({"input_tokens":tokens,"cached_input_tokens":0,"output_tokens":0,
        "reasoning_output_tokens":0,"total_tokens":tokens});
    let row = json!({"timestamp":timestamp,"type":"event_msg","payload":{"type":"token_count",
        "info":{"total_token_usage":usage,"last_token_usage":usage,"model":"gpt-5"}}});
    write_file(
        &root.join(format!(".codex/sessions/session-{id}.jsonl")),
        &format!("{row}\n"),
    );
}

#[test]
fn all_source_sections_combined_and_codex_alias_share_week_boundary() {
    let root = unique_temp_dir("week-start-all");
    write_week_fixture(&root);
    codex_row(&root, "2024-12-29T12:00:00Z", 1000, 1);
    codex_row(&root, "2025-01-05T12:00:00Z", 2000, 2);
    let common = [
        "-O",
        "--no-cost",
        "--no-cache",
        "--no-color",
        "--timezone",
        "UTC",
        "--since",
        "2024-12-29",
        "--until",
        "2025-01-05",
        "--start-of-week",
        "sunday",
    ];
    let mut args = vec!["weekly", "--source", "all", "--json", "--breakdown"];
    args.extend(common);
    let all = json_output(&args, &root);
    assert_eq!(
        week_rows(&all["total"]),
        [("2024-12-29", 1280), ("2025-01-05", 2080)]
    );
    let sections = all["sources"].as_array().unwrap();
    let claude = &sections.iter().find(|s| s["source"] == "claude").unwrap()["rows"];
    assert_eq!(week_rows(claude), [("2024-12-29", 280), ("2025-01-05", 80)]);
    let codex = &sections.iter().find(|s| s["source"] == "codex").unwrap()["rows"];
    assert_eq!(
        week_rows(codex),
        [("2024-12-29", 1000), ("2025-01-05", 2000)]
    );
    args.push("--no-source-breakdown");
    assert_eq!(
        week_rows(&json_output(&args, &root)),
        week_rows(&all["total"])
    );
    let mut alias = vec!["codex", "weekly", "--json"];
    alias.extend(common);
    assert_eq!(week_rows(&json_output(&alias, &root)), week_rows(codex));
    let mut csv = vec!["weekly", "--source", "all", "--csv"];
    csv.extend(common);
    let text = String::from_utf8(output(&csv, &root)).unwrap();
    for prefix in ["claude", "codex", "total"] {
        for date in ["2024-12-29", "2025-01-05"] {
            assert!(
                text.lines()
                    .any(|l| l.starts_with(&format!("{prefix},{date},"))),
                "{text}"
            );
        }
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn grok_reports_follow_the_same_week_keys_as_tokens() {
    let root = unique_temp_dir("week-start-grok");
    let session = root.join(".grok/sessions/%2Ftmp%2Ftest/grok-turn-session");
    write_file(
        &session.join("signals.json"),
        r#"{"contextTokensUsed":999999,"primaryModelId":"grok-build"}"#,
    );
    write_file(
        &session.join("summary.json"),
        r#"{"created_at":"2026-08-15T09:00:00Z","updated_at":"2026-08-17T10:00:00Z","current_model_id":"grok-4.5-build","git_root_dir":"/tmp/test/"}"#,
    );
    let mut lines = String::new();
    for (id, timestamp, input, output, cached, reasoning, ticks) in [
        ("p1", 1786838400_i64, 100, 20, 40, 5, 20_000_000_000_i64),
        ("p2", 1786924800, 50, 10, 10, 2, 5_000_000_000),
    ] {
        let usage = json!({"inputTokens":input,"outputTokens":output,"cachedReadTokens":cached,
            "reasoningTokens":reasoning,"modelCalls":1,"costUsdTicks":ticks});
        let mut turn_usage = usage.clone();
        turn_usage["modelUsage"] = json!({"grok-4.5-build":usage});
        let row = json!({"timestamp":timestamp,"method":"_x.ai/session/update","params":{
            "sessionId":"grok-turn-session","update":{"sessionUpdate":"turn_completed",
            "prompt_id":id,"stop_reason":"end_turn","usage":turn_usage},
            "_meta":{"agentTimestampMs":timestamp*1000}}});
        lines.push_str(&format!("{row}\n"));
    }
    write_file(&session.join("updates.jsonl"), &lines);
    write_file(
        &root.join(".grok/logs/unified.jsonl"),
        r#"{"ts":"2026-08-16T00:00:00Z","sid":"grok-turn-session","msg":"shell.turn.inference_done","ctx":{"loop_index":1,"prompt_tokens":100,"cached_prompt_tokens":40,"completion_tokens":20,"reasoning_tokens":5}}"#,
    );
    let mut args = vec![
        "grok",
        "weekly",
        "--json",
        "-O",
        "--no-cache",
        "--timezone",
        "UTC",
        "--since",
        "2026-08-16",
        "--until",
        "2026-08-17",
    ];
    let monday = json_output(&args, &root);
    assert_eq!(
        week_rows(&monday),
        [("2026-08-10", 120), ("2026-08-17", 60)]
    );
    args.extend(["--start-of-week", "sunday"]);
    let sunday = json_output(&args, &root);
    assert_eq!(week_rows(&sunday), [("2026-08-16", 180)]);
    let row = &sunday[0];
    assert_eq!(row["api_equivalent_cost_coverage"]["total_tokens"], 180);
    assert_eq!(row["api_equivalent_cost_coverage"]["priced_tokens"], 120);
    assert_eq!(
        row["grok_cost_summary"]["provider_metric"]["total_tokens"],
        180
    );
    assert_eq!(
        row["grok_cost_summary"]["provider_metric"]["reported_usd"],
        2.5
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn global_flag_before_alias_and_attached_value_work() {
    let root = unique_temp_dir("week-start-kimi");
    let home = root.join(".kimi");
    let session = home.join("sessions/wd_kimi-proj_6c618ba503c5/session-kimi-1");
    write_file(
        &home.join("session_index.jsonl"),
        &json!({"sessionId":"session-kimi-1","sessionDir":session,"workDir":"/tmp/test"})
            .to_string(),
    );
    write_file(
        &session.join("agents/main/wire.jsonl"),
        r#"{"type":"metadata","protocol_version":1,"created_at":"2026-07-17T23:00:00Z"}
{"type":"usage.record","model":"kimi-code/k3","usage":{"inputOther":1000,"output":500,"inputCacheRead":200,"inputCacheCreation":300},"usageScope":"turn","time":1784247404495}
{"type":"usage.record","model":"kimi-code/k3","usage":{"inputOther":2000,"output":1000,"inputCacheRead":0,"inputCacheCreation":0},"usageScope":"turn","time":1784247422916}
"#,
    );
    let args = [
        "--start-of-week=sunday",
        "kimi",
        "weekly",
        "--json",
        "-O",
        "--no-cost",
        "--no-cache",
        "--timezone",
        "UTC",
        "--since",
        "2026-07-17",
        "--until",
        "2026-07-17",
    ];
    let (ok, stdout, stderr) = run_ccstats(&args, &[("HOME", &root), ("KIMI_CODE_HOME", &home)]);
    assert!(ok, "{}", String::from_utf8_lossy(&stderr));
    let value: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(week_rows(&value), [("2026-07-12", 5000)]);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn invalid_weekday_and_nonweekly_commands_are_explicit_errors() {
    let root = unique_temp_dir("week-start-errors");
    for args in [
        vec!["weekly", "--start-of-week", "funday"],
        vec!["daily", "--start-of-week", "sunday"],
        vec!["monthly", "--start-of-week", "sunday"],
        vec!["today", "--start-of-week", "sunday"],
        vec!["codex", "quota", "--start-of-week", "sunday"],
        vec!["statusline", "--start-of-week", "sunday"],
    ] {
        let (ok, out, err) = run_ccstats(&args, &[("HOME", &root)]);
        assert!(!ok && out.is_empty(), "{args:?}");
        assert!(String::from_utf8_lossy(&err).contains("--start-of-week"));
    }
    let _ = fs::remove_dir_all(root);
}
