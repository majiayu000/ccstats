use serde::{Deserialize, Serialize};

/// Error counts for the shared input scan. Each known error belongs to one category.
/// Claude Code currently classifies record and read errors; errors without a known
/// category (including other sources' parse errors) remain unclassified.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanErrorCounts {
    /// Errors attributed to individual usage records.
    pub record_errors: usize,
    /// File open or stream I/O failures.
    pub read_errors: usize,
    /// Source file discovery failures.
    pub discovery_errors: usize,
    /// Errors not classified by the source.
    pub unclassified_errors: usize,
}

use super::{
    MultiCostSummary, MultiSummaryOptions, SdkError, summarize_cost_ranges_with_scan_quality,
};

/// Summarize multiple local token usage ranges while reusing source and pricing work.
///
/// Summaries follow the order of `options.ranges`. Grok resolves relative ranges
/// against one observation time and reconciles each range against a shared
/// snapshot of turn and request records. Discovery and parse error counts from
/// the shared scan are repeated in each summary; do not add them across ranges.
///
/// # Errors
///
/// Returns an error when no ranges are requested, when the source or timezone is
/// invalid, or when any explicit date or timestamp range is reversed.
pub fn summarize_cost_ranges(options: MultiSummaryOptions) -> Result<MultiCostSummary, SdkError> {
    summarize_cost_ranges_with_scan_quality(options).map(|(summary, _)| summary)
}

pub(super) fn grok_unclassified(summary: MultiCostSummary) -> (MultiCostSummary, ScanErrorCounts) {
    let errors = summary
        .summaries
        .first()
        .map_or(0, |s| s.parse_error_entries);
    (
        summary,
        ScanErrorCounts {
            unclassified_errors: errors,
            ..Default::default()
        },
    )
}
