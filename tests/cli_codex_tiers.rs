mod common;
use common::{run_ccstats, write_file};
use serde_json::{Value, json};
use std::path::Path;

const ID: &str = "33333333-0000-4000-8000-000000000000";
const T: &str = "2026-01-05T10:00:00Z";

fn meta() -> String {
    format!(
        "{}\n",
        json!({"timestamp":T,"type":"session_meta","payload":{"id":ID,"timestamp":T,"source":"cli"}})
    )
}

fn settings(tier: &str) -> String {
    format!(
        "{}\n",
        json!({"timestamp":T,"type":"event_msg","payload":{
            "type":"thread_settings_applied","thread_settings":{"service_tier":tier}
        }})
    )
}

fn usage(total: i64, last: i64) -> String {
    let counts = |n: i64| {
        json!({"input_tokens":n*100,"cached_input_tokens":n*20,
        "output_tokens":n*10,"reasoning_output_tokens":n*3,"total_tokens":n*110})
    };
    format!(
        "{}\n",
        json!({"timestamp":T,"type":"event_msg","payload":{
            "type":"token_count","model":"gpt-5","info":{
                "total_token_usage":counts(total),"last_token_usage":counts(last)
            }
        }})
    )
}

fn report(home: &Path, name: &str, cache: bool) -> Value {
    let mut args = vec![
        "codex",
        name,
        "--offline",
        "--json",
        "--breakdown",
        "--timezone",
        "UTC",
    ];
    if name == "session" {
        args.push("--details");
    }
    if !cache {
        args.push("--no-cache");
    }
    let (ok, stdout, stderr) = run_ccstats(
        &args,
        &[
            ("HOME", home),
            ("CODEX_HOME", home),
            ("XDG_CACHE_HOME", &home.join("cache")),
            ("XDG_DATA_HOME", &home.join("data")),
            ("XDG_CONFIG_HOME", &home.join("config")),
        ],
    );
    assert!(ok, "{}", String::from_utf8_lossy(&stderr));
    let result: Value = serde_json::from_slice(&stdout).unwrap();
    if name == "session" {
        assert_eq!(result["parse_errors"], 0);
        result["sessions"][0]["breakdown"][0].clone()
    } else {
        assert_eq!(result[0]["data_quality"]["parse_errors"], 0);
        result[0]["breakdown"][0].clone()
    }
}

fn check(model: &Value, expected: &[(&str, i64, i64)]) {
    let rows = model["tier_breakdowns"]
        .as_array()
        .expect("Codex tier buckets");
    assert_eq!(rows.len(), expected.len(), "{model}");
    for &(tier, n, requests) in expected {
        let row = rows.iter().find(|row| row["service_tier"] == tier).unwrap();
        assert_eq!(row["requests"], requests);
        assert_eq!(row["input_tokens"], 80 * n);
        assert_eq!(row["cache_read_tokens"], 20 * n);
        assert_eq!(row["output_tokens"], 7 * n);
        assert_eq!(row["reasoning_tokens"], 3 * n);
        assert_eq!(row["total_tokens"], 110 * n);
        assert!(row.get("cost").is_none());
    }
    assert_eq!(
        model["input_tokens"],
        80 * expected.iter().map(|x| x.1).sum::<i64>()
    );
}

#[test]
fn split_recorded_tiers_after_archive_dedup_in_all_model_reports() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    write_file(&home.join("config.toml"), "service_tier = \"priority\"\n");
    let name = format!("rollout-2026-01-05T10-00-00-{ID}.jsonl");
    let log = meta()
        + &usage(1, 1)
        + &settings("default")
        + &usage(3, 2)
        + &settings("priority")
        + &usage(7, 4)
        + &usage(8, 1)
        + &settings("flex")
        + &usage(9, 1)
        + &settings("ultrafast")
        + &usage(11, 2)
        + &settings("unsupported")
        + &usage(12, 1);
    write_file(&home.join("sessions/2026/01/05").join(&name), &log);
    write_file(&home.join("archived_sessions").join(&name), &log);
    for name in ["daily", "weekly", "monthly", "session"] {
        for cache in [true, true, false] {
            check(
                &report(home, name, cache),
                &[
                    ("unknown", 2, 2),
                    ("default", 2, 1),
                    ("priority", 5, 2),
                    ("flex", 1, 1),
                    ("ultrafast", 2, 1),
                ],
            );
        }
    }
}

#[test]
fn merge_only_existing_source_wide_duplicates_and_keep_conflicts_unknown() {
    // Divergent files keep their first (file-scoped) record each; only
    // the second cumulative event has a common source-wide identity.
    for (a, b, expected) in [
        ("", "priority", "priority"),
        ("priority", "", "priority"),
        ("priority", "default", "unknown"),
        ("default", "priority", "unknown"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        for (path, tier) in [("sessions/a.jsonl", a), ("archived_sessions/b.jsonl", b)] {
            let mut log = meta() + &usage(1, 1);
            if !tier.is_empty() {
                log.push_str(&settings(tier));
            }
            write_file(&home.join(path), &(log + &usage(3, 2)));
        }
        let model = report(home, "daily", false);
        if expected == "unknown" {
            check(&model, &[("unknown", 4, 3)]);
        } else {
            check(&model, &[("unknown", 2, 2), (expected, 2, 1)]);
        }
    }
}
