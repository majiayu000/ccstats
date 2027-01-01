//! Claude Code data source configuration
//!
//! Defines the `ClaudeSource` implementation of the Source trait.

use std::path::{Path, PathBuf};

use crate::source::{Capabilities, ParseOutput, Source};
use crate::utils::Timezone;

use super::parser::{
    find_claude_files, parse_claude_file_with_debug, parse_claude_file_with_diagnostics,
};
use super::tool_parser::parse_tool_calls;

/// Claude data source
pub(crate) struct ClaudeSource {
    accounting_diagnostics: bool,
    partition: std::sync::OnceLock<String>,
}

impl ClaudeSource {
    pub(crate) fn new() -> Self {
        Self {
            accounting_diagnostics: false,
            partition: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn with_accounting_diagnostics() -> Self {
        Self {
            accounting_diagnostics: true,
            ..Self::new()
        }
    }

    fn partition_for(&self, base: &str) -> &str {
        self.partition.get_or_init(|| {
            // Cache keys already contain the absolute file path. Root depth
            // distinguishes overlapping config roots without storing another path.
            let depth = agent_sessions::Roots::from_env_for(agent_sessions::Agent::ClaudeCode)
                .ok()
                .and_then(|roots| roots.claude)
                .and_then(|root| std::path::absolute(root).ok())
                .map_or(0, |root| root.components().count());
            format!("{base}:project-v2:{depth}")
        })
    }
}

impl Default for ClaudeSource {
    fn default() -> Self {
        Self::new()
    }
}

impl Source for ClaudeSource {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn display_name(&self) -> &'static str {
        "Claude Code"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["cc"]
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            has_projects: true,
            has_billing_blocks: true,
            has_reasoning_tokens: false,
            has_cache_creation: true,
            has_cache_read: true,
            needs_dedup: true,
            has_tool_calls: true,
            has_endpoints: true,
            has_response_timing: true,
        }
    }

    fn setup_hint(&self) -> &'static str {
        "Run Claude Code once or set CLAUDE_CONFIG_DIR to its config root"
    }

    fn cache_policy(&self) -> crate::source::CachePolicy {
        if super::gateway::id().is_some() {
            crate::source::CachePolicy::None
        } else {
            crate::source::CachePolicy::PerFile
        }
    }

    fn finalize_entries(&self, entries: Vec<crate::core::RawEntry>) -> Vec<crate::core::RawEntry> {
        super::gateway::finalize(entries)
    }

    fn cache_partition(&self) -> &str {
        static BASE: std::sync::LazyLock<String> =
            std::sync::LazyLock::new(|| format!("{}:diagnose-v1", agent_sessions::VERSION));
        static DETAILS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            format!("{}:diagnose-v1:details-v1", agent_sessions::VERSION)
        });
        if self.accounting_diagnostics {
            self.partition_for(&DETAILS)
        } else {
            self.partition_for(&BASE)
        }
    }

    fn diagnose(&self) -> crate::source::SourceDiagnostic {
        crate::source::session_reader::diagnose(agent_sessions::Agent::ClaudeCode)
    }

    fn find_files(&self) -> (Vec<PathBuf>, usize) {
        crate::source::session_reader::discover(agent_sessions::Agent::ClaudeCode)
    }

    fn parse_file(&self, path: &Path, timezone: Timezone, debug: bool) -> ParseOutput {
        if self.accounting_diagnostics {
            parse_claude_file_with_diagnostics(path, timezone, debug)
        } else {
            parse_claude_file_with_debug(path, timezone, debug)
        }
    }

    fn parse_file_with_quality(
        &self,
        path: &Path,
        timezone: Timezone,
    ) -> (ParseOutput, usize, usize) {
        super::parser::parse_file_with_quality(path, timezone, false, self.accounting_diagnostics)
    }

    fn find_tool_call_files(&self) -> Vec<PathBuf> {
        find_claude_files()
    }

    fn parse_tool_call_file(&self, path: &Path, timezone: Timezone) -> Vec<crate::core::ToolCall> {
        parse_tool_calls(path, timezone)
    }
}
