//! A Claude advisor is priced independently, but belongs to a single message.
use super::RawEntry;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AdvisorUsage {
    pub(crate) model: String,
    pub(crate) input: i64,
    pub(crate) output: i64,
    pub(crate) cache_read: i64,
    pub(crate) cache_write: i64,
    pub(crate) cache_write_1h: i64,
    pub(crate) reasoning: i64,
}

/// Split only at the aggregation boundary, after selecting completed messages
/// and reconciling gateway copies. Raw turn, diagnostic and dedup counts stay
/// on the original records. Drain so projecting filtered sessions is idempotent.
pub(crate) fn model_entries(entries: Vec<RawEntry>) -> Vec<RawEntry> {
    model_entries_for(entries, None)
}

/// A catalog model filter may hide the executor. In that case only the first
/// matching advisor carries the original record count in the filtered view.
pub(crate) fn model_entries_for(mut entries: Vec<RawEntry>, model: Option<&str>) -> Vec<RawEntry> {
    for i in 0..entries.len() {
        let mut needs_record = model.is_some_and(|name| name != entries[i].model);
        let Some(details) = &mut entries[i].claude_diagnostics else {
            continue;
        };
        for usage in std::mem::take(&mut details.advisors) {
            let mut component = entries[i].clone();
            component.model = usage.model;
            component.input_tokens = usage.input;
            component.output_tokens = usage.output;
            component.cache_read = usage.cache_read;
            component.cache_creation = usage.cache_write;
            component.cache_creation_1h = usage.cache_write_1h;
            component.reasoning_tokens = usage.reasoning;
            component.response = None;
            component.reported_total_tokens = None;
            component.recorded_cost_usd = None;
            component.api_equivalent_priced_tokens = 0;
            component.api_equivalent_coverage_tokens = 0;
            let selected = needs_record && model == Some(component.model.as_str());
            component.call_count = i64::from(selected);
            needs_record &= !selected;
            entries.push(component);
        }
    }
    entries
}
