use super::*;

#[test]
fn escaped_working_directories_preserve_session_and_model_metadata() {
    for cwd in [
        r"C:\Users\example\项目",
        r"\\server\share\project",
        "/work/project\"quoted\"",
        "/work/project",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.jsonl");
        let rows = [
            serde_json::json!({"type": "session_meta", "payload": {
                "id": "path-test-session", "source": "cli", "cwd": cwd
            }}),
            serde_json::json!({"type": "turn_context", "payload": {
                "model": "gpt-6-astra", "cwd": cwd
            }}),
            serde_json::json!({
                "timestamp": "2026-09-05T00:51:00Z", "type": "event_msg",
                "payload": {"type": "token_count", "info": {
                    "total_token_usage": {"input_tokens": 100, "output_tokens": 5}
                }}
            }),
        ];
        let lines = rows.map(|row| row.to_string()).join("\n");
        // Exercise escaped Unicode as well as backslashes and quotes.
        std::fs::write(&path, lines.replace("项目", r"\u9879\u76ee")).unwrap();

        for result in [
            parse_codex_file_for_quota(&path, Timezone::UTC),
            parse_codex_file_with_scope(&path, Timezone::UTC, false, CodexScope::Interactive),
        ] {
            assert_eq!(result.errors, 0, "cwd: {cwd}");
            assert_eq!(result.entries.len(), 1, "cwd: {cwd}");
            let entry = &result.entries[0];
            assert_eq!(entry.project_path, cwd);
            assert_eq!(entry.session_id, "path-test-session");
            assert_eq!(entry.model, "gpt-6-astra");
            assert_eq!(entry.to_stats().total_tokens(), 105);
        }
    }
}

fn parse_cache_write_usage(writes: i64) -> ParseOutput {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usage.jsonl");
    let usage = serde_json::json!({
        "input_tokens": 1000, "cached_input_tokens": 600,
        "cache_write_input_tokens": writes, "output_tokens": 50,
        "reasoning_output_tokens": 20, "total_tokens": 1050,
    });
    let event = serde_json::json!({
        "timestamp": "2026-09-05T00:51:00Z", "type": "event_msg",
        "payload": {"type": "token_count", "model": "gpt-6-astra",
            "info": {"total_token_usage": usage, "last_token_usage": usage}}
    });
    std::fs::write(&path, event.to_string()).unwrap();
    parse_codex_file_for_quota(&path, Timezone::UTC)
}

#[test]
fn cache_writes_are_separate_from_uncached_input() {
    let result = parse_cache_write_usage(300);
    assert_eq!(result.errors, 0);
    let entry = &result.entries[0];
    assert_eq!(entry.cache_creation, 300);
    assert_eq!(entry.input_tokens, 100);
    assert_eq!(entry.to_stats().total_tokens(), 1050);
}

#[test]
fn invalid_cache_write_buckets_fail_instead_of_underpricing() {
    for writes in [-1, 401] {
        let result = parse_cache_write_usage(writes);
        assert_eq!(result.errors, 1);
        assert!(result.entries.is_empty());
    }
}

#[test]
fn discovery_includes_active_and_archived_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let active_dir = temp.path().join("sessions/2026/08/31");
    let archived_dir = temp.path().join("archived_sessions");
    std::fs::create_dir_all(&active_dir).unwrap();
    std::fs::create_dir_all(&archived_dir).unwrap();
    let active = active_dir.join("active.jsonl");
    let archived = archived_dir.join("archived.jsonl");
    std::fs::write(&active, "").unwrap();
    std::fs::write(&archived, "").unwrap();

    let files = find_codex_files_in_root(temp.path());

    assert_eq!(files, vec![archived, active]);
}

fn native_rows(rows: &[serde_json::Value]) -> ParseOutput {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("native.jsonl");
    std::fs::write(
        &path,
        rows.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    parse_codex_file_for_quota(&path, Timezone::UTC)
}
fn native_count(total: i64, last: Option<i64>) -> serde_json::Value {
    let mut info =
        serde_json::json!({"total_token_usage":{"input_tokens":total,"output_tokens":0}});
    if let Some(last) = last {
        info["last_token_usage"] = serde_json::json!({"input_tokens":last});
    }
    serde_json::json!({"type":"event_msg","timestamp":"2026-09-05T00:51:00Z","payload":{"type":"token_count","info":info}})
}
#[test]
fn native_deltas_duplicate_vectors_and_resets_preserve_statistics() {
    let output = native_rows(&[
        native_count(100, None),
        native_count(100, None),
        native_count(20, None),
        native_count(30, None),
    ]);
    assert_eq!(output.errors, 0);
    assert_eq!(
        output
            .entries
            .iter()
            .map(|e| e.input_tokens)
            .collect::<Vec<_>>(),
        vec![100, 10]
    );
}

#[test]
fn reset_epochs_survive_final_dedup_even_when_timestamps_repeat() {
    for with_last_sample in [false, true] {
        let output = native_rows(&[
            native_count(100, None),
            native_count(120, None),
            native_count(20, with_last_sample.then_some(0)),
            native_count(100, None),
            native_count(120, None),
            native_count(120, None),
        ]);
        assert_eq!(output.errors, 0);
        let mut dedup = crate::core::DedupAccumulator::new();
        dedup.extend(output.entries);
        let (entries, skipped) = dedup.finalize();
        assert_eq!(entries.len(), 4);
        assert_eq!(skipped, 0);
        assert_eq!(
            entries.iter().map(|entry| entry.input_tokens).sum::<i64>(),
            220
        );
    }
}

#[test]
fn missing_model_keeps_recorded_tokens_without_inventing_a_model() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unknown.jsonl");
    std::fs::write(&path, native_count(100, None).to_string()).unwrap();
    let timezone = Timezone::UTC;
    for output in [
        parse_codex_file_with_scope(&path, timezone, false, CodexScope::All),
        parse_codex_file_for_quota(&path, timezone),
        parse_codex_file_with_diagnostics(&path, timezone, false, CodexScope::All),
    ] {
        assert_eq!(output.errors, 0);
        assert_eq!(output.entries.len(), 1);
        let entry = &output.entries[0];
        assert_eq!(entry.model, "unknown-model");
        assert_eq!(entry.input_tokens, 100);
        assert_eq!(entry.cost_kind, crate::core::CostKind::Real);
        assert_eq!(entry.recorded_cost_usd, None);
    }
}
#[test]
fn last_sample_wins_over_cumulative_difference() {
    let output = native_rows(&[native_count(100, None), native_count(200, Some(7))]);
    assert_eq!(output.entries[1].input_tokens, 7);
}
#[test]
fn response_only_files_are_supported_without_combining_ledgers() {
    let response = serde_json::json!({"type":"token_usage_record","timestamp":"2026-09-05T00:51:00Z",
        "payload":{"response_id":"r1","usage":{"input_tokens":9,"output_tokens":2}}});
    let output = native_rows(std::slice::from_ref(&response));
    assert_eq!(output.errors, 0);
    assert_eq!(output.entries[0].input_tokens, 9);
    let mixed = native_rows(&[native_count(100, None), response]);
    assert_eq!(mixed.entries.len(), 1);
    assert_eq!(mixed.entries[0].input_tokens, 100);
}
#[test]
fn native_model_fallbacks_and_cache_aliases() {
    for info in [
        serde_json::json!({"model":"chosen"}),
        serde_json::json!({"model":" ","model_name":"chosen"}),
        serde_json::json!({"metadata":{"model":"chosen"}}),
    ] {
        let mut row = native_count(100, None);
        for (key, value) in info.as_object().unwrap() {
            row["payload"]["info"][key] = value.clone();
        }
        row["payload"]["info"]["total_token_usage"]["cache_read_input_tokens"] =
            serde_json::json!(20);
        let output = native_rows(&[row]);
        assert_eq!(output.errors, 0);
        assert_eq!(output.entries[0].model, "chosen");
        assert_eq!(output.entries[0].cache_read, 20);
        assert_eq!(output.entries[0].input_tokens, 80);
    }
}
#[test]
fn ide_is_in_interactive_scope_and_subagent_object_wins() {
    for (source, scope, count) in [
        (serde_json::json!("vscode"), CodexScope::Interactive, 1),
        (
            serde_json::json!({"subagent":{}}),
            CodexScope::Interactive,
            0,
        ),
        (serde_json::json!({"subagent":{}}), CodexScope::Subagent, 1),
        (serde_json::json!("exec"), CodexScope::Exec, 1),
        (serde_json::json!("future"), CodexScope::Subagent, 0),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scope.jsonl");
        let meta = serde_json::json!({"type":"session_meta","payload":{"source":source,"originator":"Codex Desktop"}});
        std::fs::write(&path, format!("{}\n{}", meta, native_count(100, None))).unwrap();
        let output = parse_codex_file_with_scope(&path, Timezone::UTC, false, scope);
        assert_eq!(output.errors, 0);
        assert_eq!(output.entries.len(), count);
    }
}

fn rollout(rows: &[String]) -> ParseOutput {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rollout.jsonl");
    std::fs::write(&path, rows.join("\n") + "\n").unwrap();
    parse_codex_file_with_scope(&path, Timezone::UTC, false, CodexScope::All)
}

/// A rollout line in Codex's field order: `timestamp`, `type`, `payload`.
fn line(at: &str, kind: &str, payload: &serde_json::Value) -> String {
    format!(r#"{{"timestamp":"2026-11-01T00:{at}Z","type":"{kind}","payload":{payload}}}"#)
}

fn item(at: &str, kind: &str, mut payload: serde_json::Value) -> String {
    payload["type"] = kind.into();
    line(at, "response_item", &payload)
}

fn record(at: &str, kind: &str) -> String {
    line(at, kind, &serde_json::json!({}))
}

/// Usage of one response; `total` is the cumulative output so far.
fn token_count(at: &str, output: i64, total: i64) -> String {
    let payload = serde_json::json!({"type": "token_count", "info": {
        "total_token_usage": {"input_tokens": total * 10, "output_tokens": total},
        "last_token_usage": {"input_tokens": output * 10, "output_tokens": output}
    }});
    line(at, "event_msg", &payload)
}

#[test]
fn responses_run_from_their_trigger_to_their_last_generated_item() {
    let out = rollout(&[
        serde_json::json!({"type": "session_meta", "payload": {"id": "s", "cwd": "/w"}})
            .to_string(),
        serde_json::json!({"type": "turn_context", "payload": {"model": "gpt-6.1-sol"}})
            .to_string(),
        line(
            "00:00.000",
            "event_msg",
            &serde_json::json!({"type": "task_started"}),
        ),
        item(
            "00:01.000",
            "message",
            serde_json::json!({"role": "developer"}),
        ),
        item("00:02.000", "message", serde_json::json!({"role": "user"})),
        // 100 tokens from the prompt (2s) to the usage record (6s); the tool
        // output written before this response's token_count belongs to the next.
        item(
            "00:04.000",
            "message",
            serde_json::json!({"role": "assistant"}),
        ),
        item("00:05.000", "custom_tool_call", serde_json::json!({})),
        record("00:06.000", "token_usage_record"),
        item(
            "00:30.000",
            "custom_tool_call_output",
            serde_json::json!({}),
        ),
        token_count("00:30.001", 100, 100),
        // A repeated token_count adds no usage and does not consume timing.
        token_count("00:30.002", 100, 100),
        // 60 tokens from the tool output (30s) to the last item (33s).
        item("00:32.000", "reasoning", serde_json::json!({})),
        item("00:33.000", "function_call", serde_json::json!({})),
        token_count("00:33.001", 60, 160),
        // Generated items after a response without a new trigger have no start.
        item(
            "00:40.000",
            "message",
            serde_json::json!({"role": "assistant"}),
        ),
        token_count("00:40.001", 30, 190),
        // Usage without generated items (e.g. compaction) has no end.
        token_count("00:50.000", 20, 210),
        // An interrupted response that never reported usage is dropped.
        item("01:00.000", "message", serde_json::json!({"role": "user"})),
        item(
            "01:01.000",
            "message",
            serde_json::json!({"role": "assistant"}),
        ),
        item("01:10.000", "agent_message", serde_json::json!({})),
        item(
            "01:12.000",
            "message",
            serde_json::json!({"role": "assistant"}),
        ),
        token_count("01:12.001", 40, 250),
    ]);
    assert_eq!(out.errors, 0);
    let timings = out
        .entries
        .iter()
        .map(|entry| entry.response.map(|r| (r.output_tokens, r.duration_ms)))
        .collect::<Vec<_>>();
    assert_eq!(
        timings,
        [
            Some((100, Some(4_000))),
            Some((60, Some(3_000))),
            Some((30, None)),
            Some((20, None)),
            Some((40, Some(2_000))),
        ]
    );
}

#[test]
fn events_without_object_payloads_are_skipped_but_invalid_json_is_not() {
    let usage = r#"{"timestamp":"2026-08-21T09:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"output_tokens":5,"total_tokens":105},"last_token_usage":{"input_tokens":100,"output_tokens":5,"total_tokens":105}}}}"#;
    let later = usage.replace("09:00:00", "09:00:02").replace(
        "\"total_token_usage\":{\"input_tokens\":100,\"output_tokens\":5,\"total_tokens\":105}",
        "\"total_token_usage\":{\"input_tokens\":200,\"output_tokens\":10,\"total_tokens\":210}",
    );
    for (stray, errors) in [
        (r#""type": "event_msg", "payload": "error"}"#, 0),
        (r#""type": "event_msg", "payload": 1}"#, 0),
        (r#""type": "event_msg", "payload": null}"#, 0),
        (r#""type": "event_msg", "payload": ["a"]}"#, 0),
        (r#""type": "event_msg", "payload": "err"#, 1),
    ] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("session.jsonl");
        let stray = format!(r#"{{"timestamp": "2026-08-21T09:00:01Z", {stray}"#);
        std::fs::write(&path, format!("{usage}\n{stray}\n{later}\n")).unwrap();

        let output = parse_codex_file_for_quota(&path, Timezone::UTC);

        assert_eq!(output.errors, errors, "{stray}");
        assert_eq!(output.entries.len(), 2, "{stray}");
    }
}

#[test]
fn copied_parent_keeps_child_scope_and_only_discards_bounded_older_turns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fork.jsonl");
    let child = r#"{"timestamp":"2026-06-08T08:00:10.890Z","type":"session_meta","payload":{"id":"leaf","forked_from_id":"root","source":"cli","cwd":"/child"}}"#;
    let parent =
        r#"{"type":"session_meta","payload":{"id":"root","source":"exec","cwd":"/parent"}}"#;
    let usage = r#"{"timestamp":"2026-06-08T08:00:12Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":8}}}}"#;
    let later = usage.replace(":8}", ":11}");
    for (turn, expected) in [
        (
            r#"{"type":"turn_started","turn_id":"old","started_at":1780905609}"#,
            0,
        ),
        (r#"{"type":"task_started","started_at":1780905610}"#, 2),
        (r#"{"type":"task_started"}"#, 2),
        (r#"{"type":"task_started","started_at":0}"#, 2),
    ] {
        let start = format!(
            r#"{{"timestamp":"2026-06-08T08:00:11Z","type":"event_msg","payload":{turn}}}"#
        );
        let end = r#"{"timestamp":"2026-06-08T08:00:13Z","type":"event_msg","payload":{"type":"task_complete"}}"#;
        let user = end.replace("task_complete", "user_message");
        let matched = end.replace(r#""task_complete""#, r#""task_complete","turn_id":"old""#);
        let other = matched.replace("old", "other");
        let user_item = r#"{"timestamp":"2026-06-08T08:00:13Z","type":"response_item","payload":{"type":"message","role":"user","content":[]}}"#;
        let interrupted = format!("{user_item}\n{end}");
        for (marker, count) in [
            ("", 2),
            (end, expected),
            (&user, 2),
            (&matched, expected),
            (&other, 2),
            (&interrupted, 2),
        ] {
            let rows = [child, parent, &start, usage, &later, marker];
            std::fs::write(&path, rows.join("\n")).unwrap();
            let parse = |scope| parse_codex_file_with_scope(&path, Timezone::UTC, false, scope);
            let result = parse(CodexScope::Interactive);
            assert_eq!(result.errors, 0);
            assert_eq!(result.entries.len(), count, "{turn} {marker}");
            if let Some(entry) = result.entries.first() {
                assert_eq!(entry.session_id, "leaf");
                assert_eq!(entry.project_path, "/child");
                assert_eq!(entry.to_stats().total_tokens(), 8);
            }
            assert!(parse(CodexScope::Exec).entries.is_empty());
        }
    }
}

#[test]
fn nested_fork_uses_the_leaf_boundary_and_its_ancestors_cumulative_baseline() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested.jsonl");
    let timestamp = "2026-06-08T08:00:20Z";
    let meta = |id: &str, parent: Option<&str>| json!({"timestamp":timestamp,"type":"session_meta","payload":{"id":id,"forked_from_id":parent}});
    let start = |time: i64| json!({"timestamp":timestamp,"type":"event_msg","payload":{"type":"task_started","started_at":time}});
    let total = |tokens: i64| {
        json!({"timestamp":timestamp,"type":"event_msg","payload":{"type":"token_count",
            "info":{"total_token_usage":{"input_tokens":tokens}}}})
    };
    let rows = [
        meta("leaf", Some("child")),
        meta("child", Some("root")),
        meta("root", None),
        start(1_780_905_601),
        total(160),
        start(1_780_905_610),
        total(168),
        start(1_780_905_620),
        total(180),
    ];
    std::fs::write(&path, rows.map(|v| v.to_string()).join("\n")).unwrap();
    let parsed = parse_codex_file_for_quota(&path, Timezone::UTC);
    assert_eq!(parsed.errors, 0);
    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(parsed.entries[0].session_id, "leaf");
    assert_eq!(parsed.entries[0].to_stats().total_tokens(), 12);
}
