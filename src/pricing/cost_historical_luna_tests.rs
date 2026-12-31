use super::tests::{context_entry, pricing_db_with};
use super::*;

#[test]
fn dated_luna_fallback_pricing_keeps_event_cost_partitions() {
    let db = PricingDb::default();
    let mut before = context_entry(80_000);
    before.model = "gpt-5.6-luna".to_string();
    before.timestamp = "2026-07-27T12:00:00Z".to_string();
    before.cache_creation = 0;
    before.cache_read = 20_000;
    before.output_tokens = 100_000;
    before.reasoning_tokens = 0;
    let mut after = before.clone();
    after.timestamp = "2026-07-31T12:00:00Z".to_string();
    let expected_before = 0.682;
    let expected_after = 0.1364;
    let assert_value = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-10, "{actual} != {expected}");
    };
    assert_value(
        calculate_cost(&before.to_stats(), &before.model, &db),
        expected_before,
    );
    assert_value(
        calculate_cost(&after.to_stats(), &after.model, &db),
        expected_after,
    );
    let mut combined = before.to_stats();
    combined.add(&after.to_stats());
    let mut recorded = before.clone();
    recorded.recorded_cost_usd = Some(7.0);
    combined.add(&recorded.to_stats());
    let mut proxy = before.clone();
    proxy.cost_kind = CostKind::EstimatedProxy;
    combined.add(&proxy.to_stats());
    let combined: Stats = serde_json::from_slice(&serde_json::to_vec(&combined).unwrap()).unwrap();
    assert_value(
        calculate_cost(&combined, &before.model, &db),
        7.0 + 2.0 * expected_before + expected_after,
    );
    assert_value(
        calculate_real_cost(&combined, &before.model, &db),
        7.0 + expected_before + expected_after,
    );
    assert_value(
        calculate_estimated_proxy_cost(&combined, &before.model, &db),
        expected_before,
    );
    let mut real_only = combined.clone();
    real_only.retain_real_token_totals();
    assert_value(
        calculate_cost(&real_only, &before.model, &db),
        7.0 + expected_before + expected_after,
    );
}

#[test]
fn dated_luna_fallback_scope_controls() {
    let db = PricingDb::default();
    let mut entry = context_entry(100_000);
    entry.model = "gpt-5.6-luna".to_string();
    entry.cache_creation = 0;
    entry.cache_read = 0;
    entry.output_tokens = 100_000;
    entry.reasoning_tokens = 0;
    for timestamp in [
        "",
        "invalid",
        "2026-07-30T00:00:00Z",
        "2026-07-31T12:00:00Z",
        "2026-06-30T12:00:00Z",
        "2026-07-08T12:00:00Z",
        "2026-07-29T23:00:00-01:00",
    ] {
        entry.timestamp = timestamp.to_string();
        assert!(
            (calculate_cost(&entry.to_stats(), &entry.model, &db) - 0.14).abs() < 1e-10,
            "{timestamp}"
        );
    }
    entry.input_tokens = 272_001;
    entry.timestamp = "2026-07-27T12:00:00Z".to_string();
    let long_before = calculate_cost(&entry.to_stats(), &entry.model, &db);
    entry.timestamp = "2026-07-31T12:00:00Z".to_string();
    assert!((calculate_cost(&entry.to_stats(), &entry.model, &db) - long_before).abs() < 1e-10);
    // One request with cache writes and a summarized multi-call record have
    // no verified historical rate. Keep the undated fallback behavior.
    entry.input_tokens = 100_000;
    entry.cache_creation = 100;
    entry.timestamp = "2026-07-27T12:00:00Z".to_string();
    let write_before = calculate_cost(&entry.to_stats(), &entry.model, &db);
    entry.timestamp = "2026-07-31T12:00:00Z".to_string();
    assert!((calculate_cost(&entry.to_stats(), &entry.model, &db) - write_before).abs() < 1e-10);
    entry.cache_creation = 0;
    entry.call_count = 2;
    entry.timestamp = "2026-07-27T12:00:00Z".to_string();
    assert!((calculate_cost(&entry.to_stats(), &entry.model, &db) - 0.14).abs() < 1e-10);
    entry.call_count = 1;
    // Existing aggregate snapshots have no event timestamps. Compatible
    // deserialization must preserve ordinary estimates, not guess a date.
    let old = Stats {
        input_tokens: 100_000,
        output_tokens: 100_000,
        ..Default::default()
    };
    let encoded = serde_json::to_value(&old).unwrap();
    assert!(encoded.get("historical_luna").is_none());
    let decoded: Stats = serde_json::from_value(encoded).unwrap();
    assert!((calculate_cost(&decoded, &entry.model, &db) - 0.14).abs() < 1e-10);
    entry.input_tokens = 100_000;
    entry.model = "gpt-5.6-terra".to_string();
    entry.timestamp = "2026-07-27T12:00:00Z".to_string();
    assert!((calculate_cost(&entry.to_stats(), &entry.model, &db) - 1.4).abs() < 1e-10);
    entry.model = "gpt-5.6-luna".to_string();
    let custom = pricing_db_with(
        &entry.model,
        super::super::types::ModelPricing {
            input: 2e-6,
            output: 5e-6,
            reasoning_output: 5e-6,
            cache_read: 0.2e-6,
            cache_create: 2e-6,
            cache_create_1h: 2e-6,
            above_100k: None,
            above_272k: None,
        },
    );
    assert!((calculate_cost(&entry.to_stats(), &entry.model, &custom) - 0.70).abs() < 1e-10);
}

#[test]
fn utc_offset_luna_uses_the_event_day_not_display_date() {
    let db = PricingDb::default();
    let mut entry = context_entry(100_000);
    entry.model = "gpt-5.6-luna".to_string();
    entry.cache_creation = 0;
    entry.cache_read = 0;
    entry.output_tokens = 100_000;
    entry.reasoning_tokens = 0;
    for date in ["2026-07-09T12:00:00Z", "2026-07-30T00:30:00+01:00"] {
        entry.timestamp = date.to_string();
        assert!((calculate_cost(&entry.to_stats(), &entry.model, &db) - 0.70).abs() < 1e-10);
    }
}
