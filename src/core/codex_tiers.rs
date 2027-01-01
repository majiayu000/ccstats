//! Recorded Codex request settings, independent of price and speed estimates.
use super::Stats;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CodexTier {
    #[default]
    Unknown,
    Default,
    Priority,
    Fast,
    Standard,
    Flex,
    Ultrafast,
    Conflict,
}

impl CodexTier {
    pub(crate) fn merge(self, other: Self) -> Self {
        // A conflict must stay unknown even if a third copy has a marker.
        match (self, other) {
            (Self::Unknown, tier) | (tier, Self::Unknown) => tier,
            (a, b) if a == b => a,
            _ => Self::Conflict,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize)]
pub(crate) struct TierUsage {
    input_tokens: i64,
    output_tokens: i64,
    cache_creation_tokens: i64,
    cache_creation_1h_tokens: i64,
    cache_read_tokens: i64,
    reasoning_tokens: i64,
    total_tokens: i64,
    requests: i64,
}

impl TierUsage {
    pub(super) fn add(&mut self, other: Self) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_creation_tokens = self
            .cache_creation_tokens
            .saturating_add(other.cache_creation_tokens);
        self.cache_creation_1h_tokens = self
            .cache_creation_1h_tokens
            .saturating_add(other.cache_creation_1h_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(other.cache_read_tokens);
        self.reasoning_tokens = self.reasoning_tokens.saturating_add(other.reasoning_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
        self.requests = self.requests.saturating_add(other.requests);
    }
}

/// Keep the common one-request case inline. A single tier needs no
/// extra counters: its values are exactly those of the parent stats.
#[derive(Debug, Default, Clone)]
pub(crate) enum TierStats {
    #[default]
    None,
    Single(CodexTier),
    Split(BTreeMap<CodexTier, TierUsage>),
}

impl From<Option<CodexTier>> for TierStats {
    fn from(tier: Option<CodexTier>) -> Self {
        match tier {
            None => Self::None,
            Some(CodexTier::Conflict) => Self::Single(CodexTier::Unknown),
            Some(tier) => Self::Single(tier),
        }
    }
}

impl Stats {
    fn tier_usage(&self) -> TierUsage {
        TierUsage {
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            cache_creation_tokens: self.cache_creation,
            cache_creation_1h_tokens: self.cache_creation_1h,
            cache_read_tokens: self.cache_read,
            reasoning_tokens: self.reasoning_tokens,
            total_tokens: self.total_tokens(),
            requests: self.count,
        }
    }

    // Merge before totals change. Avoid reporting a partial breakdown
    // if any contributing records came from a different source.
    pub(super) fn merge_codex_tiers(&mut self, other: &Self) {
        use TierStats::{None, Single, Split};
        if other.records == 0 {
            return;
        }
        if self.records == 0 {
            self.codex_tiers.clone_from(&other.codex_tiers);
            return;
        }
        match (&self.codex_tiers, &other.codex_tiers) {
            (None, _) | (_, None) => {
                self.codex_tiers = None;
                return;
            }
            (Single(a), Single(b)) if a == b => return,
            (Single(t), _) => self.codex_tiers = Split(BTreeMap::from([(*t, self.tier_usage())])),
            (Split(_), _) => {}
        }
        if let Split(rows) = &mut self.codex_tiers {
            match &other.codex_tiers {
                Single(t) => rows.entry(*t).or_default().add(other.tier_usage()),
                Split(other_rows) => {
                    for (&tier, &usage) in other_rows {
                        rows.entry(tier).or_default().add(usage);
                    }
                }
                None => {}
            }
        }
    }

    pub(crate) fn attach_codex_tiers(&self, model: &mut serde_json::Value) {
        let row = |tier: &CodexTier, usage: &TierUsage| {
            let mut v = serde_json::json!(usage);
            v["service_tier"] = serde_json::json!(tier);
            v
        };
        model["tier_breakdowns"] = serde_json::Value::Array(match &self.codex_tiers {
            TierStats::None => return,
            TierStats::Single(tier) => vec![row(tier, &self.tier_usage())],
            TierStats::Split(rows) => rows.iter().map(|(tier, usage)| row(tier, usage)).collect(),
        });
    }
}
