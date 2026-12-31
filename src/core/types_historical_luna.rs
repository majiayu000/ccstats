use super::RawEntry;
use serde::{Deserialize, Serialize};

/// Standard-rate token subset for one documented historical pricing window.
/// Keep this separate from totals so period aggregation cannot erase the date.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HistoricalLunaTokens {
    pub(crate) input: i64,
    pub(crate) output: i64,
    pub(crate) cache_read: i64,
}

impl HistoricalLunaTokens {
    pub(super) fn add(&mut self, other: &Self) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
    }

    pub(super) fn saturating_sub(self, other: &Self) -> Self {
        Self {
            input: self.input.saturating_sub(other.input).max(0),
            output: self.output.saturating_sub(other.output).max(0),
            cache_read: self.cache_read.saturating_sub(other.cache_read).max(0),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl HistoricalLunaTokens {
    pub(super) fn from_entry(entry: &RawEntry, prompt_tokens: i64, call_count: i64) -> Self {
        // The July 30, 2026 announcement does not give an exact effective
        // instant. Limit the dated estimate to the documented July period
        // from the July 9 public launch through July 29 UTC, exact model, standard short single requests,
        // and the documented input/output/cache-read components only.
        // Unknown dates, transition day, long contexts and cache writes use
        // the ordinary pricing path instead of inferring historical rates.
        if entry.model == "gpt-5.6-luna"
            && call_count == 1
            && prompt_tokens <= 272_000
            && entry.cache_creation == 0
            && entry.input_tokens >= 0
            && entry.output_tokens >= 0
            && entry.reasoning_tokens >= 0
            && entry.cache_read >= 0
            && entry
                .timestamp
                .parse::<jiff::Timestamp>()
                .is_ok_and(|timestamp| {
                    let date = timestamp.to_zoned(jiff::tz::TimeZone::UTC).date();
                    date.year() == 2026 && date.month() == 7 && (9..30).contains(&date.day())
                })
        {
            return Self {
                input: entry.input_tokens,
                output: entry.output_tokens.saturating_add(entry.reasoning_tokens),
                cache_read: entry.cache_read,
            };
        }
        Self::default()
    }
}
