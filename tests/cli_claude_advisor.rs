mod common;
use common::{run_ccstats, unique_temp_dir, write_file};
use serde_json::{Value, json};
use std::path::Path;

fn response(iterations: Value) -> Value {
    json!({"type":"assistant","sessionId":"s","requestId":"r1",
        "timestamp":"2026-05-22T12:00:00Z",
        "message":{"id":"msg","model":"claude-sonnet-4-6","stop_reason":"end_turn",
            "usage":{"input_tokens":2,"output_tokens":491,"cache_read_input_tokens":226584,
                "cache_creation_input_tokens":7853,"iterations":iterations}}})
}

fn advisor() -> Value {
    json!({"type":"advisor_message","model":"claude-opus-4-7","input_tokens":159419,"output_tokens":7805})
}

fn reports(home: &Path, command: &str, gateway: &str) -> Value {
    let (ok, out, err) = run_ccstats(
        &[
            command,
            "--source",
            "claude",
            "-j",
            "-O",
            "--timezone",
            "UTC",
        ],
        &[
            ("HOME", home),
            ("XDG_CACHE_HOME", &home.join("cache")),
            ("CCSTATS_CLAUDE_GATEWAY_ID", Path::new(gateway)),
        ],
    );
    assert!(ok, "{}", String::from_utf8_lossy(&err));
    serde_json::from_slice(&out).unwrap()
}

fn report(home: &Path, command: &str, gateway: &str) -> Value {
    let result = reports(home, command, gateway);
    assert_eq!(result.as_array().unwrap().len(), 1);
    result[0].clone()
}

#[test]
fn price_only_the_winning_messages_advisor() {
    let home = unique_temp_dir("advisor");
    let final_row = response(json!([
        {"type":"message","model":null,"input_tokens":2,"output_tokens":491},
        advisor(), {"type":"other","input_tokens":999}
    ]));
    let mut earlier = response(json!([advisor(), advisor()]));
    earlier["message"]["stop_reason"] = Value::Null;
    let file = home.join(".claude/projects/foo/s.jsonl");
    write_file(&file, &format!("{earlier}\n{final_row}\n{final_row}\n"));
    for cmd in ["daily", "session", "monthly"] {
        let r = report(&home, cmd, "");
        assert_eq!(r["total_tokens"], 402154);
        assert_eq!(r["models"], json!(["opus-4-7", "sonnet-4-6"]));
        if cmd != "session" {
            assert_eq!(r["data_quality"]["valid_entries"], 1);
            assert_eq!(r["data_quality"]["dedup_skipped_entries"], 2);
        }
        assert!((r["cost"].as_f64().unwrap() - 1.09701495).abs() < 1e-9);
    }
    let endpoint = report(&home, "endpoints", "");
    assert_eq!(endpoint["calls"], 1);
    assert_eq!(endpoint["total_tokens"], 402154);
    write_file(&file, &format!("{earlier}\n{}\n", response(Value::Null)));
    assert_eq!(report(&home, "daily", "")["total_tokens"], 234930);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn preserve_multiple_same_model_consults_and_cache_buckets() {
    let home = unique_temp_dir("advisor-cache");
    let row = response(json!([
        {"type":"advisor_message","model":"claude-sonnet-4-6","input_tokens":7,"output_tokens":3,
         "cache_creation_input_tokens":41,"cache_creation":{"ephemeral_1h_input_tokens":40},"cache_read_input_tokens":131},
        {"type":"advisor_message","model":"claude-sonnet-4-6","input_tokens":7,"output_tokens":3},
        {"type":"advisor_message","model":"bad","input_tokens":-1},
        {"type":"advisor_message","model":"bad","input_tokens":999,"cache_creation_input_tokens":1,"cache_creation":{"ephemeral_1h_input_tokens":2}}
    ]));
    write_file(
        &home.join(".claude/projects/foo/s.jsonl"),
        &format!("{row}\n"),
    );
    let r = report(&home, "daily", "");
    assert_eq!(r["models"], json!(["sonnet-4-6"]));
    assert_eq!(r["total_tokens"], 235122);
    assert_eq!(r["cache_creation_tokens"], 7894);
    assert_eq!(r["cache_creation_1h_tokens"], 40);
    assert_eq!(r["cache_read_tokens"], 226715);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn reconcile_gateway_copies_before_allocating_usage() {
    let home = unique_temp_dir("advisor-gateway");
    let first = response(json!([advisor()]));
    let mut second = first.clone();
    second["requestId"] = json!("r2");
    let mut copy = first.clone();
    copy["requestId"] = Value::Null;
    for (i, row) in [first, second, copy].iter().enumerate() {
        write_file(
            &home.join(format!(".claude/projects/p{i}/s.jsonl")),
            &format!("{row}\n"),
        );
    }
    let r = report(&home, "daily", "msg");
    assert_eq!(r["total_tokens"], 804308);
    assert_eq!(r["data_quality"]["valid_entries"], 2);
    assert_eq!(r["data_quality"]["dedup_skipped_entries"], 1);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn missing_model_is_not_priced_as_the_executor() {
    let home = unique_temp_dir("advisor-unknown");
    let file = home.join(".claude/projects/foo/s.jsonl");
    write_file(&file, &format!("{}\n", response(Value::Null)));
    let primary = report(&home, "daily", "");
    let mut unnamed = advisor();
    unnamed["model"] = Value::Null;
    let row = response(json!([unnamed]));
    write_file(&file, &format!("{row}\n"));
    let r = report(&home, "daily", "");
    assert_eq!(r["total_tokens"], 402154);
    assert_eq!(r["models"], json!(["sonnet-4-6", "unknown"]));
    assert_eq!(r["cost"], primary["cost"]);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn advisor_belongs_to_the_original_window_even_when_files_are_unsorted() {
    let home = unique_temp_dir("advisor-blocks");
    let early = response(json!([advisor()]));
    let mut late = response(Value::Null);
    late["timestamp"] = json!("2026-05-22T19:00:00Z");
    late["message"]["id"] = json!("later");
    late["requestId"] = json!("r2");
    write_file(
        &home.join(".claude/projects/foo/s.jsonl"),
        &format!("{late}\n{early}\n"),
    );
    let blocks = reports(&home, "blocks", "");
    let mut rows = blocks.as_array().unwrap().clone();
    rows.sort_by_key(|r| r["block_start"].as_str().unwrap().to_owned());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["total_tokens"], 402154);
    assert_eq!(rows[1]["total_tokens"], 234930);
    let session = report(&home, "session", "");
    assert_eq!(session["first_timestamp"], early["timestamp"]);
    assert_eq!(session["last_timestamp"], late["timestamp"]);
    std::fs::remove_dir_all(home).unwrap();
}
