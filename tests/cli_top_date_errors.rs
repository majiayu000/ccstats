mod common;

use common::{run_ccstats, unique_temp_dir, write_file};
use serde_json::Value;
use std::fs;

#[test]
fn top_model_json_ranks_consumers_with_share() {
    let root = unique_temp_dir("top-model-json");
    // Two models in the same day; gpt-5 has more billable tokens, so it
    // should rank #1 regardless of cost knowledge.
    let claude_file = root.join(".claude/projects/myproject/session.jsonl");
    write_file(
        &claude_file,
        r#"{"timestamp":"2026-02-06T10:00:00Z","message":{"id":"msg_1","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
{"timestamp":"2026-02-06T11:00:00Z","message":{"id":"msg_2","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":200,"output_tokens":80,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
{"timestamp":"2026-02-06T12:00:00Z","message":{"id":"msg_3","model":"claude-3-haiku-20240307","stop_reason":"end_turn","usage":{"input_tokens":50,"output_tokens":10,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
"#,
    );

    let (ok, stdout, stderr) = run_ccstats(
        &[
            "top",
            "-j",
            "-O",
            "--timezone",
            "UTC",
            "--since",
            "2026-02-06",
            "--until",
            "2026-02-06",
        ],
        &[("HOME", &root)],
    );
    assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));

    let json: Value = serde_json::from_slice(&stdout).expect("json");
    assert_eq!(json["dimension"].as_str(), Some("model"));
    let entries = json["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    // First row is whichever model has more cost; both rows must report
    // a numeric share that sums close to 100.
    let share_sum: f64 = entries
        .iter()
        .map(|e| e["share_percent"].as_f64().unwrap_or(0.0))
        .sum();
    assert!(
        (share_sum - 100.0).abs() < 0.5,
        "share_sum should be ~100, got {share_sum}"
    );
    // Rank field must be present and start at 1.
    assert_eq!(entries[0]["rank"].as_i64(), Some(1));
    assert_eq!(entries[1]["rank"].as_i64(), Some(2));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn top_table_distinguishes_cost_ranking_from_token_shares() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let cache = home.join("cache");
    for (project, model, tokens) in [
        ("alpha", "claude-3-5-sonnet-20241022", 1000),
        ("beta", "mystery-model", 9000),
        ("gamma", "unpriced-model", 500),
    ] {
        write_file(
            &home.join(format!(".claude/projects/{project}/session.jsonl")),
            &serde_json::json!({
                "timestamp": "2026-02-06T10:00:00Z",
                "message": {
                    "id": project, "model": model, "stop_reason": "end_turn",
                    "usage": {"input_tokens": tokens, "output_tokens": 0}
                }
            })
            .to_string(),
        );
    }
    let table = |extra: &[&str]| {
        let mut args = vec![
            "top",
            "-O",
            "--source",
            "claude",
            "--strict-pricing",
            "--no-color",
        ];
        args.extend_from_slice(extra);
        let (ok, stdout, stderr) =
            run_ccstats(&args, &[("HOME", home), ("XDG_CACHE_HOME", &cache)]);
        assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));
        String::from_utf8(stdout).unwrap()
    };

    assert!(table(&[]).contains("model(s) — by tokens"));
    write_file(
        &cache.join("ccstats/pricing.json"),
        r#"{"claude-3-5-sonnet-20241022":{"input_cost_per_token":0.00001}}"#,
    );
    let mixed = table(&[]);
    assert!(
        mixed.contains("model(s) — by cost (unknown last); share by tokens"),
        "{mixed}"
    );
    assert!(
        table(&["--limit", "1"])
            .lines()
            .next()
            .unwrap()
            .ends_with("1 of 3 model(s) — by cost")
    );

    let hidden = table(&["--dim", "project", "--limit", "2", "--no-cost"]);
    assert!(
        hidden.contains("2 of 3 project(s) — by cost (unknown last); share by tokens"),
        "{hidden}"
    );
    assert!(!hidden.contains('$'));
    let mut rows = hidden
        .lines()
        .filter(|line| line.contains("alpha") || line.contains("beta"));
    let first = rows.next().unwrap();
    let second = rows.next().unwrap();
    assert!(
        first.contains("alpha") && first.contains("10.0%"),
        "{first}"
    );
    assert!(
        second.contains("beta") && second.contains("90.0%"),
        "{second}"
    );
}

#[test]
fn top_hidden_cost_preserves_cached_ranking_and_strict_pricing() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let cache = home.join("cache");
    let sonnet = "claude-3-5-sonnet-20241022";
    let haiku = "claude-3-haiku-20240307";
    for (project, model, tokens) in [("alpha", sonnet, 1000), ("beta", haiku, 9000)] {
        write_file(
            &home.join(format!(".claude/projects/{project}/session.jsonl")),
            &serde_json::json!({
                "timestamp": "2026-02-06T10:00:00Z",
                "message": {
                    "id": project, "model": model, "stop_reason": "end_turn",
                    "usage": {"input_tokens": tokens, "output_tokens": 0}
                }
            })
            .to_string(),
        );
    }
    let top = |extra: &[&str]| -> Value {
        let mut args = vec!["top", "-O", "--source", "claude", "--json"];
        args.extend_from_slice(extra);
        let (ok, stdout, stderr) =
            run_ccstats(&args, &[("HOME", home), ("XDG_CACHE_HOME", &cache)]);
        assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));
        serde_json::from_slice(&stdout).unwrap()
    };

    // Strict pricing without a cache must not use built-in model rates.
    let uncached = top(&["--strict-pricing", "--no-cost"]);
    assert_eq!(uncached["share_basis"], "tokens");
    assert_eq!(uncached["entries"][0]["name"], "3-haiku");
    assert_eq!(uncached["entries"][0]["share_percent"], 90.0);

    // These rates put Sonnet first, unlike the built-in fallback rates.
    write_file(
        &cache.join("ccstats/pricing.json"),
        &serde_json::json!({
            (sonnet): {"input_cost_per_token": 0.00001},
            (haiku): {"input_cost_per_token": 0.0000001}
        })
        .to_string(),
    );
    let visible = top(&["--strict-pricing"]);
    assert_eq!(visible["entries"][0]["name"], "3-5-sonnet");
    assert_eq!(visible["entries"][0]["share_percent"], 91.74);
    for hidden in [
        top(&["--strict-pricing", "--no-cost"]),
        top(&["--cost", "hide", "--currency", "CNY"]),
    ] {
        assert_eq!(hidden["share_basis"], "cost");
        assert_eq!(hidden["entries"].as_array().unwrap().len(), 2);
        for i in 0..2 {
            let row = &hidden["entries"][i];
            assert_eq!(row["name"], visible["entries"][i]["name"]);
            assert_eq!(row["share_percent"], visible["entries"][i]["share_percent"]);
            assert!(row.get("cost_usd").is_none());
            assert!(row.get("cost_local").is_none());
            assert!(row.get("pricing_source").is_none());
        }
    }
}

#[test]
fn hidden_top_warns_and_skips_estimates_on_corrupt_pricing() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let cache = home.join("cache");
    write_file(&cache.join("ccstats/pricing.json"), "{");
    write_file(
        &home.join(".claude/projects/alpha/session.jsonl"),
        r#"{"timestamp":"2026-02-06T10:00:00Z","message":{"id":"a","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":1000,"output_tokens":0}}}"#,
    );
    let report = |command| {
        run_ccstats(
            &[command, "-O", "--source", "claude", "--no-cost", "--json"],
            &[("HOME", home), ("XDG_CACHE_HOME", &cache)],
        )
    };
    let (ok, stdout, stderr) = report("top");
    assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));
    assert!(String::from_utf8_lossy(&stderr).contains("ranking without model price estimates"));
    let top: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(top["share_basis"], "tokens");
    assert_eq!(top["entries"][0]["total_tokens"], 1000);

    let (ok, _, stderr) = report("daily");
    assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));
    assert!(!String::from_utf8_lossy(&stderr).contains("pricing cache"));
}

#[test]
fn top_csv_includes_rank_and_share_columns() {
    let root = unique_temp_dir("top-csv");
    let claude_file = root.join(".claude/projects/myproject/session.jsonl");
    write_file(
        &claude_file,
        r#"{"timestamp":"2026-02-06T10:00:00Z","message":{"id":"msg_1","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
"#,
    );

    let (ok, stdout, stderr) = run_ccstats(
        &[
            "top",
            "--csv",
            "-O",
            "--timezone",
            "UTC",
            "--since",
            "2026-02-06",
            "--until",
            "2026-02-06",
        ],
        &[("HOME", &root)],
    );
    assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));

    let output = String::from_utf8(stdout).expect("utf8");
    let lines: Vec<&str> = output.lines().collect();
    assert!(
        lines[0].starts_with("rank,model,count,"),
        "csv header: {}",
        lines[0]
    );
    assert!(
        lines[0].contains("share_percent"),
        "csv header missing share_percent: {}",
        lines[0]
    );
    assert!(
        lines[0].contains("cost_usd"),
        "cost_usd should be present when --no-cost is absent: {}",
        lines[0]
    );
    assert_eq!(lines.len(), 2, "header + 1 model row");
    assert!(lines[1].starts_with("1,3-5-sonnet,"), "row: {}", lines[1]);

    let _ = fs::remove_dir_all(root);
}

#[test]
fn top_limit_caps_displayed_rows() {
    let root = unique_temp_dir("top-limit");
    // Five distinct models; limit=2 should cap output to two entries.
    let claude_file = root.join(".claude/projects/myproject/session.jsonl");
    write_file(
        &claude_file,
        r#"{"timestamp":"2026-02-06T10:00:00Z","message":{"id":"m1","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":500,"output_tokens":50,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
{"timestamp":"2026-02-06T10:01:00Z","message":{"id":"m2","model":"claude-3-5-haiku-20241022","stop_reason":"end_turn","usage":{"input_tokens":400,"output_tokens":40,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
{"timestamp":"2026-02-06T10:02:00Z","message":{"id":"m3","model":"claude-3-opus-20240229","stop_reason":"end_turn","usage":{"input_tokens":300,"output_tokens":30,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
{"timestamp":"2026-02-06T10:03:00Z","message":{"id":"m4","model":"claude-2","stop_reason":"end_turn","usage":{"input_tokens":200,"output_tokens":20,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
{"timestamp":"2026-02-06T10:04:00Z","message":{"id":"m5","model":"claude-instant","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":10,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
"#,
    );

    let (ok, stdout, stderr) = run_ccstats(
        &[
            "top",
            "--limit",
            "2",
            "-j",
            "-O",
            "--timezone",
            "UTC",
            "--since",
            "2026-02-06",
            "--until",
            "2026-02-06",
        ],
        &[("HOME", &root)],
    );
    assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));

    let json: Value = serde_json::from_slice(&stdout).expect("json");
    assert_eq!(json["limit"].as_i64(), Some(2));
    assert_eq!(json["displayed"].as_i64(), Some(2));
    assert_eq!(json["total_rows"].as_i64(), Some(5));
    assert_eq!(json["entries"].as_array().unwrap().len(), 2);

    let _ = fs::remove_dir_all(root);
}

#[test]
fn top_dim_project_ranks_projects() {
    let root = unique_temp_dir("top-project");
    let p1 = root.join(".claude/projects/alpha/s1.jsonl");
    let p2 = root.join(".claude/projects/beta/s2.jsonl");
    write_file(
        &p1,
        r#"{"timestamp":"2026-02-06T10:00:00Z","message":{"id":"a1","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":1000,"output_tokens":500,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
"#,
    );
    write_file(
        &p2,
        r#"{"timestamp":"2026-02-06T10:00:00Z","message":{"id":"b1","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
"#,
    );

    let (ok, stdout, stderr) = run_ccstats(
        &[
            "top",
            "--dim",
            "project",
            "-j",
            "-O",
            "--timezone",
            "UTC",
            "--since",
            "2026-02-06",
            "--until",
            "2026-02-06",
        ],
        &[("HOME", &root)],
    );
    assert!(ok, "stderr: {}", String::from_utf8_lossy(&stderr));

    let json: Value = serde_json::from_slice(&stdout).expect("json");
    assert_eq!(json["dimension"].as_str(), Some("project"));
    let entries = json["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    // Alpha has 10x the tokens of beta, so it must rank first.
    assert_eq!(entries[0]["name"].as_str(), Some("alpha"));
    assert_eq!(entries[1]["name"].as_str(), Some("beta"));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn top_limit_zero_exits_with_error() {
    let root = unique_temp_dir("top-limit-zero");
    let claude_file = root.join(".claude/projects/myproject/session.jsonl");
    write_file(
        &claude_file,
        r#"{"timestamp":"2026-02-06T10:00:00Z","message":{"id":"x1","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":5,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
"#,
    );

    let (ok, _stdout, stderr) = run_ccstats(&["top", "--limit", "0", "-O"], &[("HOME", &root)]);
    assert!(!ok, "limit=0 must fail");
    let err = String::from_utf8_lossy(&stderr);
    assert!(
        err.contains("--limit"),
        "error should mention --limit: {err}"
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn since_after_until_exits_with_error() {
    let root = unique_temp_dir("date-range");
    let claude_file = root.join(".claude/projects/myproject/session.jsonl");
    write_file(
        &claude_file,
        r#"{"timestamp":"2026-02-06T12:00:00Z","message":{"id":"msg_1","model":"claude-3-5-sonnet-20241022","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}
"#,
    );

    let (ok, _stdout, stderr) = run_ccstats(
        &[
            "daily",
            "-O",
            "--since",
            "2026-03-01",
            "--until",
            "2026-01-01",
        ],
        &[("HOME", &root)],
    );
    assert!(!ok, "should fail when --since is after --until");
    let err = String::from_utf8_lossy(&stderr);
    assert!(
        err.contains("--since") && err.contains("--until"),
        "error should mention both flags: {err}"
    );

    let _ = fs::remove_dir_all(root);
}
