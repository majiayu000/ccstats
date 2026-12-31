use super::*;

use tempfile::tempdir;

#[test]
fn reasoning_stays_inside_output_and_reported_cost_is_preserved() {
    let usage = PiUsage {
        input: 10,
        output: 7,
        cache_read: 3,
        cache_write: 2,
        cost: Some(PiCost { total: 0.125 }),
    };

    let entry = usage_entry(
        usage,
        PiUsageContext {
            source: "pi",
            entry_id: "entry-1",
            timestamp: "2026-08-31T03:00:00Z",
            session_id: "session-1",
            project_path: "/tmp/project",
            model: Some("gpt-5"),
            stop_reason: Some("stop".to_string()),
            timezone: Timezone::UTC,
        },
    )
    .unwrap()
    .unwrap();

    assert_eq!(entry.output_tokens, 7);
    assert_eq!(entry.reasoning_tokens, 0);
    assert_eq!(entry.recorded_cost_usd, Some(0.125));
}

#[test]
fn negative_usage_is_an_explicit_error() {
    let usage = PiUsage {
        input: -1,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        cost: None,
    };

    assert!(matches!(
        usage_entry(
            usage,
            PiUsageContext {
                source: "pi",
                entry_id: "entry-1",
                timestamp: "2026-08-31T03:00:00Z",
                session_id: "session-1",
                project_path: "/tmp/project",
                model: Some("gpt-5"),
                stop_reason: Some("stop".to_string()),
                timezone: Timezone::UTC,
            },
        ),
        Err("negative token count")
    ));
}

#[test]
fn empty_usage_entry_id_is_an_explicit_error() {
    let usage = PiUsage {
        input: 1,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        cost: None,
    };

    assert!(matches!(
        usage_entry(
            usage,
            PiUsageContext {
                source: "pi",
                entry_id: "",
                timestamp: "2026-08-31T03:00:00Z",
                session_id: "session-1",
                project_path: "/tmp/project",
                model: Some("gpt-5"),
                stop_reason: Some("stop".to_string()),
                timezone: Timezone::UTC,
            },
        ),
        Err("empty entry id")
    ));
}

#[test]
fn pi_usage_counts_side_calls_without_switching_the_parent_model() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("session.jsonl");
    fs::write(
        &path,
        r#"{"type":"session","version":3,"id":"session-1","cwd":"/tmp/project"}
{"type":"model_change","id":"a","timestamp":"2026-08-31T03:00:00Z","modelId":"main"}
{"type":"usage","id":"b","parentId":"a","timestamp":"2026-08-31T03:00:01Z","kind":"cache_warm","provider":"test","model":"side","usage":{"input":10,"output":2,"cacheRead":3,"cacheWrite":4,"totalTokens":19,"cost":{"total":0.125}}}
{"type":"usage","id":"c","parentId":"b","timestamp":"2026-08-31T03:00:02Z","kind":"advisor","provider":"test","model":" ","usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.25}}}
{"type":"compaction","id":"d","parentId":"c","timestamp":"2026-08-31T03:00:03Z","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0}}
"#,
    )
    .unwrap();

    let parsed = PiSource::new().parse_file(&path, Timezone::UTC, false);
    assert_eq!(parsed.errors, 0);
    assert_eq!(parsed.entries.len(), 3);
    let warm = &parsed.entries[0];
    assert_eq!(warm.model, "side");
    assert_eq!(warm.message_id, Some(source_wide_message_id("pi", "b")));
    assert_eq!((warm.input_tokens, warm.output_tokens), (10, 2));
    assert_eq!((warm.cache_read, warm.cache_creation), (3, 4));
    assert_eq!(warm.recorded_cost_usd, Some(0.125));
    assert!(warm.response.is_none());
    assert_eq!(parsed.entries[1].model, UNKNOWN);
    assert_eq!(parsed.entries[1].recorded_cost_usd, Some(0.25));
    assert_eq!(parsed.entries[2].model, "main");

    for profile in [PiProfile::senpi(), PiProfile::kimchi()] {
        let other = parse_pi_file(&path, Timezone::UTC, false, profile);
        assert_eq!(other.errors, 0);
        assert_eq!(other.entries.len(), 1);
        assert_eq!(other.entries[0].model, "main");
    }
}

#[test]
fn pi_usage_reports_invalid_records_and_ignores_unrelated_types() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("session.jsonl");
    fs::write(
        &path,
        r#"{"type":"session","version":3,"id":"session-1","cwd":"/tmp/project"}
{"type":"usage","id":"a","timestamp":"2026-08-31T03:00:00Z","model":"side","usage":{"input":-1,"output":2,"cacheRead":0,"cacheWrite":0}}
{"type":"usage","id":"b","timestamp":"2026-08-31T03:00:01Z","model":"side"}
{"type":"custom","id":"c","timestamp":"2026-08-31T03:00:02Z","model":{"id":"custom"},"usage":{"input":1,"output":2,"cacheRead":0,"cacheWrite":0}}
"#,
    )
    .unwrap();
    let parsed = PiSource::new().parse_file(&path, Timezone::UTC, false);
    assert_eq!(parsed.errors, 2);
    assert!(parsed.entries.is_empty());
}

#[test]
fn summary_model_follows_its_parent_lineage() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("session.jsonl");
    fs::write(
        &path,
        r#"{"type":"session","version":3,"id":"session-1","timestamp":"2026-08-31T03:00:00Z","cwd":"/tmp/project"}
{"type":"model_change","id":"model-a","parentId":null,"timestamp":"2026-08-31T03:00:01Z","provider":"a","modelId":"model-a"}
{"type":"message","id":"assistant-a","parentId":"model-a","timestamp":"2026-08-31T03:00:02Z","message":{"role":"assistant","provider":"a","model":"model-a","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0}}}
{"type":"model_change","id":"model-b","parentId":"assistant-a","timestamp":"2026-08-31T03:00:03Z","provider":"b","modelId":"model-b"}
{"type":"message","id":"assistant-b","parentId":"model-b","timestamp":"2026-08-31T03:00:04Z","message":{"role":"assistant","provider":"b","model":"model-b","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0}}}
{"type":"branch_summary","id":"summary-a","parentId":"assistant-a","timestamp":"2026-08-31T03:00:05Z","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0}}
"#,
    )
    .unwrap();

    let parsed = parse_pi_file(&path, Timezone::UTC, false, PiProfile::pi());

    assert_eq!(parsed.errors, 0);
    let summary = parsed
        .entries
        .iter()
        .find(|entry| entry.stop_reason.as_deref() == Some("branch_summary"))
        .unwrap();
    assert_eq!(summary.model, "model-a");
}

#[test]
fn assistant_responses_run_from_stream_start_to_append() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("session.jsonl");
    // 2026-08-31T03:00:00Z is 1788145200000 ms.
    fs::write(
        &path,
        r#"{"type":"session","version":3,"id":"session-1","timestamp":"2026-08-31T03:00:00Z","cwd":"/tmp/project"}
{"type":"message","id":"assistant-a","parentId":null,"timestamp":"2026-08-31T03:00:04.000Z","message":{"role":"assistant","model":"m","timestamp":1788145200000,"usage":{"input":1,"output":200,"cacheRead":0,"cacheWrite":0},"stopReason":"toolUse"}}
{"type":"message","id":"assistant-b","parentId":"assistant-a","timestamp":"2026-08-31T03:00:05.000Z","message":{"role":"assistant","model":"m","usage":{"input":1,"output":50,"cacheRead":0,"cacheWrite":0},"stopReason":"stop"}}
{"type":"compaction","id":"summary-a","parentId":"assistant-b","timestamp":"2026-08-31T03:00:06Z","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0}}
"#,
    )
    .unwrap();

    let parsed = parse_pi_file(&path, Timezone::UTC, false, PiProfile::pi());

    assert_eq!(parsed.errors, 0);
    let timings = parsed
        .entries
        .iter()
        .map(|entry| entry.response)
        .collect::<Vec<_>>();
    assert_eq!(
        timings,
        [
            Some(ResponseTiming {
                output_tokens: 200,
                duration_ms: Some(4_000)
            }),
            // Without the stream-start stamp the response cannot be timed.
            Some(ResponseTiming {
                output_tokens: 50,
                duration_ms: None
            }),
            // Compaction summaries are not model responses of the session.
            None,
        ]
    );
}
