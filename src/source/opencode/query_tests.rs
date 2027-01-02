use super::*;
use std::collections::BTreeMap;

fn fixture() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE session(id TEXT PRIMARY KEY, directory TEXT);
         CREATE TABLE session_v2(id TEXT PRIMARY KEY, directory TEXT);
         CREATE TABLE message(id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
         CREATE TABLE session_message(id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, type TEXT, data TEXT);
         INSERT INTO session VALUES
           ('migrated','relative/project'),('legacy','/legacy/only'),
           ('no_match','/old/no_match'),('different_session','/old/different'),
           ('different_time','/old/time'),('null_time','/old/null'),('empty','/old/empty');
         INSERT INTO session_v2 VALUES
           ('migrated','/canonical/project'),('modern','/modern/only'),
           ('no_match','/new/no_match'),('different_session','/new/different'),
           ('different_time','/new/time'),('null_time','/new/null'),('empty','');
         INSERT INTO message VALUES
           ('copy','migrated',10,'{\"role\":\"assistant\"}'),
           ('old_only','migrated',20,'{\"role\":\"assistant\"}'),
           ('summary','migrated',30,'{\"role\":\"assistant\"}'),
           ('invalid','migrated',40,'not JSON'),
           ('legacy_only','legacy',10,'{\"role\":\"assistant\"}'),
           ('no_match_old','no_match',10,'{\"role\":\"assistant\"}'),
           ('wrong_session','different_session',10,'{\"role\":\"assistant\"}'),
           ('wrong_time','different_time',10,'{\"role\":\"assistant\"}'),
           ('unknown_time','null_time',NULL,'{\"role\":\"assistant\"}'),
           ('empty_copy','empty',10,'{\"role\":\"assistant\"}');
         INSERT INTO session_message VALUES
           ('copy','migrated',10,'assistant','{}'),
           ('summary','migrated',30,'compaction','{}'),
           ('modern_only','modern',10,'assistant','{}'),
           ('unrelated','no_match',10,'assistant','{}'),
           ('wrong_session','modern',10,'assistant','{}'),
           ('wrong_time','different_time',11,'assistant','{}'),
           ('unknown_time','null_time',NULL,'assistant','{}'),
           ('empty_copy','empty',10,'assistant','{}');",
    )
    .unwrap();
    c
}

fn directories(
    c: &Connection,
    schema: MessageSchema,
    profile: ParseProfile,
) -> BTreeMap<String, Option<String>> {
    let sql = select(c, schema, profile).unwrap();
    let mut stmt = c.prepare(&sql).unwrap();
    stmt.query_map([], |row| Ok((row.get(0)?, row.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn v1_rows_in_a_proven_migration_use_the_same_canonical_directory() {
    let c = fixture();
    let paths = directories(&c, MessageSchema::V1, ParseProfile::opencode());
    assert_eq!(paths.len(), 9);
    for id in ["copy", "old_only", "summary"] {
        assert_eq!(paths[id].as_deref(), Some("/canonical/project"), "{id}");
    }
    assert_eq!(paths["legacy_only"].as_deref(), Some("/legacy/only"));
    assert_eq!(paths["no_match_old"].as_deref(), Some("/old/no_match"));
    assert_eq!(paths["wrong_session"].as_deref(), Some("/old/different"));
    assert_eq!(paths["wrong_time"].as_deref(), Some("/old/time"));
    assert_eq!(paths["unknown_time"].as_deref(), Some("/old/null"));
    assert_eq!(paths["empty_copy"].as_deref(), Some("/old/empty"));
    let v2 = directories(&c, MessageSchema::V2, ParseProfile::opencode());
    assert_eq!(v2["copy"].as_deref(), Some("/canonical/project"));
    assert_eq!(v2["modern_only"].as_deref(), Some("/modern/only"));
    assert_eq!(v2["empty_copy"], None);
    assert!(!v2.contains_key("summary"));
}

#[test]
fn v1_legacy_forks_and_incomplete_or_ambiguous_layouts_stay_unchanged() {
    let c = fixture();
    for profile in [ParseProfile::mimocode(), ParseProfile::kilo()] {
        assert_eq!(
            directories(&c, MessageSchema::V1, profile)["old_only"].as_deref(),
            Some("relative/project")
        );
        assert_eq!(
            directories(&c, MessageSchema::V2, profile)["copy"].as_deref(),
            Some("relative/project")
        );
    }
    c.execute_batch(
        "ALTER TABLE session_v2 RENAME TO saved;
         CREATE TABLE session_v2(id TEXT, directory TEXT);
         INSERT INTO session_v2 VALUES ('migrated','/candidate/a'),('migrated','/candidate/b');",
    )
    .unwrap();
    assert_eq!(
        directories(&c, MessageSchema::V1, ParseProfile::opencode())["old_only"].as_deref(),
        Some("relative/project")
    );
    c.execute_batch(
        "DROP TABLE session_v2; ALTER TABLE saved RENAME TO session_v2;
        ALTER TABLE session_message DROP COLUMN time_created;",
    )
    .unwrap();
    assert_eq!(
        directories(&c, MessageSchema::V1, ParseProfile::opencode())["old_only"].as_deref(),
        Some("relative/project")
    );
    c.execute_batch("DROP TABLE session_v2; DROP TABLE session_message;")
        .unwrap();
    assert_eq!(
        directories(&c, MessageSchema::V1, ParseProfile::opencode())["old_only"].as_deref(),
        Some("relative/project")
    );
}
