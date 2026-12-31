mod common;
use common::{run_ccstats, unique_temp_dir, write_file};
use serde_json::{Value, json};
use std::path::Path;

fn row(session: &str, minute: u8, tokens: u32, request: Option<&str>) -> Value {
    json!({"type":"assistant","sessionId":session,"requestId":request,
        "timestamp":format!("2026-02-06T10:{minute:02}:00Z"),
        "message":{"id":"ocgo","model":"claude-3-5-sonnet-20241022",
        "usage":{"input_tokens":tokens-5,"output_tokens":5},"stop_reason":"end_turn"}})
}

fn check(rows: &[Value], expected: i64, kept: i64) {
    let home = unique_temp_dir("claude-gateway");
    for (i, row) in rows.iter().enumerate() {
        write_file(
            &home.join(format!(".claude/projects/p{i}/{i}.jsonl")),
            &format!("{row}\n"),
        );
    }
    let default = rows
        .iter()
        .rev()
        .filter(|r| r["message"]["stop_reason"].is_string())
        .max_by_key(|r| r["timestamp"].as_str())
        .unwrap()["message"]["usage"]["input_tokens"]
        .as_i64()
        .unwrap()
        + 5;
    for (period, id, total, count) in [
        ("daily", "", default, 1),
        ("daily", "ocgo", expected, kept),
        ("monthly", "ocgo", expected, kept),
        ("daily", "other", default, 1),
        ("daily", "", default, 1),
    ] {
        let (ok, out, err) = run_ccstats(
            &[
                "--source",
                "claude",
                period,
                "-j",
                "-O",
                "--no-cost",
                "--timezone",
                "UTC",
                "--since",
                "20260206",
                "--until",
                "20260206",
            ],
            &[
                ("HOME", &home),
                ("XDG_CACHE_HOME", &home.join("cache")),
                ("CCSTATS_CLAUDE_GATEWAY_ID", Path::new(id)),
            ],
        );
        assert!(ok, "{}", String::from_utf8_lossy(&err));
        let report: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(report[0]["total_tokens"], total, "{period} {id}");
        assert_eq!(
            report[0]["data_quality"]["dedup_skipped_entries"],
            rows.len() as i64 - count
        );
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn gateway_uses_explicit_sessions_without_counting_copies_or_streams() {
    let a = row("a", 1, 100, None);
    let b = row("b", 2, 200, None);
    let mut stream = row("a", 0, 20, None);
    stream["message"]["stop_reason"] = Value::Null;
    check(
        &[stream, a.clone(), a, b, row("copy", 1, 100, None)],
        300,
        2,
    );
    check(&[row("a", 1, 100, None), row("b", 2, 100, None)], 200, 2);
    check(
        &[
            row("a", 1, 100, None),
            row("b", 2, 200, None),
            row("", 3, 200, None),
        ],
        300,
        2,
    );
    check(&[row("a", 1, 100, None), row("a", 2, 200, None)], 300, 2);
    check(&[row("", 1, 100, None), row("", 2, 200, None)], 200, 1);
    check(
        &[
            row("a", 1, 100, Some("r1")),
            row("b", 1, 100, None),
            row("b", 2, 200, None),
            row("c", 3, 300, None),
        ],
        600,
        3,
    );
}

#[test]
fn gateway_uses_request_identity_across_files() {
    check(
        &[
            row("a", 1, 100, Some("r1")),
            row("b", 2, 100, Some("r1")),
            row("b", 2, 100, Some("r2")),
        ],
        200,
        2,
    );
    let mut stream = row("a", 0, 20, Some("r1"));
    stream["message"]["stop_reason"] = Value::Null;
    check(&[stream, row("a", 1, 100, None)], 100, 1);
    check(
        &[row("a", 1, 100, Some("r1")), row("b", 2, 200, Some("r1"))],
        200,
        1,
    );
}
