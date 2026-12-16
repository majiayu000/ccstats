use std::path::Path;

use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::pricing::{PricingDb, calculate_cost, matches_openai_model, sum_model_costs};
use crate::source::{
    CodexQuotaError, CodexWeeklyQuota, load_weekly_quota_from_home,
    load_weekly_window_usage_from_home,
};

/// API-equivalent value inferred for the active Codex weekly quota window.
///
/// This is an approximation based on local token pricing and the current
/// model/cache mix. It is not an official dollar allowance from the provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodexWeeklyValueEstimate {
    pub observed_at: chrono::DateTime<Utc>,
    pub window_started_at: chrono::DateTime<Utc>,
    pub resets_at: chrono::DateTime<Utc>,
    pub used_pct: f64,
    pub observed_cost_usd: f64,
    pub estimated_weekly_value_usd: f64,
    pub observed_tokens: i64,
    pub estimated_weekly_tokens: f64,
    /// GPT-6.3 Astra API-price conversion using this device's input/cache/output mix.
    /// Does not require a single-model quota span; None means Astra pricing is unavailable.
    pub astra_equivalent_weekly_tokens: Option<f64>,
    /// GPT-6.2 Sol conversion, independently priced using the same request mix
    /// and adjusted for GPT-6.3 Astra's larger included quota (see `quota_weight`).
    #[serde(default)]
    pub sol_equivalent_weekly_tokens: Option<f64>,
    /// Single-model capacities calibrated from this window's local samples.
    pub model_estimates: Vec<CodexModelTokenEstimate>,
    pub valid_entries: i64,
    pub dedup_skipped_entries: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodexModelTokenEstimate {
    pub model: String,
    pub estimated_weekly_tokens: Option<f64>,
    pub sample_tokens: i64,
    pub sample_used_pct: f64,
}

/// Provider-authoritative window used to align a Codex weekly value estimate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodexWeeklyValueWindow {
    pub observed_at: chrono::DateTime<Utc>,
    pub resets_at: chrono::DateTime<Utc>,
    pub window_minutes: i64,
    pub used_pct: f64,
}

impl From<&CodexWeeklyQuota> for CodexWeeklyValueWindow {
    fn from(quota: &CodexWeeklyQuota) -> Self {
        Self {
            observed_at: quota.observed_at,
            resets_at: quota.resets_at,
            window_minutes: quota.window_minutes,
            used_pct: quota.used_pct,
        }
    }
}

/// Errors returned while estimating Codex weekly API-equivalent value.
#[derive(Debug, Error)]
pub enum CodexWeeklyValueError {
    #[error(transparent)]
    Quota(#[from] CodexQuotaError),

    #[error("cannot estimate weekly value while the provider-reported used percentage is zero")]
    ZeroUsagePercentage,

    #[error("no Codex token usage matched the active weekly quota window")]
    NoUsageInWindow,

    #[error("cannot price Codex models in the active weekly window: {models}")]
    UnpricedModels { models: String },

    #[error("no positive API-equivalent cost was available for the active weekly window")]
    NoPricedUsageInWindow,

    #[error("failed to load pricing data for the weekly value estimate: {message}")]
    Pricing { message: String },

    #[error("the weekly value calculation produced a non-finite result")]
    NonFiniteEstimate,
}

/// Errors returned by the explicit-window Codex value API.
#[derive(Debug, Error)]
pub enum CodexWeeklyValueWindowError {
    #[error("cannot estimate weekly value from an invalid provider window: {reason}")]
    InvalidWindow { reason: &'static str },

    #[error(transparent)]
    Estimate(#[from] CodexWeeklyValueError),
}

/// Load the newest provider-authoritative Codex weekly quota snapshot.
///
/// Pass an explicit Codex home to avoid process-global environment discovery.
/// The home must contain a `sessions` directory and is never replaced by a
/// fallback path. Passing `None` honors `CODEX_HOME` before `~/.codex`.
///
/// # Errors
///
/// Returns an error when the sessions directory or a usable weekly snapshot
/// cannot be found, a session file cannot be inspected or read, or the newest
/// snapshot is stale or malformed.
pub fn load_codex_weekly_quota(
    codex_home: Option<&Path>,
) -> Result<CodexWeeklyQuota, CodexQuotaError> {
    load_weekly_quota_from_home(codex_home)
}

/// Estimate the API-equivalent dollar value represented by the active Codex
/// weekly quota discovered from local session logs.
///
/// # Errors
///
/// Returns an error when the quota snapshot or matching usage cannot be read,
/// the used percentage is zero, any matched model cannot be priced, or pricing
/// data is unavailable.
pub fn estimate_codex_weekly_value(
    codex_home: Option<&Path>,
    offline: bool,
    strict_pricing: bool,
) -> Result<CodexWeeklyValueEstimate, CodexWeeklyValueError> {
    let quota = load_weekly_quota_from_home(codex_home)?;
    let pricing_db = PricingDb::try_load_quiet(offline, strict_pricing).map_err(|error| {
        CodexWeeklyValueError::Pricing {
            message: error.to_string(),
        }
    })?;
    estimate_codex_weekly_value_with_pricing(&quota, codex_home, &pricing_db)
}

/// Estimate Codex API-equivalent value against an explicit provider window.
///
/// Use this when the authoritative rate-limit response is newer than the
/// quota snapshot stored in local Codex session logs. Usage is read from the
/// exact timestamp interval and malformed matching logs fail closed.
///
/// # Errors
///
/// Returns an error when the window is invalid, matching usage cannot be read,
/// any matched model cannot be priced, or pricing data is unavailable.
pub fn estimate_codex_weekly_value_for_window(
    window: &CodexWeeklyValueWindow,
    codex_home: Option<&Path>,
    offline: bool,
    strict_pricing: bool,
) -> Result<CodexWeeklyValueEstimate, CodexWeeklyValueWindowError> {
    validate_window(window)?;
    let pricing_db = PricingDb::try_load_quiet(offline, strict_pricing).map_err(|error| {
        CodexWeeklyValueError::Pricing {
            message: error.to_string(),
        }
    })?;
    estimate_codex_weekly_value_for_window_with_pricing(window, codex_home, &pricing_db)
        .map_err(Into::into)
}

fn validate_window(window: &CodexWeeklyValueWindow) -> Result<(), CodexWeeklyValueWindowError> {
    if !window.used_pct.is_finite() || !(0.0..=100.0).contains(&window.used_pct) {
        return Err(CodexWeeklyValueWindowError::InvalidWindow {
            reason: "used percentage must be finite and between 0 and 100",
        });
    }
    if window.used_pct == 0.0 {
        return Err(CodexWeeklyValueWindowError::InvalidWindow {
            reason: "used percentage must be greater than zero",
        });
    }
    let duration = Duration::try_minutes(window.window_minutes).ok_or(
        CodexWeeklyValueWindowError::InvalidWindow {
            reason: "window length is outside the supported range",
        },
    )?;
    if duration <= Duration::zero() {
        return Err(CodexWeeklyValueWindowError::InvalidWindow {
            reason: "window length must be positive",
        });
    }
    let window_started_at = window.resets_at.checked_sub_signed(duration).ok_or(
        CodexWeeklyValueWindowError::InvalidWindow {
            reason: "window start is outside the supported timestamp range",
        },
    )?;
    if window.observed_at < window_started_at || window.observed_at >= window.resets_at {
        return Err(CodexWeeklyValueWindowError::InvalidWindow {
            reason: "observation must fall inside the active window",
        });
    }
    let now = Utc::now();
    if window.observed_at > now + Duration::minutes(5)
        || now - window.observed_at > Duration::hours(24)
    {
        return Err(CodexWeeklyValueWindowError::InvalidWindow {
            reason: "observation must describe the current provider window",
        });
    }
    Ok(())
}

pub(crate) fn estimate_codex_weekly_value_with_pricing(
    quota: &CodexWeeklyQuota,
    codex_home: Option<&Path>,
    pricing_db: &PricingDb,
) -> Result<CodexWeeklyValueEstimate, CodexWeeklyValueError> {
    estimate_codex_weekly_value_for_window_with_pricing(
        &CodexWeeklyValueWindow::from(quota),
        codex_home,
        pricing_db,
    )
}

fn estimate_codex_weekly_value_for_window_with_pricing(
    window: &CodexWeeklyValueWindow,
    codex_home: Option<&Path>,
    pricing_db: &PricingDb,
) -> Result<CodexWeeklyValueEstimate, CodexWeeklyValueError> {
    if window.used_pct <= 0.0 {
        return Err(CodexWeeklyValueError::ZeroUsagePercentage);
    }
    let duration = Duration::try_minutes(window.window_minutes)
        .ok_or(CodexWeeklyValueError::NonFiniteEstimate)?;
    let window_started_at = window
        .resets_at
        .checked_sub_signed(duration)
        .ok_or(CodexWeeklyValueError::NonFiniteEstimate)?;

    let usage = load_weekly_window_usage_from_home(
        window.observed_at,
        window_started_at,
        window.resets_at,
        codex_home,
    )?;
    let observed_tokens = usage.stats.total_tokens();
    if usage.valid_entries == 0 || observed_tokens <= 0 {
        return Err(CodexWeeklyValueError::NoUsageInWindow);
    }

    let mut unpriced_models: Vec<_> = usage
        .models
        .iter()
        .filter(|(model, stats)| !calculate_cost(stats, model, pricing_db).is_finite())
        .map(|(model, _)| model.clone())
        .collect();
    unpriced_models.sort();
    if !unpriced_models.is_empty() {
        return Err(CodexWeeklyValueError::UnpricedModels {
            models: unpriced_models.join(", "),
        });
    }

    let observed_cost_usd = sum_model_costs(&usage.models, pricing_db);
    if !observed_cost_usd.is_finite() || observed_cost_usd <= 0.0 {
        return Err(CodexWeeklyValueError::NoPricedUsageInWindow);
    }

    let scale = 100.0 / window.used_pct;
    let estimated_weekly_value_usd = observed_cost_usd * scale;
    let estimated_weekly_tokens = observed_tokens as f64 * scale;
    if !estimated_weekly_value_usd.is_finite() || !estimated_weekly_tokens.is_finite() {
        return Err(CodexWeeklyValueError::NonFiniteEstimate);
    }

    // API prices alone do not say how fast each model drains the plan quota:
    // GPT-6.3 Astra draws about a third as much per API dollar as other models.
    // Weight every model's cost by its quota rate so the observed burn converts
    // into each target model at that model's own rate.
    let observed_quota_cost: f64 = usage
        .models
        .iter()
        .map(|(model, stats)| calculate_cost(stats, model, pricing_db) * quota_weight(model))
        .sum();
    let weekly_quota_cost = observed_quota_cost * scale;
    if !weekly_quota_cost.is_finite() || weekly_quota_cost <= 0.0 {
        return Err(CodexWeeklyValueError::NonFiniteEstimate);
    }

    // Replay the exact same request mix at each model's standard rates.
    // Preserve long-context buckets but never reuse another model's recorded costs.
    let mut replay = usage.stats.clone();
    replay.recorded_cost_entries = 0;
    let equivalent = |model: &str| -> Result<Option<f64>, CodexWeeklyValueError> {
        let cost = calculate_cost(&replay, model, pricing_db) * quota_weight(model);
        if !cost.is_finite() || cost <= 0.0 {
            return Ok(None);
        }
        let tokens = observed_tokens as f64 * (weekly_quota_cost / cost);
        if !tokens.is_finite() {
            return Err(CodexWeeklyValueError::NonFiniteEstimate);
        }
        Ok(Some(tokens))
    };
    let astra_equivalent_weekly_tokens = equivalent("gpt-6.3-astra")?;
    let sol_equivalent_weekly_tokens = equivalent("gpt-6.2-sol")?;

    let mut model_estimates: Vec<_> = usage
        .models
        .keys()
        .map(|model| {
            let sample = usage.model_samples.get(model);
            CodexModelTokenEstimate {
                model: model.clone(),
                estimated_weekly_tokens: sample
                    .map(|sample| sample.tokens as f64 * 100.0 / sample.used_pct),
                sample_tokens: sample.map_or(0, |sample| sample.tokens),
                sample_used_pct: sample.map_or(0.0, |sample| sample.used_pct),
            }
        })
        .collect();
    model_estimates.sort_by(|a, b| a.model.cmp(&b.model));

    Ok(CodexWeeklyValueEstimate {
        observed_at: window.observed_at,
        window_started_at,
        resets_at: window.resets_at,
        used_pct: window.used_pct,
        observed_cost_usd,
        estimated_weekly_value_usd,
        observed_tokens,
        estimated_weekly_tokens,
        astra_equivalent_weekly_tokens,
        sol_equivalent_weekly_tokens,
        model_estimates,
        valid_entries: usage.valid_entries,
        dedup_skipped_entries: usage.dedup_skipped_entries,
    })
}

/// Share of the plan quota a model draws per standard API dollar, relative to
/// other Codex models. `OpenAI` includes about 3x as much GPT-6.3 Astra usage as
/// GPT-6.2 Astra at Standard speed while both keep the same API price
/// (<https://help.openai.com/en/articles/20001275>).
fn quota_weight(model: &str) -> f64 {
    if matches_openai_model(model, "gpt-6.3-astra") {
        1.0 / 3.0
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> CodexWeeklyValueWindow {
        let observed_at = Utc::now() - Duration::hours(1);
        CodexWeeklyValueWindow {
            observed_at,
            resets_at: observed_at + Duration::days(6),
            window_minutes: 10_080,
            used_pct: 25.0,
        }
    }

    #[test]
    fn explicit_window_rejects_extreme_duration_without_panicking() {
        let error = validate_window(&CodexWeeklyValueWindow {
            window_minutes: i64::MAX,
            ..window()
        })
        .unwrap_err();

        assert!(matches!(
            error,
            CodexWeeklyValueWindowError::InvalidWindow { .. }
        ));
    }

    #[test]
    fn explicit_window_rejects_invalid_percentages() {
        for used_pct in [-1.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let error = validate_window(&CodexWeeklyValueWindow {
                used_pct,
                ..window()
            })
            .unwrap_err();
            assert!(matches!(
                error,
                CodexWeeklyValueWindowError::InvalidWindow { .. }
            ));
        }
    }

    #[test]
    fn weekly_sol_conversion_accounts_for_astra_63_quota_rate() {
        use crate::source::{CodexQuotaStatus, CodexWeeklyQuota};

        let quota = CodexWeeklyQuota {
            observed_at: "2026-08-22T00:00:00Z".parse().unwrap(),
            resets_at: "2026-08-27T00:00:00Z".parse().unwrap(),
            estimated_depletion_at: None,
            window_minutes: 10_080,
            used_pct: 20.0,
            remaining_pct: 80.0,
            projected_pct_at_reset: 20.0,
            status: CodexQuotaStatus::OnTrack,
        };
        // Same API price for both Astra versions; Sol costs a quarter of it.
        // Only GPT-6.3 Astra gets the larger included quota, so observed
        // GPT-6.2 Astra burn converts into three times as many 6.3 tokens.
        for (astra, astra_63_per_observed, sol_per_observed) in [
            ("gpt-6.3-astra", 1.0, 4.0 / 3.0),
            ("gpt-6.2-astra", 3.0, 4.0),
        ] {
            let home = tempfile::tempdir().unwrap();
            std::fs::create_dir(home.path().join("sessions")).unwrap();
            let line = serde_json::json!({
                "timestamp": "2026-08-21T01:00:00Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count", "model": astra,
                    "info": {
                        "total_token_usage": {"input_tokens": 100_000, "cached_input_tokens": 90_000, "output_tokens": 1_000, "reasoning_output_tokens": 0, "total_tokens": 101_000},
                        "last_token_usage": {"input_tokens": 100_000, "cached_input_tokens": 90_000, "output_tokens": 1_000, "reasoning_output_tokens": 0, "total_tokens": 101_000}
                    }
                }
            });
            std::fs::write(home.path().join("sessions/astra.jsonl"), line.to_string()).unwrap();
            let estimate = estimate_codex_weekly_value_with_pricing(
                &quota,
                Some(home.path()),
                &PricingDb::default(),
            )
            .unwrap();
            let astra_tokens = estimate.astra_equivalent_weekly_tokens.unwrap();
            let sol_tokens = estimate.sol_equivalent_weekly_tokens.unwrap();
            let observed = estimate.estimated_weekly_tokens;
            assert!(
                (astra_tokens / observed - astra_63_per_observed).abs() < 1e-9,
                "{astra}: {astra_tokens} / {observed}"
            );
            assert!(
                (sol_tokens / observed - sol_per_observed).abs() < 1e-9,
                "{astra}: {sol_tokens} / {observed}"
            );
        }
    }
}
