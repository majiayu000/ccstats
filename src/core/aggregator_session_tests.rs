use super::{RawEntry, ResponseInfo, aggregate_sessions_map};

fn entry(key: &str, model: &str, second: i64) -> RawEntry {
    let mut row: RawEntry = serde_json::from_value(serde_json::json!({
        "timestamp": format!("2025-01-01T00:00:{second:02}Z"),
        "timestamp_ms": 1_735_689_600_000_i64 + second * 1000,
        "date_str": "2025-01-01",
        "session_id": "shared-id",
        "project_path": "sample",
        "model": model,
        "input_tokens": 10,
        "output_tokens": 5,
        "cache_creation": 0,
        "cache_read": 0,
        "reasoning_tokens": 0
    }))
    .unwrap();
    row.session_key = key.to_owned();
    row
}

#[test]
fn session_aggregation_preserves_identity_times_and_timed_models() {
    let mut timed = entry("project:a", "alpha", 5);
    timed.response = Some(ResponseInfo {
        codex_tier: None,
        output_tokens: 5,
        duration_ms: Some(500),
    });
    let sessions = aggregate_sessions_map(vec![
        timed,
        entry("", "alpha", 2),
        entry("project:a", "beta", 1),
        entry("project:b", "beta", 3),
        entry("project:a", "alpha", 7),
        entry("", "beta", 4),
    ]);
    assert_eq!(sessions.len(), 3);
    for (key, session) in &sessions {
        assert_eq!(&session.session_key, key);
        assert_eq!(session.session_id, "shared-id");
        assert_eq!(session.project_path, "sample");
    }
    let a = &sessions["project:a"];
    assert_eq!(a.first_timestamp, "2025-01-01T00:00:01Z");
    assert_eq!(a.last_timestamp, "2025-01-01T00:00:07Z");
    assert_eq!(a.stats.count, 3);
    assert_eq!(a.models["alpha"].input_tokens, 20);
    assert_eq!(a.models["beta"].output_tokens, 5);
    assert_eq!(a.speed.rates, [("alpha".to_owned(), 10.0)]);
    assert_eq!(sessions["project:b"].stats.count, 1);
    assert_eq!(sessions["shared-id"].stats.count, 2);
}
