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

fn compress(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, zstd::stream::encode_all(text.as_bytes(), 1).unwrap()).unwrap();
}
#[test]
fn native_compressed_rollouts_and_canonical_precedence() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("codex");
    let a = active(&home, &rollout(ID));
    let b = archive(&home, &rollout(ID));
    let az = a.with_extension("jsonl.zst");
    let bz = b.with_extension("jsonl.zst");
    let one = content(ID, &[(770, 770)]);
    let mut failures = Vec::new();
    compress(&az, &one);
    totals(root, &home, "compressed active only", 770, &mut failures);
    // Equal decoded content with nonidentical physical frames.
    let split = one.find('\n').unwrap() + 1;
    let mut frames = zstd::stream::encode_all(&one.as_bytes()[..split], 1).unwrap();
    frames.extend(zstd::stream::encode_all(&one.as_bytes()[split..], 7).unwrap());
    std::fs::create_dir_all(bz.parent().unwrap()).unwrap();
    std::fs::write(&bz, &frames).unwrap();
    assert_ne!(std::fs::read(&az).unwrap(), frames);
    totals(
        root,
        &home,
        "compressed both different encoding",
        770,
        &mut failures,
    );
    std::fs::remove_file(&az).unwrap();
    totals(root, &home, "compressed archive only", 770, &mut failures);
    write_file(&a, &one);
    totals(
        root,
        &home,
        "plain active compressed archive",
        770,
        &mut failures,
    );
    compress(&az, &content(ID, &[(100, 100)]));
    totals(root, &home, "plain sibling wins", 770, &mut failures);
    // Reverse mix and archived plain precedence.
    std::fs::remove_file(&a).unwrap();
    compress(&az, &one);
    write_file(&b, &one);
    compress(&bz, &content(ID, &[(100, 100)]));
    totals(
        root,
        &home,
        "compressed active plain archive sibling wins",
        770,
        &mut failures,
    );
    std::fs::remove_file(&b).unwrap();
    write_file(&a, &one);

    compress(&bz, &one.replace("/synthetic", "/different"));
    totals(root, &home, "divergent mixed copies", 1540, &mut failures);
    std::fs::remove_file(&a).unwrap();
    std::fs::remove_file(&az).unwrap();
    compress(
        &archive(&home, &rollout(OTHER_ID)).with_extension("jsonl.zst"),
        &content(OTHER_ID, &[(770, 770)]),
    );
    totals(
        root,
        &home,
        "independent compressed IDs",
        1540,
        &mut failures,
    );
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn compressed_details_preserve_native_context_and_corruption_is_not_usage() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("codex");
    let path = archive(&home, &rollout(ID)).with_extension("jsonl.zst");
    let mut one = content(ID, &[(770, 770)]);
    one.push_str(&format!("{}\n",json!({"timestamp":T,"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"fixture"}]}})));
    compress(&path, &one);
    let report = |extra: &[&str]| {
        let mut args = vec![
            "codex",
            "session",
            "-j",
            "-O",
            "--no-cost",
            "--details",
            "--timezone",
            "UTC",
            "--since",
            "2026-01-05",
            "--until",
            "2026-01-05",
            "--no-cache",
        ];
        args.extend_from_slice(extra);
        let (ok, stdout, stderr) = run_ccstats(
            &args,
            &[
                ("HOME", root),
                ("CODEX_HOME", &home),
                ("XDG_CONFIG_HOME", &root.join("config")),
                ("XDG_DATA_HOME", &root.join("data")),
                ("XDG_CACHE_HOME", &root.join("cache")),
            ],
        );
        assert!(ok, "{}", String::from_utf8_lossy(&stderr));
        serde_json::from_slice::<Value>(&stdout).unwrap()
    };
    let valid = report(&[
        "--details-workdir",
        "/synthetic",
        "--details-exclude-subagents",
    ]);
    assert_eq!(valid["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(valid["sessions"][0]["project_path"], "/synthetic");
    assert_eq!(valid["sessions"][0]["first_user_prompt"], "fixture");
    assert_eq!(valid["sessions"][0]["breakdown"][0]["input_tokens"], 770);
    compress(&path, "");
    let empty = report(&[]);
    assert_eq!(empty["sessions"].as_array().unwrap().len(), 0);
    assert_eq!(empty["parse_errors"], 0);
    compress(&path, &one);
    // Include a complete first frame and a torn second frame. Do not report
    // usage from a compressed source whose framing fails at EOF.
    let mut frames = std::fs::read(&path).unwrap();
    let tail = zstd::stream::encode_all(one.as_bytes(), 1).unwrap();
    frames.extend_from_slice(&tail[..tail.len() - 1]);
    std::fs::write(&path, frames).unwrap();
    let torn = report(&[]);
    assert_eq!(torn["sessions"].as_array().unwrap().len(), 0);
    assert!(torn["parse_errors"].as_u64().unwrap_or(0) > 0);
    compress(&path, &(one.clone() + &"x".repeat(8 * 1024 * 1024 + 1)));
    let oversized = report(&[]);
    assert_eq!(oversized["sessions"].as_array().unwrap().len(), 0);
    assert!(oversized["parse_errors"].as_u64().unwrap_or(0) > 0);
    // Compressed source file itself above limit, using a sparse synthetic file.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(200 * 1024 * 1024 + 1)
        .unwrap();
    let too_large = report(&[]);
    assert_eq!(too_large["sessions"].as_array().unwrap().len(), 0);
    assert!(too_large["parse_errors"].as_u64().unwrap_or(0) > 0);
    compress(&path, &one);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.truncate(bytes.len() - 1);
    std::fs::write(&path, bytes).unwrap();
    let truncated = report(&[]);
    assert_eq!(truncated["sessions"].as_array().unwrap().len(), 0);
    assert!(
        truncated["parse_errors"].as_u64().unwrap_or(0) > 0,
        "{truncated}"
    );
    std::fs::write(&path, b"not zstd").unwrap();
    let corrupt = report(&[]);
    assert_eq!(corrupt["sessions"].as_array().unwrap().len(), 0);
    assert!(
        corrupt["parse_errors"].as_u64().unwrap_or(0) > 0,
        "{corrupt}"
    );
}

#[test]
fn daily_warns_when_an_entire_compressed_rollout_is_omitted() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("codex");
    write_file(&active(&home, &rollout(ID)), &content(ID, &[(770, 770)]));
    let path = archive(&home, &rollout(OTHER_ID)).with_extension("jsonl.zst");
    let mut text = content(OTHER_ID, &[(100, 100)]);
    text.push_str(&"x".repeat(8 * 1024 * 1024 + 1));
    compress(&path, &text);

    let (ok, stdout, stderr) = run_ccstats(
        &["codex", "daily", "-j", "-O", "--no-cost", "--no-cache"],
        &[("HOME", tmp.path()), ("CODEX_HOME", &home)],
    );
    let warning = String::from_utf8_lossy(&stderr);
    assert!(ok, "{warning}");
    let rows: Vec<Value> = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["total_tokens"], 770);
    assert_eq!(rows[0]["data_quality"]["parse_errors"], 1);
    assert!(warning.contains("entire files"), "{warning}");
}
