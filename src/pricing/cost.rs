use std::collections::HashMap;

use crate::core::{CostKind, CostTokens, Stats};

use super::db::PricingDb;
use super::source::PricingSource;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CostDisplayMode {
    Total,
    RealOnly,
}

fn calculate_token_cost(tokens: CostTokens, model: &str, pricing_db: &PricingDb) -> f64 {
    if !tokens.has_entries() {
        return 0.0;
    }
    match pricing_db.get_pricing(model) {
        Some(pricing) => {
            let long_ttl_tokens = tokens.cache_creation_1h.min(tokens.cache_creation);
            let short_ttl_tokens = tokens.cache_creation - long_ttl_tokens;
            let base_cost = tokens.input_tokens as f64 * pricing.input
                + tokens.output_tokens as f64 * pricing.output
                + tokens.reasoning_tokens as f64 * pricing.reasoning_output
                + short_ttl_tokens as f64 * pricing.cache_create
                + long_ttl_tokens as f64 * pricing.cache_create_1h
                + tokens.cache_read as f64 * pricing.cache_read;
            // Only the token subset classified before aggregation receives the
            // long-context rates. Recorded provider costs still bypass pricing.
            let above_100k = if pricing.above_272k.is_some() {
                tokens.above_100k.saturating_sub(&tokens.above_272k)
            } else {
                tokens.above_100k
            };
            let adjustment: f64 = [
                (above_100k, pricing.above_100k.as_ref()),
                (tokens.above_272k, pricing.above_272k.as_ref()),
            ]
            .into_iter()
            .filter_map(|(long, rate)| {
                rate.map(|rate| {
                    let long_ttl_tokens = long.cache_creation_1h.min(long.cache_creation);
                    let short_ttl_tokens = long.cache_creation - long_ttl_tokens;
                    long.input_tokens as f64 * (rate.input - pricing.input)
                        + long.output_tokens as f64 * (rate.output - pricing.output)
                        + long.reasoning_tokens as f64 * (rate.output - pricing.reasoning_output)
                        + long.cache_read as f64 * (rate.cache_read - pricing.cache_read)
                        + short_ttl_tokens as f64 * (rate.cache_create - pricing.cache_create)
                        + long_ttl_tokens as f64 * (rate.cache_create_1h - pricing.cache_create_1h)
                })
            })
            .sum();
            // Published July 30 price cut was 80% on standard Luna rates.
            // Current fallback = $0.20/$0.02/$1.20 per million; the earlier
            // documented standard rates were $1/$0.10/$6. Do not override
            // live/cache table rates (or strict-pricing missing entries).
            // https://developers.openai.com/api/docs/changelog
            // https://developers.openai.com/api/docs/models/gpt-5.6-luna
            // Exact identity protects against applying the old delta after
            // the built-in current rates themselves change.
            let historical = tokens.historical_luna;
            let historical_adjustment = if !historical.is_empty()
                && model == "gpt-5.6-luna"
                && pricing.input.to_bits() == 0.2e-6_f64.to_bits()
                && pricing.output.to_bits() == 1.2e-6_f64.to_bits()
                && pricing.reasoning_output.to_bits() == 1.2e-6_f64.to_bits()
                && pricing.cache_read.to_bits() == 0.02e-6_f64.to_bits()
                && pricing_db.pricing_source_for_model(model) == Some(PricingSource::Fallback)
            {
                historical.input.min(tokens.input_tokens.max(0)) as f64 * 0.8e-6
                    + historical.output.min(
                        tokens
                            .output_tokens
                            .saturating_add(tokens.reasoning_tokens)
                            .max(0),
                    ) as f64
                        * 4.8e-6
                    + historical.cache_read.min(tokens.cache_read.max(0)) as f64 * 0.08e-6
            } else {
                0.0
            };
            base_cost + adjustment + historical_adjustment
        }
        None => f64::NAN,
    }
}

fn combine_recorded_and_priced(recorded_usd: f64, priced: f64, priced_tokens: CostTokens) -> f64 {
    if priced.is_nan() {
        if priced_tokens.has_entries() && recorded_usd == 0.0 {
            f64::NAN
        } else {
            recorded_usd
        }
    } else {
        recorded_usd + priced
    }
}

pub(crate) fn calculate_cost(stats: &Stats, model: &str, pricing_db: &PricingDb) -> f64 {
    if stats.recorded_cost_entries > 0 {
        combine_recorded_and_priced(
            stats.recorded_cost_usd,
            calculate_token_cost(stats.priced_tokens, model, pricing_db),
            stats.priced_tokens,
        )
    } else {
        calculate_token_cost(stats.cost_tokens(), model, pricing_db)
    }
}

pub(crate) fn calculate_real_cost(stats: &Stats, model: &str, pricing_db: &PricingDb) -> f64 {
    if stats.recorded_cost_entries > 0 {
        let priced_real = stats.priced_tokens.saturating_sub(&stats.estimated_proxy);
        combine_recorded_and_priced(
            stats.recorded_cost_usd,
            calculate_token_cost(priced_real, model, pricing_db),
            priced_real,
        )
    } else {
        calculate_token_cost(stats.real_cost_tokens(), model, pricing_db)
    }
}

pub(crate) fn calculate_estimated_proxy_cost(
    stats: &Stats,
    model: &str,
    pricing_db: &PricingDb,
) -> f64 {
    calculate_token_cost(stats.estimated_proxy, model, pricing_db)
}

pub(crate) fn calculate_display_cost(
    stats: &Stats,
    model: &str,
    pricing_db: &PricingDb,
    mode: CostDisplayMode,
) -> f64 {
    match mode {
        CostDisplayMode::Total => calculate_cost(stats, model, pricing_db),
        CostDisplayMode::RealOnly => calculate_real_cost(stats, model, pricing_db),
    }
}

/// Sum total cost across model breakdown map.
///
/// Unknown models are skipped, so a single unpriced model does not erase the
/// total of every other model in the same row. An empty map returns 0.0; a map
/// where every selected cost bucket is unknown returns NaN so callers surface
/// N/A instead of a misleading $0.00.
pub(crate) fn sum_model_costs(models: &HashMap<String, Stats>, pricing_db: &PricingDb) -> f64 {
    sum_model_costs_by(models, pricing_db, calculate_cost)
}

pub(crate) fn sum_real_model_costs(models: &HashMap<String, Stats>, pricing_db: &PricingDb) -> f64 {
    sum_model_costs_by(models, pricing_db, calculate_real_cost)
}

pub(crate) fn sum_estimated_proxy_model_costs(
    models: &HashMap<String, Stats>,
    pricing_db: &PricingDb,
) -> f64 {
    sum_token_costs_by(models, pricing_db, |stats| stats.estimated_proxy)
}

pub(crate) fn sum_display_model_costs(
    models: &HashMap<String, Stats>,
    pricing_db: &PricingDb,
    mode: CostDisplayMode,
) -> f64 {
    match mode {
        CostDisplayMode::Total => sum_model_costs(models, pricing_db),
        CostDisplayMode::RealOnly => sum_real_model_costs(models, pricing_db),
    }
}

fn stats_has_cost_input(stats: &Stats) -> bool {
    stats.cost_tokens().has_entries()
        || stats.recorded_cost_entries > 0
        || stats.recorded_cost_usd > 0.0
}

fn sum_model_costs_by(
    models: &HashMap<String, Stats>,
    pricing_db: &PricingDb,
    cost_of: impl Fn(&Stats, &str, &PricingDb) -> f64,
) -> f64 {
    if models.is_empty() {
        return 0.0;
    }
    let mut total = 0.0;
    let mut any_entries = false;
    let mut any_known = false;
    for (model, stats) in models {
        if !stats_has_cost_input(stats) {
            continue;
        }
        any_entries = true;
        let cost = cost_of(stats, model, pricing_db);
        if cost.is_nan() {
            continue;
        }
        total += cost;
        any_known = true;
    }
    if !any_entries {
        0.0
    } else if any_known {
        total
    } else {
        f64::NAN
    }
}

fn sum_token_costs_by(
    models: &HashMap<String, Stats>,
    pricing_db: &PricingDb,
    tokens_of: impl Fn(&Stats) -> CostTokens,
) -> f64 {
    if models.is_empty() {
        return 0.0;
    }
    let mut total = 0.0;
    let mut any_entries = false;
    let mut any_known = false;
    for (model, stats) in models {
        let tokens = tokens_of(stats);
        if !tokens.has_entries() {
            continue;
        }
        any_entries = true;
        let cost = calculate_token_cost(tokens, model, pricing_db);
        if cost.is_nan() {
            continue;
        }
        total += cost;
        any_known = true;
    }
    if !any_entries {
        0.0
    } else if any_known {
        total
    } else {
        f64::NAN
    }
}

pub(crate) fn model_cost_kind(models: &HashMap<String, Stats>) -> CostKind {
    let mut has_real = false;
    let mut has_estimated = false;
    for stats in models.values() {
        match stats.cost_kind() {
            CostKind::Real => has_real = true,
            CostKind::EstimatedProxy => has_estimated = true,
            CostKind::Mixed => {
                has_real = true;
                has_estimated = true;
            }
        }
    }
    match (has_real, has_estimated) {
        (true, true) => CostKind::Mixed,
        (false, true) => CostKind::EstimatedProxy,
        _ => CostKind::Real,
    }
}

pub(crate) fn pricing_source_for_models(
    models: &HashMap<String, Stats>,
    pricing_db: &PricingDb,
) -> PricingSource {
    pricing_source_for_models_with_cost(models, pricing_db).unwrap_or_else(|| pricing_db.source())
}

fn pricing_source_for_models_with_cost(
    models: &HashMap<String, Stats>,
    pricing_db: &PricingDb,
) -> Option<PricingSource> {
    let mut source: Option<PricingSource> = None;
    for (model, stats) in models {
        if stats.recorded_cost_entries > 0 {
            source = Some(match source {
                Some(current) => current.combine(PricingSource::Recorded),
                None => PricingSource::Recorded,
            });
        }
        let has_locally_priced_tokens = stats.priced_tokens.has_entries()
            || (stats.recorded_cost_entries == 0 && stats.cost_tokens().has_entries());
        if !has_locally_priced_tokens {
            continue;
        }
        let model_source = pricing_db
            .pricing_source_for_model(model)
            .unwrap_or(PricingSource::Unknown);
        source = Some(match source {
            Some(current) => current.combine(model_source),
            None => model_source,
        });
    }
    source
}

pub(crate) fn pricing_source_for_model_stats(
    model: &str,
    stats: &Stats,
    pricing_db: &PricingDb,
) -> PricingSource {
    let mut models = HashMap::with_capacity(1);
    models.insert(model.to_string(), stats.clone());
    pricing_source_for_models(&models, pricing_db)
}

pub(crate) fn pricing_source_for_model_maps<'a>(
    maps: impl IntoIterator<Item = &'a HashMap<String, Stats>>,
    pricing_db: &PricingDb,
) -> PricingSource {
    let mut source: Option<PricingSource> = None;
    for map in maps {
        if let Some(map_source) = pricing_source_for_models_with_cost(map, pricing_db) {
            source = Some(match source {
                Some(current) => current.combine(map_source),
                None => map_source,
            });
        }
    }
    source.unwrap_or_else(|| pricing_db.source())
}

/// Borrowed item with precomputed total cost.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CostedRef<'a, T> {
    pub(crate) item: &'a T,
    pub(crate) cost: f64,
}

/// Attach precomputed costs to a slice of items.
pub(crate) fn attach_costs<'a, T, F>(
    items: &'a [T],
    mut models_of: F,
    pricing_db: &PricingDb,
) -> Vec<CostedRef<'a, T>>
where
    F: FnMut(&T) -> &HashMap<String, Stats>,
{
    items
        .iter()
        .map(|item| CostedRef {
            item,
            cost: sum_model_costs(models_of(item), pricing_db),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::CostTokens;

    pub(super) fn pricing_db_with(
        model: &str,
        pricing: super::super::types::ModelPricing,
    ) -> PricingDb {
        let mut db = PricingDb::default();
        db.insert_model_for_tests(model.to_string(), pricing);
        db
    }

    fn astra_pricing_db() -> PricingDb {
        let data = HashMap::from([(
            "gpt-6-astra".to_string(),
            serde_json::json!({
                "input_cost_per_token": 0.00001,
                "output_cost_per_token": 0.00005,
                "cache_read_input_token_cost": 1e-6,
                "cache_creation_input_token_cost": 1.25e-5,
                "input_cost_per_token_above_272k_tokens": 0.00002,
                "output_cost_per_token_above_272k_tokens": 7.5e-5,
                "cache_read_input_token_cost_above_272k_tokens": 2e-6,
                "cache_creation_input_token_cost_above_272k_tokens": 2.5e-5,
            }),
        )]);
        let mut models = super::super::resolver::parse_litellm_data(data);
        pricing_db_with("gpt-6-astra", models.remove("gpt-6-astra").unwrap())
    }

    #[test]
    fn weekly_astra_conversion_uses_mixed_local_tokens_without_single_model_spans() {
        use crate::sdk::estimate_codex_weekly_value_with_pricing;
        use crate::source::{CodexQuotaStatus, CodexWeeklyQuota};

        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("sessions")).unwrap();
        let mut db = astra_pricing_db();
        let mut sol = db.get_pricing("gpt-6-astra").unwrap();
        sol.input /= 2.5;
        sol.output /= 2.5;
        sol.reasoning_output /= 2.5;
        sol.cache_read /= 2.5;
        db.insert_model_for_tests("gpt-5.6-sol".into(), sol);
        let mut lines = Vec::new();
        for (index, model) in ["gpt-6-astra", "gpt-5.6-sol", "gpt-reserve"]
            .into_iter()
            .enumerate()
        {
            let n = index + 1;
            lines.push(serde_json::json!({
                "timestamp": format!("2026-08-21T0{n}:00:00Z"),
                "type": "event_msg",
                "payload": {
                    "type": "token_count", "model": model,
                    "info": {
                        "total_token_usage": {"input_tokens": 100_000 * n, "cached_input_tokens": 90_000 * n, "output_tokens": 1_000 * n, "reasoning_output_tokens": 0, "total_tokens": 101_000 * n},
                        "last_token_usage": {"input_tokens": 100_000, "cached_input_tokens": 90_000, "output_tokens": 1_000, "reasoning_output_tokens": 0, "total_tokens": 101_000}
                    }
                }
            }).to_string());
        }
        std::fs::write(home.path().join("sessions/mixed.jsonl"), lines.join("\n")).unwrap();
        for used_pct in [25.0, 1.0] {
            let quota = CodexWeeklyQuota {
                observed_at: "2026-08-22T00:00:00Z".parse().unwrap(),
                resets_at: "2026-08-27T00:00:00Z".parse().unwrap(),
                estimated_depletion_at: None,
                window_minutes: 10_080,
                used_pct,
                remaining_pct: 100.0 - used_pct,
                projected_pct_at_reset: used_pct,
                status: CodexQuotaStatus::OnTrack,
            };
            let estimate =
                estimate_codex_weekly_value_with_pricing(&quota, Some(home.path()), &db).unwrap();
            assert_eq!(estimate.observed_tokens, 202_000);
            assert!((estimate.observed_cost_usd - 0.336).abs() < 1e-12);
            assert!(
                estimate
                    .model_estimates
                    .iter()
                    .all(|model| model.estimated_weekly_tokens.is_none())
            );
            // $0.336 of mixed usage vs $0.48 repriced entirely as Astra.
            let expected = 202_000.0 * (0.336 * 100.0 / used_pct) / 0.48;
            assert!((estimate.astra_equivalent_weekly_tokens.unwrap() - expected).abs() < 1e-6);
            assert_ne!(
                estimate.astra_equivalent_weekly_tokens,
                Some(estimate.estimated_weekly_tokens)
            );
            // Upstream 0.8.1 now includes these models in the labeled offline fallback.
            let fallback_estimate = estimate_codex_weekly_value_with_pricing(
                &quota,
                Some(home.path()),
                &PricingDb::default(),
            );
            let fallback_estimate = fallback_estimate.unwrap();
            assert_eq!(fallback_estimate.observed_tokens, 202_000);
            assert!(fallback_estimate.observed_cost_usd > 0.0);
        }
    }

    pub(super) fn context_entry(input: i64) -> crate::core::RawEntry {
        crate::core::RawEntry {
            agent_version: None,
            claude_diagnostics: None,
            response: None,
            timestamp: String::new(),
            timestamp_ms: 0,
            date_str: String::new(),
            message_id: None,
            session_key: String::new(),
            session_id: String::new(),
            project_path: String::new(),
            model: "gpt-6-astra".to_string(),
            input_tokens: input,
            cache_read: 190_000,
            cache_creation: 10_000,
            output_tokens: 600,
            reasoning_tokens: 400,
            call_count: 1,
            cache_creation_1h: 0,
            reported_total_tokens: None,
            stop_reason: None,
            cost_kind: CostKind::Real,
            endpoint: crate::core::Endpoint::Unknown,
            recorded_cost_usd: None,
            api_equivalent_priced_tokens: 0,
            api_equivalent_coverage_tokens: 0,
        }
    }

    #[test]
    fn long_context_prices_each_request_before_aggregation() {
        let db = astra_pricing_db();
        // Exactly 272K stays standard; 272K+1 changes the entire request tier,
        // including cached input, cache writes and reasoning output.
        let short = context_entry(72_000).to_stats();
        let long = context_entry(72_001).to_stats();
        assert!((calculate_cost(&short, "gpt-6-astra", &db) - 1.085).abs() < 1e-9);
        assert!((calculate_cost(&long, "gpt-6-astra", &db) - 2.14502).abs() < 1e-9);
        let mut combined = short.clone();
        combined.add(&short);
        // Total input is already >272K, but neither request crosses the boundary.
        assert!((calculate_cost(&combined, "gpt-6-astra", &db) - 2.17).abs() < 1e-9);
        combined.add(&long);
        assert!((calculate_cost(&combined, "gpt-6-astra", &db) - 4.31502).abs() < 1e-9);
        assert_eq!(combined.total_tokens(), 819_001);
    }

    #[test]
    fn gpt_6_astra_fallback_prices_long_context() {
        let db = PricingDb::default();
        let long = context_entry(72_001).to_stats();

        assert!((calculate_cost(&long, "gpt-6-astra", &db) - 2.14502).abs() < 1e-9);
        assert_eq!(
            db.pricing_source_for_model("gpt-6-astra"),
            Some(PricingSource::Fallback)
        );
    }

    #[test]
    fn long_context_preserves_recorded_cost_and_proxy_filtering() {
        let db = astra_pricing_db();
        let mut recorded = context_entry(72_001);
        recorded.recorded_cost_usd = Some(7.0);
        let mut stats = recorded.to_stats();
        stats.add(&context_entry(72_001).to_stats());
        let mut proxy = context_entry(72_001);
        proxy.cost_kind = CostKind::EstimatedProxy;
        stats.add(&proxy.to_stats());
        assert!((calculate_cost(&stats, "gpt-6-astra", &db) - 11.29004).abs() < 1e-9);
        assert!((calculate_real_cost(&stats, "gpt-6-astra", &db) - 9.14502).abs() < 1e-9);
        stats.retain_real_token_totals();
        assert!((calculate_cost(&stats, "gpt-6-astra", &db) - 9.14502).abs() < 1e-9);
    }

    #[test]
    fn haiku_100k_tier_survives_serialization_and_cost_partitioning() {
        let db = PricingDb::default();
        let mut entry = context_entry(100_000);
        entry.model = "claude-haiku-5-5".to_string();
        entry.cache_read = 1;
        entry.cache_creation = 0;
        let expected = (100_000.0 * 0.5 + 1000.0 * 2.5 + 0.05) / 1e6;
        let mut stats = entry.to_stats();
        assert!((calculate_cost(&stats, &entry.model, &db) - expected).abs() < 1e-12);
        entry.cost_kind = CostKind::EstimatedProxy;
        stats.add(&entry.to_stats());
        entry.cost_kind = CostKind::Real;
        entry.recorded_cost_usd = Some(7.0);
        stats.add(&entry.to_stats());
        let serialized = serde_json::to_string(&stats).unwrap();
        let mut stats: Stats = serde_json::from_str(&serialized).unwrap();
        assert!((calculate_cost(&stats, &entry.model, &db) - 7.0 - 2.0 * expected).abs() < 1e-12);
        assert!((calculate_real_cost(&stats, &entry.model, &db) - 7.0 - expected).abs() < 1e-12);
        assert!(
            (calculate_estimated_proxy_cost(&stats, &entry.model, &db) - expected).abs() < 1e-12
        );
        stats.retain_real_token_totals();
        assert!((calculate_cost(&stats, &entry.model, &db) - 7.0 - expected).abs() < 1e-12);
    }

    #[test]
    fn gpt_61_sol_uses_new_cache_rate_at_272k_boundary() {
        let db = PricingDb::default();
        let short = context_entry(72_000).to_stats();
        let long = context_entry(72_001).to_stats();
        assert!((calculate_cost(&short, "gpt-6.1-sol", &db) - 0.198).abs() < 1e-12);
        assert!((calculate_cost(&long, "gpt-6.1-sol", &db) - 0.391_004).abs() < 1e-12);
    }

    fn fable_pricing() -> super::super::types::ModelPricing {
        super::super::types::ModelPricing {
            above_272k: None,
            above_100k: None,
            input: 1e-5,
            output: 5e-5,
            reasoning_output: 5e-5,
            cache_create: 1.25e-5,
            cache_create_1h: 2e-5,
            cache_read: 1e-6,
        }
    }

    #[test]
    fn calculate_cost_with_1h_cache_creation() {
        let db = pricing_db_with("fable-5", fable_pricing());
        let stats = Stats {
            cache_creation: 1_000_000,
            cache_creation_1h: 600_000,
            ..Default::default()
        };

        let cost = calculate_cost(&stats, "fable-5", &db);
        // 400K * $12.5/M + 600K * $20/M = $5 + $12 = $17
        assert!((cost - 17.0).abs() < 0.001);
    }

    #[test]
    fn calculate_cost_clamps_1h_to_total_cache_creation() {
        let db = pricing_db_with("fable-5", fable_pricing());
        let stats = Stats {
            cache_creation: 100_000,
            cache_creation_1h: 500_000, // malformed: larger than total
            ..Default::default()
        };

        let cost = calculate_cost(&stats, "fable-5", &db);
        // All 100K billed at the 1h rate: 100K * $20/M = $2
        assert!((cost - 2.0).abs() < 0.001);
    }

    #[test]
    fn long_context_cache_creation_preserves_1h_premium() {
        let mut pricing = fable_pricing();
        pricing.above_272k = Some(super::super::types::LongContextPricing {
            input: pricing.input * 2.0,
            output: pricing.output * 1.5,
            cache_read: pricing.cache_read * 2.0,
            cache_create: pricing.cache_create * 2.0,
            cache_create_1h: pricing.cache_create_1h * 2.0,
        });
        let db = pricing_db_with("fable-5", pricing);
        let short = Stats {
            cache_creation: 100_000,
            cache_creation_1h: 60_000,
            ..Default::default()
        };
        let mut long = short.clone();
        long.above_272k.cache_creation = 100_000;
        long.above_272k.cache_creation_1h = 60_000;
        // 40K at $25/M plus 60K at $40/M, rather than all at $25/M.
        assert!((calculate_cost(&long, "fable-5", &db) - 3.4).abs() < 1e-12);
        let mut combined = short;
        combined.add(&long);
        assert!((calculate_cost(&combined, "fable-5", &db) - 5.1).abs() < 1e-12);
        assert!((calculate_real_cost(&combined, "fable-5", &db) - 5.1).abs() < 1e-12);
    }

    #[test]
    fn long_context_cache_creation_clamps_1h_to_total() {
        let mut pricing = fable_pricing();
        pricing.above_272k = Some(super::super::types::LongContextPricing {
            input: pricing.input * 2.0,
            output: pricing.output * 1.5,
            cache_read: pricing.cache_read * 2.0,
            cache_create: pricing.cache_create * 2.0,
            cache_create_1h: pricing.cache_create_1h * 2.0,
        });
        let db = pricing_db_with("fable-5", pricing);
        let mut stats = Stats {
            cache_creation: 100_000,
            cache_creation_1h: 500_000,
            ..Default::default()
        };
        stats.above_272k.cache_creation = 100_000;
        stats.above_272k.cache_creation_1h = 500_000;
        // All 100K use the long-context 1h rate: 100K * $40/M = $4.
        let cost = calculate_cost(&stats, "fable-5", &db);
        assert!((cost - 4.0).abs() < 1e-12, "unexpected cost: {cost}");
    }

    #[test]
    fn long_context_cache_creation_zero_base_rate_stays_finite() {
        let mut pricing = fable_pricing();
        pricing.cache_create = 0.0;
        pricing.above_272k = Some(super::super::types::LongContextPricing {
            input: pricing.input,
            output: pricing.output,
            cache_read: pricing.cache_read,
            cache_create: 0.0,
            cache_create_1h: pricing.cache_create_1h,
        });
        let db = pricing_db_with("fable-5", pricing);
        let mut stats = Stats {
            cache_creation: 100_000,
            cache_creation_1h: 60_000,
            ..Default::default()
        };
        stats.above_272k.cache_creation = 100_000;
        stats.above_272k.cache_creation_1h = 60_000;
        assert!((calculate_cost(&stats, "fable-5", &db) - 1.2).abs() < 1e-12);
    }

    #[test]
    fn cost_tokens_1h_flows_through_real_cost() {
        let db = pricing_db_with("fable-5", fable_pricing());
        let stats = Stats {
            cache_creation: 200_000,
            cache_creation_1h: 200_000,
            estimated_proxy: CostTokens::default(),
            ..Default::default()
        };

        // 200K * $20/M = $4 — all cache creation billed at the 1h rate
        let cost = calculate_real_cost(&stats, "fable-5", &db);
        assert!((cost - 4.0).abs() < 0.001);
    }

    #[test]
    fn recorded_cost_bypasses_local_price_list() {
        let db = pricing_db_with("fable-5", fable_pricing());
        let stats = Stats {
            input_tokens: 1_000_000,
            count: 5,
            recorded_cost_usd: 5.134_352_2,
            recorded_cost_entries: 1,
            ..Default::default()
        };

        assert!((calculate_cost(&stats, "fable-5", &db) - 5.134_352_2).abs() < 1e-9);
        assert!((calculate_real_cost(&stats, "fable-5", &db) - 5.134_352_2).abs() < 1e-9);
        assert!((calculate_estimated_proxy_cost(&stats, "fable-5", &db) - 0.0).abs() < 1e-12);
    }

    #[test]
    fn recorded_zero_cost_is_not_replaced_by_priced_tokens() {
        let db = pricing_db_with("fable-5", fable_pricing());
        let stats = Stats {
            input_tokens: 1_000_000,
            count: 1,
            recorded_cost_usd: 0.0,
            recorded_cost_entries: 1,
            ..Default::default()
        };

        assert!((calculate_cost(&stats, "fable-5", &db) - 0.0).abs() < 1e-12);
    }

    #[test]
    fn recorded_and_locally_priced_entries_report_mixed_provenance() {
        let db = pricing_db_with("fable-5", fable_pricing());
        let stats = Stats {
            recorded_cost_entries: 1,
            recorded_cost_usd: 1.0,
            priced_tokens: CostTokens {
                input_tokens: 10,
                ..Default::default()
            },
            ..Default::default()
        };

        assert_eq!(
            pricing_source_for_model_stats("fable-5", &stats, &db),
            PricingSource::Mixed
        );
    }

    #[test]
    fn recorded_cost_preserves_unrelated_proxy_estimate_after_aggregation() {
        let db = pricing_db_with("fable-5", fable_pricing());
        let unrelated_proxy = CostTokens {
            input_tokens: 1_000_000,
            count: 1,
            ..Default::default()
        };
        let stats = Stats {
            input_tokens: 1_000_000,
            count: 1,
            recorded_cost_entries: 1,
            recorded_cost_usd: 2.5,
            priced_tokens: unrelated_proxy,
            estimated_proxy: unrelated_proxy,
            ..Default::default()
        };

        assert!((calculate_cost(&stats, "fable-5", &db) - 12.5).abs() < 1e-12);
    }
}

#[cfg(test)]
#[path = "cost_historical_luna_tests.rs"]
mod historical_luna_tests;
