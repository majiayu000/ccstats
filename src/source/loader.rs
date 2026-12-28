//! Unified data loader for all sources

mod entries;

use rayon::prelude::*;
use std::collections::HashMap;
use std::time::Instant;

use crate::consts::DATE_FORMAT;
use crate::core::{
    BlockStats, DateFilter, DedupAccumulator, EndpointStats, LoadResult, ProjectStats, RawEntry,
    SessionStats, aggregate_blocks, aggregate_by_endpoint, aggregate_daily, aggregate_projects,
    aggregate_sessions, aggregate_sessions_map, merge_day_stats,
};
use crate::source::Source;
use crate::utils::{Timezone, epoch_millis};
use jiff::Timestamp;
#[cfg(test)]
use jiff::civil::Date;

/// Load data from a source
pub(super) struct DataLoader<'a> {
    source: &'a dyn Source,
    quiet: bool,
    debug: bool,
    cancelled: Option<&'a (dyn Fn() -> bool + Sync)>,
}

impl<'a> DataLoader<'a> {
    pub(super) fn new(source: &'a dyn Source, quiet: bool, debug: bool) -> Self {
        Self {
            source,
            quiet,
            debug,
            cancelled: None,
        }
    }

    pub(super) fn with_cancellation(mut self, cancelled: &'a (dyn Fn() -> bool + Sync)) -> Self {
        self.cancelled = Some(cancelled);
        self
    }

    #[cfg(test)]
    fn parse_date_fast(date_str: &str) -> Option<Date> {
        let (year, month, day) = Self::parse_date_parts_fast(date_str)?;
        jiff::civil::Date::new(
            year.try_into().ok()?,
            month.try_into().ok()?,
            day.try_into().ok()?,
        )
        .ok()
    }

    fn parse_digit(byte: u8) -> Option<u32> {
        let n = byte.checked_sub(b'0')?;
        if n <= 9 { Some(u32::from(n)) } else { None }
    }

    fn parse_date_parts_fast(date_str: &str) -> Option<(i32, u32, u32)> {
        let bytes = date_str.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }

        let year = (Self::parse_digit(bytes[0])? as i32) * 1000
            + (Self::parse_digit(bytes[1])? as i32) * 100
            + (Self::parse_digit(bytes[2])? as i32) * 10
            + (Self::parse_digit(bytes[3])? as i32);
        let month = Self::parse_digit(bytes[5])? * 10 + Self::parse_digit(bytes[6])?;
        let day = Self::parse_digit(bytes[8])? * 10 + Self::parse_digit(bytes[9])?;

        if !Self::is_valid_ymd_parts(year, month, day) {
            return None;
        }
        Some((year, month, day))
    }

    fn is_valid_ymd_parts(year: i32, month: u32, day: u32) -> bool {
        if month == 0 || month > 12 || day == 0 {
            return false;
        }

        let max_day = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if Self::is_leap_year(year) => 29,
            2 => 28,
            _ => 0,
        };
        day <= max_day
    }

    fn is_leap_year(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
    }

    fn date_str_in_filter(date_str: &str, since: Option<&str>, until: Option<&str>) -> bool {
        if let Some(since) = since
            && date_str < since
        {
            return false;
        }
        if let Some(until) = until
            && date_str > until
        {
            return false;
        }
        true
    }

    pub(super) fn filter_entries(
        entries: Vec<RawEntry>,
        filter: &DateFilter,
        timezone: Timezone,
    ) -> Vec<RawEntry> {
        let since_key = filter
            .since
            .map(|date| date.strftime(DATE_FORMAT).to_string());
        let until_key = filter
            .until
            .map(|date| date.strftime(DATE_FORMAT).to_string());
        let since_key = since_key.as_deref();
        let until_key = until_key.as_deref();

        let mut filtered = Vec::new();
        for mut entry in entries {
            if filter.has_timestamp_range() {
                if entry.timestamp_ms == 0 {
                    let Ok(utc_dt) = entry.timestamp.parse::<Timestamp>() else {
                        continue;
                    };
                    entry.timestamp_ms = epoch_millis(utc_dt);
                }
                if !filter.contains_entry_timestamp(&entry.timestamp, entry.timestamp_ms) {
                    continue;
                }
                if Self::parse_date_parts_fast(&entry.date_str).is_none() {
                    let Some(utc_dt) = jiff::Timestamp::from_millisecond(entry.timestamp_ms).ok()
                    else {
                        continue;
                    };
                    entry.date_str = timezone
                        .to_fixed_offset(utc_dt)
                        .date()
                        .strftime(DATE_FORMAT)
                        .to_string();
                }
                filtered.push(entry);
                continue;
            }
            if Self::parse_date_parts_fast(&entry.date_str).is_some() {
                if Self::date_str_in_filter(&entry.date_str, since_key, until_key) {
                    filtered.push(entry);
                }
                continue;
            }

            if let Ok(utc_dt) = entry.timestamp.parse::<Timestamp>() {
                let local_dt = timezone.to_fixed_offset(utc_dt);
                let date = local_dt.date();
                if filter.contains(date) {
                    entry.date_str = date.strftime(DATE_FORMAT).to_string();
                    entry.timestamp_ms = epoch_millis(utc_dt);
                    filtered.push(entry);
                }
            }
        }
        filtered
    }

    /// Parallel file processing pipeline: discover → parse → filter → aggregate → reduce.
    /// Extracts the common pattern shared by all incremental loaders.
    fn par_process<T, F, I, R>(
        &self,
        filter: &DateFilter,
        timezone: Timezone,
        per_file: F,
        init: I,
        reduce: R,
    ) -> Option<(T, usize)>
    where
        T: Send,
        F: Fn(Vec<RawEntry>) -> T + Send + Sync,
        I: Fn() -> T + Send + Sync,
        R: Fn(T, T) -> T + Send + Sync,
    {
        let discovery_start = Instant::now();
        let (files, discovery_errors) = self.source.find_files_for_filter(filter, timezone);
        let discovery_ms = discovery_start.elapsed().as_secs_f64() * 1000.0;

        if files.is_empty() && discovery_errors == 0 {
            return None;
        }

        if !self.quiet || self.debug {
            eprintln!(
                "Scanning {} {} files... ({:.2}ms)",
                files.len(),
                self.source.display_name(),
                discovery_ms
            );
        }

        let file_count = files.len();
        let cached_before = self.source.cached_file_count();
        let parse_start = Instant::now();
        let (result, errors) = files
            .par_iter()
            .map(|path| {
                if self.cancelled.is_some_and(|cancelled| cancelled()) {
                    return (init(), 0);
                }
                let parsed = if discovery_errors == 0 {
                    super::cache::parse_cached(self.source, path, filter, timezone, self.debug)
                } else {
                    // Keep partial reports readable without replacing cached facts.
                    let parsed = self.source.parse_file(path, timezone, self.debug);
                    super::ParseOutput {
                        entries: Self::filter_entries(parsed.entries, filter, timezone),
                        errors: parsed.errors,
                    }
                };
                (per_file(parsed.entries), parsed.errors)
            })
            .reduce(
                || (init(), 0usize),
                |(acc, acc_errors), (partial, partial_errors)| {
                    (reduce(acc, partial), acc_errors + partial_errors)
                },
            );
        let parse_ms = parse_start.elapsed().as_secs_f64() * 1000.0;

        if !self.quiet || self.debug {
            let cached = self
                .source
                .cached_file_count()
                .saturating_sub(cached_before);
            let missed = file_count.saturating_sub(cached);
            eprintln!(
                "Processed {file_count} files ({cached} cache hit, {missed} cache miss), filtered and merged ({parse_ms:.2}ms)"
            );
            if errors > 0 {
                eprintln!("Warning: skipped malformed records or entire files. Errors: {errors}");
            }
        }

        Some((result, errors + discovery_errors))
    }

    /// Load and deduplicate entries incrementally to avoid buffering all raw records in memory.
    pub(super) fn load_deduped_entries_incremental(
        &self,
        filter: &DateFilter,
        timezone: Timezone,
    ) -> (Vec<RawEntry>, i64, usize) {
        let result = self.par_process(
            filter,
            timezone,
            |filtered| {
                let mut partial = DedupAccumulator::new();
                partial.extend(filtered);
                partial
            },
            DedupAccumulator::new,
            |mut acc, partial| {
                acc.merge(partial);
                acc
            },
        );

        match result {
            Some((accumulator, parse_errors)) => {
                let (entries, skipped) = accumulator.finalize();
                (self.source.finalize_entries(entries), skipped, parse_errors)
            }
            None => (Vec::new(), 0, 0),
        }
    }

    fn load_daily_incremental(&self, filter: &DateFilter, timezone: Timezone) -> LoadResult {
        let load_start = Instant::now();

        let result = self.par_process(
            filter,
            timezone,
            aggregate_daily,
            HashMap::new,
            |mut acc, partial| {
                merge_day_stats(&mut acc, partial);
                acc
            },
        );

        let Some((day_stats, parse_errors)) = result else {
            return LoadResult::default();
        };

        let valid: i64 = day_stats.values().map(|day| day.stats.records).sum();
        if self.debug && !self.quiet {
            eprintln!("[DEBUG] Processed {} entries, {} skipped", valid, 0);
            eprintln!("[DEBUG] Days with data: {}", day_stats.len());
        }

        let elapsed_ms = load_start.elapsed().as_secs_f64() * 1000.0;
        LoadResult {
            day_stats,
            skipped: 0,
            valid,
            parse_errors,
            elapsed_ms,
        }
    }

    fn merge_session_stats(into: &mut SessionStats, incoming: SessionStats) {
        let SessionStats {
            session_key,
            project_path,
            first_timestamp,
            last_timestamp,
            stats,
            models,
            speed,
            ..
        } = incoming;

        if into.session_key.is_empty() && !session_key.is_empty() {
            into.session_key = session_key;
        }
        if first_timestamp < into.first_timestamp {
            into.first_timestamp = first_timestamp;
        }
        if last_timestamp > into.last_timestamp {
            into.last_timestamp = last_timestamp;
        }
        into.stats.add(&stats);
        for (model, stats) in models {
            into.models.entry(model).or_default().add(&stats);
        }
        into.speed.merge(speed);
        if into.project_path.is_empty() && !project_path.is_empty() {
            into.project_path = project_path;
        }
    }

    fn load_sessions_incremental(
        &self,
        filter: &DateFilter,
        timezone: Timezone,
    ) -> Vec<SessionStats> {
        let result = self.par_process(
            filter,
            timezone,
            aggregate_sessions_map,
            HashMap::<String, SessionStats>::new,
            |mut acc, partial| {
                for (session_key, session) in partial {
                    if let Some(existing) = acc.get_mut(&session_key) {
                        Self::merge_session_stats(existing, session);
                    } else {
                        acc.insert(session_key, session);
                    }
                }
                acc
            },
        );

        match result {
            Some((merged, _)) => merged.into_values().collect(),
            None => Vec::new(),
        }
    }

    /// Load and aggregate daily stats
    fn load_daily(&self, filter: &DateFilter, timezone: Timezone) -> LoadResult {
        if !self.source.capabilities().needs_dedup {
            return self.load_daily_incremental(filter, timezone);
        }

        let load_start = Instant::now();
        let (final_entries, skipped, parse_errors) =
            self.load_deduped_entries_incremental(filter, timezone);
        if final_entries.is_empty() {
            return LoadResult {
                parse_errors,
                skipped,
                elapsed_ms: load_start.elapsed().as_secs_f64() * 1000.0,
                ..LoadResult::default()
            };
        }
        let agg_start = Instant::now();
        let valid = final_entries.len() as i64;
        let day_stats = aggregate_daily(final_entries);
        let agg_ms = agg_start.elapsed().as_secs_f64() * 1000.0;
        if !self.quiet {
            if skipped > 0 {
                eprintln!("Deduplicated {skipped} entries, aggregated ({agg_ms:.2}ms)");
            } else {
                eprintln!("Aggregated ({agg_ms:.2}ms)");
            }
        }
        if self.debug && !self.quiet {
            eprintln!("[DEBUG] Processed {valid} entries, {skipped} skipped");
            eprintln!("[DEBUG] Days with data: {}", day_stats.len());
        }

        let elapsed_ms = load_start.elapsed().as_secs_f64() * 1000.0;

        LoadResult {
            day_stats,
            skipped,
            valid,
            parse_errors,
            elapsed_ms,
        }
    }

    /// Load session stats
    fn load_sessions(&self, filter: &DateFilter, timezone: Timezone) -> Vec<SessionStats> {
        if !self.source.capabilities().needs_dedup {
            return self.load_sessions_incremental(filter, timezone);
        }

        let (final_entries, skipped, _) = self.load_deduped_entries_incremental(filter, timezone);
        if final_entries.is_empty() {
            return Vec::new();
        }

        let sessions = aggregate_sessions(final_entries);

        if !self.quiet {
            if skipped > 0 {
                eprintln!(
                    "Found {} sessions after deduplicating {} entries",
                    sessions.len(),
                    skipped
                );
            } else {
                eprintln!("Found {} sessions", sessions.len());
            }
        }

        sessions
    }

    /// Load project stats (only for sources that support it)
    fn load_projects(&self, filter: &DateFilter, timezone: Timezone) -> Vec<ProjectStats> {
        if !self.source.capabilities().has_projects {
            return Vec::new();
        }

        let sessions = self.load_sessions(filter, timezone);
        let projects = aggregate_projects(sessions);

        if !self.quiet {
            eprintln!("Aggregated into {} projects", projects.len());
        }

        projects
    }

    /// Load per-endpoint stats (native vs proxy). Only for sources that
    /// populate the endpoint field (Claude); others return empty.
    pub(super) fn load_endpoints(
        &self,
        filter: &DateFilter,
        timezone: Timezone,
    ) -> Vec<EndpointStats> {
        if !self.source.capabilities().has_endpoints {
            return Vec::new();
        }
        let (final_entries, _skipped, _) = self.load_deduped_entries_incremental(filter, timezone);
        if final_entries.is_empty() {
            return Vec::new();
        }
        aggregate_by_endpoint(final_entries)
    }

    /// Load block stats (only for sources that support it)
    fn load_blocks(&self, filter: &DateFilter, timezone: Timezone) -> Vec<BlockStats> {
        if !self.source.capabilities().has_billing_blocks {
            return Vec::new();
        }

        let (final_entries, skipped) = if self.source.capabilities().needs_dedup {
            let (entries, skipped, _) = self.load_deduped_entries_incremental(filter, timezone);
            (entries, skipped)
        } else {
            match self.par_process(
                filter,
                timezone,
                |filtered| filtered,
                Vec::new,
                |mut acc, partial| {
                    acc.extend(partial);
                    acc
                },
            ) {
                Some((entries, _)) => (entries, 0),
                None => return Vec::new(),
            }
        };
        if final_entries.is_empty() {
            return Vec::new();
        }

        let blocks = aggregate_blocks(final_entries, timezone);

        if !self.quiet {
            if skipped > 0 {
                eprintln!(
                    "Found {} estimated session windows after deduplicating {} entries",
                    blocks.len(),
                    skipped
                );
            } else {
                eprintln!("Found {} estimated session windows", blocks.len());
            }
        }

        blocks
    }
}

/// Convenience function to load daily stats for a source
pub(crate) fn load_daily(
    source: &dyn Source,
    filter: &DateFilter,
    timezone: Timezone,
    quiet: bool,
    debug: bool,
) -> LoadResult {
    let loader = DataLoader::new(source, quiet, debug);
    loader.load_daily(filter, timezone)
}

/// Convenience function to load sessions for a source
pub(crate) fn load_sessions(
    source: &dyn Source,
    filter: &DateFilter,
    timezone: Timezone,
    quiet: bool,
) -> Vec<SessionStats> {
    let loader = DataLoader::new(source, quiet, false);
    loader.load_sessions(filter, timezone)
}

/// Convenience function to load projects for a source
pub(crate) fn load_projects(
    source: &dyn Source,
    filter: &DateFilter,
    timezone: Timezone,
    quiet: bool,
) -> Vec<ProjectStats> {
    let loader = DataLoader::new(source, quiet, false);
    loader.load_projects(filter, timezone)
}

/// Convenience function to load blocks for a source
pub(crate) fn load_blocks(
    source: &dyn Source,
    filter: &DateFilter,
    timezone: Timezone,
    quiet: bool,
) -> Vec<BlockStats> {
    let loader = DataLoader::new(source, quiet, false);
    loader.load_blocks(filter, timezone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Stats;

    fn make_entry(date_str: &str, model: &str, input: i64) -> RawEntry {
        RawEntry {
            agent_version: None,
            claude_diagnostics: None,
            response: None,
            timestamp: format!("{date_str}T12:00:00Z"),
            timestamp_ms: 0,
            date_str: date_str.to_string(),
            message_id: None,
            session_key: "s1".to_string(),
            session_id: "s1".to_string(),
            project_path: String::new(),
            model: model.to_string(),
            input_tokens: input,
            output_tokens: 0,
            cache_creation: 0,
            cache_creation_1h: 0,
            cache_read: 0,
            reasoning_tokens: 0,
            stop_reason: Some("end_turn".to_string()),
            cost_kind: crate::core::CostKind::Real,
            endpoint: crate::core::Endpoint::Unknown,
            call_count: 1,
            reported_total_tokens: None,
            recorded_cost_usd: None,
            api_equivalent_priced_tokens: 0,
            api_equivalent_coverage_tokens: 0,
        }
    }

    fn tz() -> Timezone {
        Timezone::parse(None).unwrap()
    }

    // ========================================================================
    // filter_entries
    // ========================================================================

    #[test]
    fn filter_entries_no_filter_passes_all() {
        let entries = vec![
            make_entry("2025-01-01", "m", 10),
            make_entry("2025-06-15", "m", 20),
        ];
        let filter = DateFilter::new(None, None);
        let result = DataLoader::filter_entries(entries, &filter, tz());
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn filter_entries_since_excludes_earlier() {
        let entries = vec![
            make_entry("2025-01-01", "m", 10),
            make_entry("2025-03-01", "m", 20),
            make_entry("2025-06-01", "m", 30),
        ];
        let since = jiff::civil::Date::new(2025, 3, 1).ok();
        let filter = DateFilter::new(since, None);
        let result = DataLoader::filter_entries(entries, &filter, tz());
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].input_tokens, 20);
        assert_eq!(result[1].input_tokens, 30);
    }

    #[test]
    fn filter_entries_until_excludes_later() {
        let entries = vec![
            make_entry("2025-01-01", "m", 10),
            make_entry("2025-03-01", "m", 20),
            make_entry("2025-06-01", "m", 30),
        ];
        let until = jiff::civil::Date::new(2025, 3, 1).ok();
        let filter = DateFilter::new(None, until);
        let result = DataLoader::filter_entries(entries, &filter, tz());
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].input_tokens, 10);
        assert_eq!(result[1].input_tokens, 20);
    }

    #[test]
    fn filter_entries_invalid_date_str_falls_back_to_timestamp() {
        let mut entry = make_entry("2025-01-15", "m", 100);
        entry.date_str = "bad-date".to_string();
        // timestamp is "2025-01-15T12:00:00Z" — should parse and recover
        let filter = DateFilter::new(None, None);
        let result = DataLoader::filter_entries(vec![entry], &filter, tz());
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].date_str, "2025-01-15"); // recovered from timestamp
    }

    #[test]
    fn parse_date_fast_valid() {
        let parsed = DataLoader::parse_date_fast("2025-12-31");
        assert_eq!(parsed, jiff::civil::Date::new(2025, 12, 31).ok());
    }

    #[test]
    fn parse_date_fast_invalid() {
        assert!(DataLoader::parse_date_fast("2025-13-01").is_none());
        assert!(DataLoader::parse_date_fast("2025/12/31").is_none());
        assert!(DataLoader::parse_date_fast("bad-date").is_none());
    }

    #[test]
    fn filter_entries_empty_input() {
        let filter = DateFilter::new(None, None);
        let result = DataLoader::filter_entries(Vec::new(), &filter, tz());
        assert!(result.is_empty());
    }

    // ========================================================================
    // merge_session_stats
    // ========================================================================

    fn make_session(id: &str, project: &str, first: &str, last: &str, input: i64) -> SessionStats {
        SessionStats {
            session_key: id.to_string(),
            session_id: id.to_string(),
            project_path: project.to_string(),
            first_timestamp: first.to_string(),
            last_timestamp: last.to_string(),
            stats: Stats {
                input_tokens: input,
                count: 1,
                ..Default::default()
            },
            models: {
                let mut m = HashMap::new();
                m.insert(
                    "model".to_string(),
                    Stats {
                        input_tokens: input,
                        count: 1,
                        ..Default::default()
                    },
                );
                m
            },
            speed: crate::core::SpeedSamples::default(),
        }
    }

    #[test]
    fn merge_session_stats_updates_timestamps() {
        let mut target = make_session(
            "s1",
            "proj",
            "2025-01-01T10:00:00Z",
            "2025-01-01T12:00:00Z",
            100,
        );
        let incoming = make_session(
            "s1",
            "proj",
            "2025-01-01T08:00:00Z",
            "2025-01-01T14:00:00Z",
            200,
        );

        DataLoader::merge_session_stats(&mut target, incoming);
        assert_eq!(target.first_timestamp, "2025-01-01T08:00:00Z");
        assert_eq!(target.last_timestamp, "2025-01-01T14:00:00Z");
    }

    #[test]
    fn merge_session_stats_keeps_earlier_timestamps() {
        let mut target = make_session(
            "s1",
            "proj",
            "2025-01-01T08:00:00Z",
            "2025-01-01T14:00:00Z",
            100,
        );
        let incoming = make_session(
            "s1",
            "proj",
            "2025-01-01T10:00:00Z",
            "2025-01-01T12:00:00Z",
            200,
        );

        DataLoader::merge_session_stats(&mut target, incoming);
        // target already had earlier first and later last — should keep them
        assert_eq!(target.first_timestamp, "2025-01-01T08:00:00Z");
        assert_eq!(target.last_timestamp, "2025-01-01T14:00:00Z");
    }

    #[test]
    fn merge_session_stats_accumulates_tokens() {
        let mut target = make_session("s1", "", "a", "b", 100);
        let incoming = make_session("s1", "", "a", "b", 200);

        DataLoader::merge_session_stats(&mut target, incoming);
        assert_eq!(target.stats.input_tokens, 300);
        assert_eq!(target.stats.count, 2);
        assert_eq!(target.models["model"].input_tokens, 300);
    }

    #[test]
    fn merge_session_stats_fills_empty_project_path() {
        let mut target = make_session("s1", "", "a", "b", 100);
        let incoming = make_session("s1", "/home/user/project", "a", "b", 200);

        DataLoader::merge_session_stats(&mut target, incoming);
        assert_eq!(target.project_path, "/home/user/project");
    }

    #[test]
    fn merge_session_stats_keeps_existing_project_path() {
        let mut target = make_session("s1", "/existing", "a", "b", 100);
        let incoming = make_session("s1", "/other", "a", "b", 200);

        DataLoader::merge_session_stats(&mut target, incoming);
        assert_eq!(target.project_path, "/existing");
    }

    #[test]
    fn merge_session_stats_merges_different_models() {
        let mut target = make_session("s1", "", "a", "b", 100);
        let mut incoming = make_session("s1", "", "a", "b", 200);
        // Replace the model in incoming
        incoming.models.clear();
        incoming.models.insert(
            "other-model".to_string(),
            Stats {
                input_tokens: 200,
                count: 1,
                ..Default::default()
            },
        );

        DataLoader::merge_session_stats(&mut target, incoming);
        assert_eq!(target.models.len(), 2);
        assert_eq!(target.models["model"].input_tokens, 100);
        assert_eq!(target.models["other-model"].input_tokens, 200);
    }
}

#[cfg(test)]
#[path = "loader_quality_tests.rs"]
mod loader_quality_tests;
