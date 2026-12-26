mod common;

use common::{run_ccstats, write_file};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const ID: &str = "33333333-0000-4000-8000-000000000000";
const OTHER_ID: &str = "44444444-0000-4000-8000-000000000000";
const T: &str = "2026-01-05T10:00:00Z";

fn rollout(id: &str) -> String {
    format!("rollout-2026-01-05T10-00-00-{id}.jsonl")
}

fn content(id: &str, counts: &[(i64, i64)]) -> String {
    let mut rows = vec![
        json!({"timestamp": T,"type":"session_meta","payload":{"id":id,"timestamp":T,"cwd":"/synthetic","source":"cli"}}),
    ];
    for (total, last) in counts {
        rows.push(json!({"timestamp":T,"type":"event_msg","payload":{"type":"token_count","model":"gpt-5","info":{
            "total_token_usage":{"input_tokens":total,"total_tokens":total,"cached_input_tokens":0,"output_tokens":0,"reasoning_output_tokens":0},
            "last_token_usage":{"input_tokens":last,"total_tokens":last,"cached_input_tokens":0,"output_tokens":0,"reasoning_output_tokens":0}
        }}}));
    }
    rows.into_iter().map(|row| format!("{row}\n")).collect()
}

fn active(home: &Path, name: &str) -> PathBuf {
    home.join("sessions/2026/01/05").join(name)
}

fn archive(home: &Path, name: &str) -> PathBuf {
    home.join("archived_sessions").join(name)
}

fn totals(root: &Path, home: &Path, stage: &str, expected: i64, failures: &mut Vec<String>) {
    for no_cache in [false, true] {
        for report in ["daily", "session"] {
            let mut args = vec![
                "codex",
                report,
                "-j",
                "-O",
                "--no-cost",
                "--timezone",
                "UTC",
                "--since",
                "2026-01-05",
                "--until",
                "2026-01-05",
            ];
            if no_cache {
                args.push("--no-cache");
            }
            let (ok, stdout, stderr) = run_ccstats(
                &args,
                &[
                    ("HOME", root),
                    ("CODEX_HOME", home),
                    ("XDG_CONFIG_HOME", &root.join("config")),
                    ("XDG_DATA_HOME", &root.join("data")),
                    ("XDG_CACHE_HOME", &root.join("cache")),
                ],
            );
            assert!(ok, "{stage} {report}: {}", String::from_utf8_lossy(&stderr));
            let rows: Vec<Value> = serde_json::from_slice(&stdout).unwrap();
            let actual = rows
                .iter()
                .map(|r| r["total_tokens"].as_i64().unwrap())
                .sum::<i64>();
            if actual != expected {
                failures.push(format!(
                    "{stage} {report} no-cache={no_cache}: {actual} != {expected}"
                ));
            }
        }
    }
}

#[test]
fn exact_active_archive_copy_counts_once_across_cache_transitions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("codex");
    let a = active(&home, &rollout(ID));
    let b = archive(&home, &rollout(ID));
    let mut failures = Vec::new();
    let one = content(ID, &[(770, 770)]);
    write_file(&a, &one);
    totals(root, &home, "active only", 770, &mut failures);
    write_file(&b, &one);
    totals(root, &home, "active then both", 770, &mut failures);
    std::fs::remove_file(&a).unwrap();
    totals(root, &home, "archive only", 770, &mut failures);
    write_file(&a, &one);
    totals(root, &home, "archive then both", 770, &mut failures);
    let two = content(ID, &[(770, 770), (1540, 770)]);
    write_file(&a, &two);
    write_file(&b, &two);
    totals(root, &home, "two cumulative events", 1540, &mut failures);
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn exact_copy_fix_preserves_unproven_identity_and_distinct_history() {
    let mut failures = Vec::new();
    let one = content(ID, &[(770, 770)]);
    let other = content(OTHER_ID, &[(770, 770)]);
    let changed = one.replace("/synthetic", "/different");
    let mismatch = content(OTHER_ID, &[(770, 770)]);
    let no_meta = one.split_once('\n').unwrap().1;
    let cases = [
        (
            "different native IDs",
            rollout(ID),
            one.as_str(),
            rollout(OTHER_ID),
            other.as_str(),
        ),
        (
            "different filenames",
            rollout(ID),
            one.as_str(),
            "other.jsonl".into(),
            one.as_str(),
        ),
        (
            "same filename divergent bytes",
            rollout(ID),
            one.as_str(),
            rollout(ID),
            changed.as_str(),
        ),
        (
            "UUID mismatch",
            rollout(ID),
            mismatch.as_str(),
            rollout(ID),
            mismatch.as_str(),
        ),
        (
            "same uncanonical name",
            "same.jsonl".into(),
            one.as_str(),
            "same.jsonl".into(),
            one.as_str(),
        ),
        (
            "metadata absent",
            rollout(ID),
            no_meta,
            rollout(ID),
            no_meta,
        ),
    ];
    for (stage, a_name, a_data, b_name, b_data) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let home = root.join("codex");
        write_file(&active(&home, &a_name), a_data);
        write_file(&archive(&home, &b_name), b_data);
        totals(root, &home, stage, 1540, &mut failures);
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("codex");
    write_file(&active(&home, &rollout(ID)), &one);
    write_file(&home.join("sessions/another").join(rollout(ID)), &one);
    write_file(&archive(&home, &rollout(ID)), &one);
    totals(root, &home, "multiple candidates", 2310, &mut failures);
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn warm_copy_proof_rechecks_divergence_and_pruning() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("codex");
    let a = active(&home, &rollout(ID));
    let b = archive(&home, &rollout(ID));
    let one = content(ID, &[(770, 770)]);
    let mut failures = Vec::new();

    // Start with the archived file, then create the same active rollout.
    write_file(&b, &one);
    totals(root, &home, "archive first", 770, &mut failures);
    write_file(&a, &one);
    totals(root, &home, "archive first plus active", 770, &mut failures);

    // Same identity and length, different bytes; never reuse prior copy proof.
    write_file(&a, &one.replace("/synthetic", "/synthetiC"));
    totals(root, &home, "warm divergence", 1540, &mut failures);
    write_file(&a, &one);
    totals(root, &home, "warm exact again", 770, &mut failures);

    // The preferred archive is not eligible for this date-range scan.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    totals(root, &home, "archive pruned only", 770, &mut failures);
    write_file(&b, &one);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&a)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    totals(root, &home, "active pruned only", 770, &mut failures);
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn preserves_reset_epochs_and_declines_ambiguous_rollouts() {
    let mut failures = Vec::new();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("codex");
    let a = active(&home, &rollout(ID));
    let b = archive(&home, &rollout(ID));
    // A reset with explicit last_usage begins a new cumulative epoch.
    let reset = content(ID, &[(100, 100), (120, 20), (20, 0), (100, 80), (120, 20)]);
    write_file(&a, &reset);
    totals(root, &home, "single reset history", 220, &mut failures);
    write_file(&b, &reset);
    totals(root, &home, "copied reset history", 220, &mut failures);

    let one = content(ID, &[(770, 770)]);
    let both_ids = format!("{one}{}", content(OTHER_ID, &[(770, 770)]));
    write_file(&a, &both_ids);
    write_file(&b, &both_ids);
    totals(
        root,
        &home,
        "conflicting native metadata",
        3080,
        &mut failures,
    );

    for name in [
        "rollout-2026-01-05T10-00-00-AAAAAAAA-0000-4000-8000-000000000000.jsonl",
        "rollout-2026-01-05T25-00-00-33333333-0000-4000-8000-000000000000.jsonl",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let home = root.join("codex");
        let upper = content("AAAAAAAA-0000-4000-8000-000000000000", &[(770, 770)]);
        let data = if name.contains("AAAAAAAA") {
            &upper
        } else {
            &one
        };
        write_file(&active(&home, name), data);
        write_file(&archive(&home, name), data);
        totals(root, &home, "noncanonical spelling", 1540, &mut failures);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn detailed_session_reports_share_copy_proof_after_scope_and_range_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("codex");
    let a = active(&home, &rollout(ID));
    let b = archive(&home, &rollout(ID));
    let one = content(ID, &[(770, 770)]);
    let mut failures = Vec::new();
    let details = |stage: &str, expected: i64, count: usize, failures: &mut Vec<String>| {
        for scope in [
            vec![],
            vec!["--details-workdir", "/synthetic"],
            vec!["--details-exclude-subagents"],
            vec![
                "--details-workdir",
                "/synthetic",
                "--details-exclude-subagents",
            ],
        ] {
            for no_cache in [false, true] {
                let mut args = vec![
                    "codex",
                    "session",
                    "--details",
                    "-j",
                    "-O",
                    "--no-cost",
                    "--timezone",
                    "UTC",
                    "--since",
                    "2026-01-05",
                    "--until",
                    "2026-01-05",
                ];
                args.extend(scope.iter().copied());
                if no_cache {
                    args.push("--no-cache");
                }
                let (ok, out, err) = run_ccstats(
                    &args,
                    &[
                        ("HOME", root),
                        ("CODEX_HOME", &home),
                        ("XDG_CONFIG_HOME", &root.join("config")),
                        ("XDG_DATA_HOME", &root.join("data")),
                        ("XDG_CACHE_HOME", &root.join("cache")),
                    ],
                );
                assert!(ok, "{stage}: {}", String::from_utf8_lossy(&err));
                let report: Value = serde_json::from_slice(&out).unwrap();
                let sessions = report["sessions"].as_array().unwrap();
                let total: i64 = sessions
                    .iter()
                    .flat_map(|s| s["breakdown"].as_array().unwrap())
                    .map(|r| {
                        [
                            "input_tokens",
                            "output_tokens",
                            "cache_creation_tokens",
                            "cache_read_tokens",
                            "reasoning_tokens",
                        ]
                        .iter()
                        .map(|k| r[*k].as_i64().unwrap())
                        .sum::<i64>()
                    })
                    .sum();
                if total != expected || sessions.len() != count || report["parse_errors"] != 0 {
                    failures.push(format!("{stage} scope={scope:?} no-cache={no_cache}: {total}/{}, expected {expected}/{count}, parse_errors={}", sessions.len(), report["parse_errors"]));
                }
            }
        }
    };
    write_file(&a, &one);
    details("active only", 770, 1, &mut failures);
    write_file(&b, &one);
    details("exact copy", 770, 1, &mut failures);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    details("archive pruned", 770, 1, &mut failures);
    write_file(&b, &one);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&a)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    details("active pruned", 770, 1, &mut failures);
    std::fs::remove_file(&a).unwrap();
    details("archive only", 770, 1, &mut failures);
    std::fs::remove_file(&b).unwrap();
    details("no usage files", 0, 0, &mut failures);
    assert!(failures.is_empty(), "{failures:#?}");
}
