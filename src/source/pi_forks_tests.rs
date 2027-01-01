use super::*;

use tempfile::tempdir;

#[test]
fn gjc_child_patch_does_not_replace_inherited_project() {
    let temp = tempdir().unwrap();
    let parent = temp.path().join("session.jsonl");
    let child = temp.path().join("session/child.jsonl");
    fs::create_dir_all(child.parent().unwrap()).unwrap();
    fs::write(
        parent,
        concat!(
            r#"{"type":"session","version":5,"id":"parent","cwd":"/project"}"#,
            "\n"
        ),
    )
    .unwrap();
    fs::write(
        &child,
        concat!(
            r#"{"type":"session","version":5,"id":"child","cwd":"/worktree"}"#,
            "\n",
            r#"{"type":"header_patch","patch":{"cwd":"/patched-worktree"}}"#,
            "\n",
            r#"{"type":"message","id":"call","timestamp":"2026-08-31T03:00:00Z","message":{"role":"assistant","provider":"openai","model":"gpt-5","timestamp":1788145200000,"usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.01}}}}"#,
            "\n"
        ),
    )
    .unwrap();

    let parsed = parse_file(&child, Timezone::UTC, false, ForkProfile::gjc());

    assert_eq!(parsed.errors, 0);
    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(parsed.entries[0].project_path, "/project");
}

#[test]
fn gjc_partial_child_subtracts_only_emitted_usage_from_parent_rollup() {
    let temp = tempdir().unwrap();
    let parent = temp.path().join("session.jsonl");
    let child = temp.path().join("session/child.jsonl");
    fs::create_dir_all(child.parent().unwrap()).unwrap();
    fs::write(
        &parent,
        concat!(
            r#"{"type":"session","version":5,"id":"parent","cwd":"/project"}"#,
            "\n",
            r#"{"type":"message","id":"task","timestamp":"2026-08-31T03:00:00Z","message":{"role":"toolResult","toolName":"task","timestamp":1788145200000,"details":{"usage":{"input":100,"output":10,"cacheRead":0,"cacheWrite":0,"cost":{"total":1.0}},"results":[{"id":"child","usage":{"input":80,"output":8,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.8}}}]}}}"#,
            "\n"
        ),
    )
    .unwrap();
    fs::write(
        &child,
        concat!(
            r#"{"type":"session","version":5,"id":"child","cwd":"/worktree"}"#,
            "\n",
            r#"{"type":"message","id":"call","timestamp":"2026-08-31T03:00:01Z","message":{"role":"assistant","provider":"openai","model":"gpt-5","timestamp":1788145201000,"usage":{"input":20,"output":2,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.2}}}}"#,
            "\n",
            "{malformed}\n"
        ),
    )
    .unwrap();

    let parent_output = parse_file(&parent, Timezone::UTC, false, ForkProfile::gjc());
    let child_output = parse_file(&child, Timezone::UTC, false, ForkProfile::gjc());

    assert_eq!(child_output.errors, 1);
    assert_eq!(child_output.entries.len(), 1);
    assert_eq!(parent_output.errors, 0);
    assert_eq!(parent_output.entries.len(), 1);
    assert_eq!(parent_output.entries[0].input_tokens, 80);
    assert_eq!(parent_output.entries[0].output_tokens, 8);
    assert_eq!(parent_output.entries[0].recorded_cost_usd, Some(0.8));
    assert_eq!(
        parent_output.entries[0].input_tokens + child_output.entries[0].input_tokens,
        100
    );
    assert_eq!(
        parent_output.entries[0].output_tokens + child_output.entries[0].output_tokens,
        10
    );
    let total_cost = parent_output.entries[0].recorded_cost_usd.unwrap()
        + child_output.entries[0].recorded_cost_usd.unwrap();
    assert!((total_cost - 1.0).abs() < f64::EPSILON);
}

const JOURNAL: &str = r#"{"type":"model_usage","id":"m1","timestamp":"2026-08-31T00:00:00Z","purpose":"commit:message","role":"smol","api":"test","provider":"test","model":"small","stopReason":"stop","usage":{"input":100,"output":10,"cacheRead":5,"cacheWrite":3,"reasoningTokens":4,"cttl":{"ephemeral1h":2},"orchestration":{"input":2},"cost":{"total":0.25}}}"#;

fn journal_output(profile: ForkProfile, records: &str) -> ParseOutput {
    let temp = tempdir().unwrap();
    let path = temp.path().join("session.jsonl");
    let header = serde_json::json!({"type":"session","version":profile.session_version,"id":"test","cwd":"/work"});
    fs::write(&path, format!("{header}\n{records}\n")).unwrap();
    parse_file(&path, Timezone::UTC, false, profile)
}

#[test]
fn omp_journal_uses_top_level_time_and_normalized_usage() {
    let parsed = journal_output(ForkProfile::omp(), JOURNAL);
    assert_eq!(parsed.errors, 0);
    assert_eq!(parsed.entries.len(), 1);
    let row = &parsed.entries[0];
    assert_eq!(row.date_str, "2026-08-31");
    assert_eq!(row.model, "small");
    assert_eq!(row.call_count, 1);
    assert_eq!(
        (row.input_tokens, row.output_tokens, row.reasoning_tokens),
        (102, 6, 4)
    );
    assert_eq!(
        (row.cache_read, row.cache_creation, row.cache_creation_1h),
        (5, 3, 2)
    );
    assert_eq!(row.recorded_cost_usd, Some(0.25));
    assert_ne!(OmpSource.cache_partition(), "default");
}

#[test]
fn omp_journal_rejects_bad_usage_without_losing_the_next_call() {
    let bad = JOURNAL.replace("100", "-1");
    let parsed = journal_output(
        ForkProfile::omp(),
        &format!("{bad}\n{{\"type\":\"model_usage\"}}\n{JOURNAL}"),
    );
    assert_eq!(parsed.errors, 2);
    assert_eq!(parsed.entries.len(), 1);
}

#[test]
fn journal_is_opaque_to_other_descendants() {
    for profile in [ForkProfile::prime(), ForkProfile::gjc()] {
        let parsed = journal_output(profile, &format!("{JOURNAL}\n{{\"type\":\"model_usage\"}}"));
        assert_eq!(parsed.errors, 0);
        assert!(parsed.entries.is_empty());
    }
}

#[test]
fn omp_journal_tan_replay_preserves_the_priced_call_in_either_order() {
    let copy = JOURNAL.replace("0.25", "0");
    for records in [format!("{JOURNAL}\n{copy}"), format!("{copy}\n{JOURNAL}")] {
        let parsed = journal_output(ForkProfile::omp(), &records);
        assert_eq!(parsed.errors, 0);
        let mut calls = crate::core::DedupAccumulator::new();
        calls.extend(parsed.entries);
        let (rows, skipped) = calls.finalize();
        assert_eq!((rows.len(), skipped), (1, 1));
        assert_eq!(rows[0].recorded_cost_usd, Some(0.25));
    }
}
