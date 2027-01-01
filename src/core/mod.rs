//! Core module - shared types and logic for all data sources

mod advisor;
mod aggregator;
#[cfg(test)]
mod aggregator_endpoint_tests;
#[cfg(test)]
mod aggregator_session_tests;
#[cfg(test)]
mod all_source_provenance_tests;
mod dedup;
mod tool_aggregator;
mod tool_types;
mod types;

pub(crate) use advisor::{AdvisorUsage, model_entries, model_entries_for};
pub(crate) use aggregator::{
    aggregate_blocks, aggregate_by_endpoint, aggregate_daily, aggregate_projects,
    aggregate_sessions, aggregate_sessions_map, format_project_name, merge_day_stats,
    select_active_block,
};
pub(crate) use dedup::{DedupAccumulator, source_wide_message_id};
pub(crate) use tool_aggregator::aggregate_tools;
#[cfg(test)]
pub(crate) use tool_types::ToolStats;
pub(crate) use tool_types::{ToolCall, ToolCallIdentity, ToolSummary};
pub(crate) use types::{
    BlockStats, ClaudeDiagnostics, CostKind, CostTokens, DataQuality, DateFilter, DayStats,
    Endpoint, EndpointStats, LoadResult, ProjectStats, RawEntry, ResponseTiming, SessionStats,
    SpeedSamples, Stats, apply_real_token_totals_for_all_source,
};
