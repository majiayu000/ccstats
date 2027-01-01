mod common;

use common::{run_ccstats, write_file};
use serde_json::Value;
use std::fs;

#[test]
fn restored_claude_usage_follows_event_dates_even_in_scoped_details() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let cache = home.join("cache");
    let path = home.join(".claude/projects/demo/restored.jsonl");
    // Only the middle record falls on Nov 1 in Shanghai.
    let mut log = String::new();
    for (id, timestamp, input) in [
        ("early", "2026-10-31T15:59:59Z", 10),
        ("included", "2026-10-31T16:00:00Z", 123),
        ("older", "2026-10-30T12:00:00Z", 20),
    ] {
        log.push_str(
            &serde_json::json!({
                "type":"assistant", "timestamp":timestamp,
                "message":{"id":id, "model":"claude-opus-4-6", "stop_reason":"end_turn",
                    "usage":{"input_tokens":input,"output_tokens":0}}
            })
            .to_string(),
        );
        log.push('\n');
    }
    write_file(&path, &log);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
        .unwrap();

    let report = |command: &[&str]| {
        let mut args = command.to_vec();
        args.extend([
            "--source",
            "claude",
            "--json",
            "--offline",
            "--timezone",
            "Asia/Shanghai",
            "--since",
            "20261101",
            "--until",
            "20261101",
        ]);
        let (ok, out, err) = run_ccstats(&args, &[("HOME", home), ("XDG_CACHE_HOME", &cache)]);
        assert!(ok, "{}", String::from_utf8_lossy(&err));
        serde_json::from_slice::<Value>(&out)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out)))
    };
    for _ in 0..2 {
        assert_eq!(report(&["daily"])[0]["total_tokens"], 123);
    }
    let details = report(&["session", "--details", "--no-cache"]);
    assert_eq!(details["sessions"][0]["breakdown"][0]["input_tokens"], 123);
}
