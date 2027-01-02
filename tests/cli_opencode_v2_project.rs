mod common;

use common::{run_ccstats, unique_temp_dir};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

#[test]
fn v2_project_directory_comes_from_its_own_session_table() {
    let root = unique_temp_dir("opencode-v2-project");
    let db = root.join("opencode.db");
    let cache = root.join("cache");
    let c = Connection::open(&db).unwrap();
    // Projected columns of the real upstream schema at dcbc944, including
    // session_message's foreign key to session_v2, not legacy session.
    c.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE session(id TEXT PRIMARY KEY, directory TEXT NOT NULL);
         CREATE TABLE session_v2(id TEXT PRIMARY KEY, directory TEXT NOT NULL);
         CREATE TABLE session_message(
            id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES session_v2(id),
            type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL, data TEXT NOT NULL, UNIQUE(session_id,seq));
         CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT NOT NULL REFERENCES session(id),
            time_created INTEGER NOT NULL,time_updated INTEGER NOT NULL,data TEXT NOT NULL);
         INSERT INTO session VALUES ('shared','/old/shared'),('legacy','/old/legacy'),('fallback','/old/wrong');
         INSERT INTO session_v2 VALUES ('shared','/new/shared'),('new','/new/only'),
            ('fallback','');",
    )
    .unwrap();
    for (i, id) in ["shared", "new", "fallback"].into_iter().enumerate() {
        let stamp = 1_788_145_445_000_i64 + i as i64 * 1000;
        let data = json!({
            "agent":"build","model":{"id":"claude-sonnet-4","providerID":"claude-agent"},
            "finish":"stop","cost":0.0123,
            "tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":30,"write":10}},
            "time":{"created":stamp,"completed":stamp+500},"path":{"root":"/payload/root"}
        });
        c.execute(
            "INSERT INTO session_message VALUES (?1,?2,'assistant',1,?3,?3,?4)",
            params![format!("msg_{i}"), id, stamp, data.to_string()],
        )
        .unwrap();
    }
    c.execute("INSERT INTO message VALUES ('legacy-msg','legacy',1788145445000,1788145445500,?1)",
        [r#"{"role":"assistant","modelID":"claude-sonnet-4","providerID":"anthropic","cost":0.0123,"tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":30,"write":10}},"time":{"created":1788145445000,"completed":1788145445500}}"#]).unwrap();
    drop(c);

    let envs = [
        ("OPENCODE_DB", db.as_path()),
        ("HOME", root.as_path()),
        ("XDG_CACHE_HOME", cache.as_path()),
    ];
    for (no_cache, warm) in [(true, false), (false, false), (false, true)] {
        let mut args = vec![
            "project",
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
            warm,
            "{}",
            String::from_utf8_lossy(&err)
        );
        let data: Value = serde_json::from_slice(&out).unwrap();
        let mut paths = data
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                assert_eq!(row["total_tokens"].as_i64(), Some(165), "{row}");
                assert_eq!(row["cost"].as_f64(), Some(0.0123));
                assert_eq!(row["cache_read_tokens"].as_i64(), Some(30));
                assert_eq!(row["cache_creation_tokens"].as_i64(), Some(10));
                row["project_path"].as_str().unwrap()
            })
            .collect::<Vec<_>>();
        paths.sort_unstable();
        assert_eq!(
            paths,
            ["/new/only", "/new/shared", "/old/legacy", "/payload/root"]
        );
    }
    let _ = std::fs::remove_dir_all(root);
}
