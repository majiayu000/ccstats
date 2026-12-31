mod common;

use common::run_ccstats;
use serde_json::{Value, json};
use std::path::Path;

const PARENT: &str = "10000000-0000-4000-8000-000000000001";
const CHILD: &str = "20000000-0000-4000-8000-000000000002";
const START: i64 = 1_780_905_600; // 2026-06-08 08:00:00 UTC

fn stamp(sec: i64) -> String {
    format!("2026-06-08T08:00:{sec:02}Z")
}

fn meta(id: &str, sec: i64) -> Value {
    json!({"payload":{"cwd":"/synthetic","id":id,"source":"cli","timestamp":stamp(sec)},
           "timestamp":stamp(sec),"type":"session_meta"})
}

fn turn(written: i64, started: i64, last: i64, total: i64) -> [Value; 2] {
    let usage = |n: i64| {
        json!({"input_tokens":n,"cached_input_tokens":0,"output_tokens":0,
                                "reasoning_output_tokens":0,"total_tokens":n})
    };
    [
        json!({"payload":{"type":"task_started","turn_id":format!("t{started}"),
                          "started_at":START + started},"timestamp":stamp(written),"type":"event_msg"}),
        json!({"payload":{"type":"token_count","model":"gpt-5","info":{
            "last_token_usage":usage(last),"total_token_usage":usage(total)}},
            "timestamp":stamp(written),"type":"event_msg"}),
    ]
}

fn original(id: &str) -> Vec<Value> {
    let mut rows = vec![meta(id, 0)];
    rows.extend(turn(2, 2, 13, 13));
    rows.extend(turn(4, 4, 17, 30));
    rows
}

fn marker() -> Value {
    let mut child = meta(CHILD, 10);
    child["payload"]["forked_from_id"] = json!(PARENT);
    child
}

fn fork(total: i64) -> Vec<Value> {
    let mut rows = vec![marker(), meta(PARENT, 0)];
    // Replay spans multiple seconds. Real work begins in the same second
    // as the final replayed record; the outer timestamp cannot separate them.
    rows.extend(turn(11, 2, 13, 13));
    rows.extend(turn(16, 4, 17, 30));
    rows.extend(turn(16, 16, 7, total));
    rows
}

fn write(root: &Path, rows: Vec<Value>, compressed: bool) {
    let dir = root.join("codex/sessions/2026/06/08");
    std::fs::create_dir_all(&dir).unwrap();
    let id = rows[0]["payload"]["id"].as_str().unwrap();
    let sec = &rows[0]["timestamp"].as_str().unwrap()[17..19];
    let path = dir.join(format!("rollout-2026-06-08T08-00-{sec}-{id}.jsonl"));
    let text: String = rows.into_iter().map(|row| format!("{row}\n")).collect();
    if compressed {
        let bytes = zstd::stream::encode_all(text.as_bytes(), 1).unwrap();
        std::fs::write(path.with_extension("jsonl.zst"), bytes).unwrap();
    } else {
        std::fs::write(path, text).unwrap();
    }
}

fn check(root: &Path, expected: &[(&str, i64)]) {
    for mode in ["default", "warm", "uncached"] {
        for report in ["session", "daily"] {
            let mut args = vec![
                "codex",
                report,
                "-j",
                "-O",
                "--no-cost",
                "--timezone",
                "UTC",
                "--since",
                "2026-06-08",
                "--until",
                "2026-06-08",
            ];
            if mode == "uncached" {
                args.push("--no-cache");
            }
            let (ok, out, err) = run_ccstats(
                &args,
                &[
                    ("HOME", root),
                    ("CODEX_HOME", &root.join("codex")),
                    ("XDG_CONFIG_HOME", &root.join("config")),
                    ("XDG_DATA_HOME", &root.join("data")),
                    ("XDG_CACHE_HOME", &root.join("cache")),
                ],
            );
            assert!(ok, "{mode} {report}: {}", String::from_utf8_lossy(&err));
            let rows: Vec<Value> = serde_json::from_slice(&out).unwrap();
            let tokens = |row: &Value| row["total_tokens"].as_i64().unwrap();
            if report == "session" {
                let mut actual: Vec<_> = rows
                    .iter()
                    .map(|r| (r["session_id"].as_str().unwrap(), tokens(r)))
                    .collect();
                actual.sort_unstable();
                assert_eq!(actual, expected, "{mode} {report}");
            } else {
                assert_eq!(
                    rows.iter().map(tokens).sum::<i64>(),
                    expected.iter().map(|e| e.1).sum::<i64>(),
                    "{mode} {report}"
                );
            }
        }
    }
}

#[test]
fn fork_counts_only_new_usage_with_or_without_parent_file() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), fork(37), false);
    check(tmp.path(), &[(CHILD, 7)]);
    write(tmp.path(), original(PARENT), false);
    check(tmp.path(), &[(PARENT, 30), (CHILD, 7)]);
}

#[test]
fn compressed_fork_keeps_first_real_turn_after_counter_reset() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), fork(7), true);
    check(tmp.path(), &[(CHILD, 7)]);
}

#[test]
fn identical_turns_in_independent_sessions_are_both_counted() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), original(PARENT), false);
    write(tmp.path(), original(CHILD), true);
    check(tmp.path(), &[(PARENT, 30), (CHILD, 30)]);
}

#[test]
fn inherited_total_is_the_baseline_for_a_cumulative_only_turn() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rows = fork(37);
    rows.last_mut().unwrap()["payload"]["info"]
        .as_object_mut()
        .unwrap()
        .remove("last_token_usage");
    write(tmp.path(), rows, false);
    check(tmp.path(), &[(CHILD, 7)]);
}

#[test]
fn fork_marker_alone_is_not_evidence_of_replay() {
    let tmp = tempfile::tempdir().unwrap();
    let mut child = marker();
    // started_at has second precision even if the fork timestamp does not.
    child["timestamp"] = json!("2026-06-08T08:00:10.762Z");
    child["payload"]["timestamp"] = child["timestamp"].clone();
    let mut rows = vec![child];
    rows.extend(turn(10, 10, 7, 7));
    write(tmp.path(), rows, false);
    check(tmp.path(), &[(CHILD, 7)]);
}

#[test]
fn copied_metadata_without_task_start_cannot_discard_usage() {
    let tmp = tempfile::tempdir().unwrap();
    let [_, count] = turn(11, 11, 7, 7);
    write(tmp.path(), vec![marker(), meta(PARENT, 0), count], false);
    check(tmp.path(), &[(CHILD, 7)]);
}
