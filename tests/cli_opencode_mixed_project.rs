mod common;

use common::{run_ccstats, unique_temp_dir};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

#[test]
fn migrated_open_code_session_keeps_distinct_old_usage_in_canonical_project() {
    let root = unique_temp_dir("opencode-mixed-project");
    let db = root.join("opencode.db");
    let cache = root.join("cache");
    let c = Connection::open(&db).unwrap();
    c.execute_batch(
        "PRAGMA foreign_keys=ON;
         CREATE TABLE session(id TEXT PRIMARY KEY, directory TEXT NOT NULL);
         CREATE TABLE session_v2(id TEXT PRIMARY KEY, directory TEXT NOT NULL);
         CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT REFERENCES session(id),
              time_created INTEGER,time_updated INTEGER,data TEXT);
         CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT REFERENCES session_v2(id),
              type TEXT,seq INTEGER,time_created INTEGER,time_updated INTEGER,data TEXT,UNIQUE(session_id,seq));
         INSERT INTO session VALUES ('shared','relative/project'),('legacy','/legacy/only'),('no_copy','/legacy/no_copy');
         INSERT INTO session_v2 VALUES ('shared','/canonical/project'),('no_copy','/modern/unproven'),('modern','/modern/only');",
    ).unwrap();
    for (i, id, session, tokens, cost) in [
        (1, "copy", "shared", 165, 0.0123),
        (2, "old", "shared", 70, 0.0042),
        (3, "legacy", "legacy", 31, 0.0031),
        (4, "no_copy", "no_copy", 41, 0.0041),
    ] {
        let stamp = 1_788_145_445_000_i64 + i * 1000;
        let row = json!({"role":"assistant","modelID":"claude-sonnet-4","providerID":"anthropic","finish":"stop",
            "tokens":{"input":tokens,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},
            "cost":cost,"time":{"created":stamp,"completed":stamp+500}});
        c.execute(
            "INSERT INTO message VALUES (?1,?2,?3,?3,?4)",
            params![id, session, stamp, row.to_string()],
        )
        .unwrap();
    }
    for (i, id, session, tokens, cost) in [
        (1, "copy", "shared", 165, 0.0123),
        (5, "modern", "modern", 51, 0.0051),
    ] {
        let stamp = 1_788_145_445_000_i64 + i * 1000;
        let row = json!({"agent":"build","model":{"id":"claude-sonnet-4","providerID":"anthropic"},"finish":"stop",
            "tokens":{"input":tokens,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},
            "cost":cost,"time":{"created":stamp,"completed":stamp+500}});
        c.execute(
            "INSERT INTO session_message VALUES (?1,?2,'assistant',1,?3,?3,?4)",
            params![id, session, stamp, row.to_string()],
        )
        .unwrap();
    }
    c.execute("INSERT INTO session_message VALUES ('old','shared','compaction',2,1788145447000,1788145447500,'{}')", []).unwrap();
    drop(c);
    let before = std::fs::read(&db).unwrap();
    let envs = [
        ("HOME", root.as_path()),
        ("OPENCODE_DB", db.as_path()),
        ("XDG_CACHE_HOME", cache.as_path()),
    ];
    for (command, no_cache, expect_hit) in [
        ("project", true, false),
        ("session", true, false),
        ("project", false, false),
        ("session", false, true),
        ("project", false, true),
    ] {
        let mut args = vec![
            command,
            "--source",
            "opencode",
            "--offline",
            "--json",
            "--debug",
            "--timezone",
            "UTC",
            "--since",
            "2026-08-31",
            "--until",
            "2026-08-31",
        ];
        if no_cache {
            args.push("--no-cache");
        }
        let (ok, out, err) = run_ccstats(&args, &envs);
        assert!(ok, "{}", String::from_utf8_lossy(&err));
        assert_eq!(
            String::from_utf8_lossy(&err).contains("1 cache hit, 0 cache miss"),
            expect_hit
        );
        let rows: Vec<Value> = serde_json::from_slice(&out).unwrap();
        let mut result = rows
            .iter()
            .map(|r| {
                (
                    r["project_path"].as_str().unwrap(),
                    r["total_tokens"].as_i64().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        result.sort_unstable();
        assert_eq!(
            result,
            [
                ("/canonical/project", 235),
                ("/legacy/no_copy", 41),
                ("/legacy/only", 31),
                ("/modern/only", 51)
            ]
        );
        let cost: f64 = rows.iter().map(|r| r["cost"].as_f64().unwrap()).sum();
        assert!((cost - 0.0288).abs() < 1e-12, "{cost}");
    }
    assert_eq!(std::fs::read(&db).unwrap(), before);
    let _ = std::fs::remove_dir_all(root);
}
