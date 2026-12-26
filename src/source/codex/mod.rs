//! `OpenAI` Codex CLI data source
//!
//! Parses JSONL logs from ~/.codex/sessions/ directory.
//! Codex log format uses cumulative token counts that need delta computation.

mod archive_copies;
mod config;
mod object_payload;
mod parser;
mod quota;
mod quota_value;

pub(crate) use archive_copies::filter_report_files as filter_codex_report_files;
pub(crate) use config::{CodexScope, CodexSource};
pub use quota::{CodexQuotaError, CodexQuotaStatus, CodexWeeklyQuota};
pub(crate) use quota::{
    CodexQuotaObservation, load_weekly_quota_from_home, load_weekly_quota_observation,
};
pub(crate) use quota_value::load_weekly_window_usage_from_home;
