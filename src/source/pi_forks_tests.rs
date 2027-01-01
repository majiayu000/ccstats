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

const OMP_HEADER: &str = r#"{"type":"session","version":3,"id":"parent","cwd":"/project"}"#;
const OMP_CALL: &str = r#"{"type":"message","id":"one","timestamp":"2026-08-31T03:00:00Z","message":{"role":"assistant","provider":"test","model":"demo","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0}}}"#;

fn title_slot(source: &str) -> String {
    let mut slot = serde_json::json!({
        "type":"title", "v":1, "title":"演示", "updatedAt":"2026-08-31T03:00:00Z", "pad":""
    });
    if !source.is_empty() {
        slot["source"] = source.into();
    }
    slot["pad"] = " ".repeat(255 - slot.to_string().len()).into();
    format!("{slot}\n")
}

#[test]
fn omp_title_keeps_usage_and_session_identity() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("session.jsonl");
    for prefix in [
        "\n".into(),
        title_slot(""),
        title_slot("user"),
        title_slot("auto"),
    ] {
        fs::write(&file, format!("{prefix}{OMP_HEADER}\n{OMP_CALL}\n")).unwrap();
        let parsed = parse_file(&file, Timezone::UTC, false, ForkProfile::omp());
        assert_eq!(parsed.errors, 0);
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].session_key, "omp::parent");
        assert_eq!(parsed.entries[0].project_path, "/project");
    }
}

#[test]
fn omp_title_is_not_a_generic_preamble() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("session.jsonl");
    let slot = title_slot("auto");
    for prefix in [
        format!("{slot}{slot}"),
        format!("{slot}\n"),
        format!("\n{slot}"),
        slot.replace("\"v\":1", "\"v\":2"),
        title_slot("unknown"),
        slot.replace("updatedAt", "bad_field"),
        slot.replace("pad", "xyz"),
        slot.replace("\"auto\"", "  null"),
        slot.replace("演示", "demo"),
        slot.replace("\"演示\"", "12345678"),
        slot.replace('{', "!"),
        slot.replace("    ", "x   "),
    ] {
        fs::write(&file, format!("{prefix}{OMP_HEADER}\n{OMP_CALL}\n")).unwrap();
        let parsed = parse_file(&file, Timezone::UTC, false, ForkProfile::omp());
        assert_eq!(parsed.errors, 1, "{prefix}");
        assert!(parsed.entries.is_empty());
    }
    for (profile, version) in [
        (ForkProfile::gjc(), 5),
        (ForkProfile::prime(), 3),
        (ForkProfile::omp(), 2),
    ] {
        let header = OMP_HEADER.replace(":3", &format!(":{version}"));
        fs::write(&file, format!("{slot}{header}\n{OMP_CALL}")).unwrap();
        assert_eq!(parse_file(&file, Timezone::UTC, false, profile).errors, 1);
    }
    fs::write(&file, slot).unwrap();
    assert_eq!(
        parse_file(&file, Timezone::UTC, false, ForkProfile::omp()).errors,
        1
    );
}

#[test]
fn omp_titled_fork_resolves_task_in_another_project_by_parent_id() {
    let temp = tempdir().unwrap();
    let parent = temp.path().join("a/record.jsonl");
    let task = temp.path().join("a/record/child.jsonl");
    let fork = temp.path().join("b/fork.jsonl");
    fs::create_dir_all(task.parent().unwrap()).unwrap();
    fs::create_dir_all(fork.parent().unwrap()).unwrap();
    let slot = title_slot("");
    let fork_header =
        r#"{"type":"session","version":3,"id":"fork","cwd":"/other","parentSession":"parent"}"#;
    let rollup = r#"{"type":"message","id":"task","timestamp":"2026-08-31T03:00:00Z","message":{"role":"toolResult","toolName":"task","details":{"results":[{"id":"child","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0}}]}}}"#;
    fs::write(&parent, format!("{slot}{OMP_HEADER}\n")).unwrap();
    let child_header = OMP_HEADER.replace("parent", "child");
    fs::write(&task, format!("{slot}{child_header}\n{OMP_CALL}")).unwrap();
    fs::write(&fork, format!("{slot}{fork_header}\n{rollup}")).unwrap();
    let parse = || parse_file(&fork, Timezone::UTC, false, ForkProfile::omp());
    assert_eq!(parse().errors, 0);
    assert!(parse().entries.is_empty());
    fs::write(parent, format!("{slot}{slot}{OMP_HEADER}\n")).unwrap();
    assert_eq!(parse().errors, 1);
}

#[test]
fn only_omp_revises_cached_transcripts() {
    assert_ne!(OmpSource.cache_partition(), "default");
    assert_eq!(PrimeSource.cache_partition(), "default");
    assert_eq!(GjcSource.cache_partition(), "default");
}
