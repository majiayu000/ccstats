//! Conservative, report-time coalescing of exact active/archive rollout copies.
//!
//! The files are still authoritative; neither the parser nor the per-file cache
//! knows (or persists) whether a second file is present in the current scan.
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek};
use std::path::{Path, PathBuf};

use crate::core::DateFilter;
use crate::source::cache::{fingerprint, prune_discovered_files};
use crate::utils::Timezone;

#[derive(Default)]
struct Pair {
    archived: Option<usize>,
    active: Option<usize>,
    ambiguous: bool,
}

fn canonical_rollout_id(name: &str) -> Option<&str> {
    let body = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    let (date, id) = body.split_at_checked(19)?;
    let id = id.strip_prefix('-')?;
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
        || !date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 | 13 | 16 => b == b'-',
            10 => b == b'T',
            _ => b.is_ascii_digit(),
        })
        || jiff::civil::DateTime::strptime("%Y-%m-%dT%H-%M-%S", date).is_err()
    {
        return None;
    }
    Some(id)
}

/// Apply ordinary range pruning before proving active/archive copies. Shared
/// with session --details (whose Selection wrapper has its own discovery).
pub(crate) fn filter_report_files(
    paths: Vec<PathBuf>,
    filter: &DateFilter,
    timezone: Timezone,
    codex_root: Option<&Path>,
) -> Vec<PathBuf> {
    // Never remove an eligible file for a representative that was pruned
    // because its mtime precedes the requested date range.
    let paths = prune_discovered_files(paths, filter, timezone);
    match codex_root {
        Some(root) => coalesce(paths, root),
        None => paths,
    }
}

// Only consider the same basename under the two native roots, with exactly
// one candidate on each side. Leave ambiguous groups and same-side files alone.
// Prefer the archived representative during an archival move.
fn coalesce(paths: Vec<PathBuf>, root: &Path) -> Vec<PathBuf> {
    let archived = root.join("archived_sessions");
    let active = root.join("sessions");
    let mut pairs: HashMap<&str, Pair> = HashMap::new();
    for (index, path) in paths.iter().enumerate() {
        if !path.starts_with(&archived) {
            continue;
        }
        let Some(name) = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.strip_suffix(".zst").unwrap_or(name))
        else {
            continue;
        };
        if canonical_rollout_id(name).is_none() {
            continue;
        }
        let pair = pairs.entry(name).or_default();
        if pair.archived.replace(index).is_some() {
            pair.ambiguous = true;
        }
    }
    if pairs.is_empty() {
        return paths;
    }
    for (index, path) in paths.iter().enumerate() {
        if !path.starts_with(&active) {
            continue;
        }
        if let Some(pair) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| pairs.get_mut(name.strip_suffix(".zst").unwrap_or(name)))
            && pair.active.replace(index).is_some()
        {
            pair.ambiguous = true;
        }
    }
    let mut duplicate = HashSet::new();
    for (name, pair) in pairs {
        if let (Some(a), Some(b), false) = (pair.active, pair.archived, pair.ambiguous)
            && let Some(id) = canonical_rollout_id(name)
            && proven_copy(&paths[a], &paths[b], id).unwrap_or(false)
        {
            duplicate.insert(a);
        }
    }
    if duplicate.is_empty() {
        return paths;
    }
    paths
        .into_iter()
        .enumerate()
        .filter_map(|(i, path)| (!duplicate.contains(&i)).then_some(path))
        .collect()
}

// Identity must come from the record, not the filename alone. Bound the
// speculative header read and decline unfamiliar, incomplete or huge headers.
fn first_record_matches<R: BufRead>(reader: &mut R, id: &str) -> Option<bool> {
    let mut line = Vec::new();
    reader.take(64 * 1024).read_until(b'\n', &mut line).ok()?;
    if line.last() != Some(&b'\n') {
        return Some(false);
    }
    let value: serde_json::Value = serde_json::from_slice(&line).ok()?;
    Some(
        value["type"].as_str() == Some("session_meta")
            && value["payload"]["id"].as_str() == Some(id),
    )
}

fn equal_streams(left: &mut impl BufRead, right: &mut impl BufRead) -> std::io::Result<bool> {
    loop {
        let a = left.fill_buf()?;
        let b = right.fill_buf()?;
        let n = a.len().min(b.len());
        if n == 0 {
            return Ok(a.is_empty() && b.is_empty());
        }
        if a[..n] != b[..n] {
            return Ok(false);
        }
        left.consume(n);
        right.consume(n);
    }
}

// Exact streams can still contain a replay of a different native session.
// Decline ambiguous or malformed identity histories rather than silently
// removing a file. Use the same native metadata reader as the usage parser.
fn consistent_native_identity(reader: impl BufRead, id: &str, bounded: bool) -> Option<bool> {
    use agent_sessions::{AccountingPolicy, Agent, Event, EventKinds, ReadOptions};
    let mut events = agent_sessions::read_from(
        Agent::Codex,
        reader,
        &ReadOptions {
            accounting: AccountingPolicy::UsageStatistics,
            include: EventKinds::META,
            max_file_bytes: None,
            max_line_bytes: bounded.then_some(super::super::codex_compressed::MAX_LINE),
            ..Default::default()
        },
    )
    .ok()?;
    let mut seen = false;
    for event in events.by_ref() {
        let event = event.ok()?;
        if event.record_type.as_deref() == Some("session_meta") {
            let Event::Meta(meta) = event.value else {
                return Some(false);
            };
            if meta.session_id.as_deref() != Some(id) {
                return Some(false);
            }
            seen = true;
        }
    }
    Some(seen && events.finish().is_complete())
}

fn proven_copy(active: &Path, archive: &Path, id: &str) -> Option<bool> {
    let a_meta = fs::symlink_metadata(active).ok()?;
    let b_meta = fs::symlink_metadata(archive).ok()?;
    if !a_meta.is_file()
        || !b_meta.is_file()
        || (!super::super::codex_compressed::compressed(active)
            && !super::super::codex_compressed::compressed(archive)
            && a_meta.len() != b_meta.len())
    {
        return Some(false);
    }
    let a_stamp = fingerprint(active).ok()?;
    let b_stamp = fingerprint(archive).ok()?;

    if super::super::codex_compressed::compressed(active)
        || super::super::codex_compressed::compressed(archive)
    {
        let open = |p: &Path| {
            super::super::codex_compressed::open(agent_sessions::Agent::Codex, p)
                .ok()
                .map(|f| BufReader::with_capacity(64 * 1024, f))
        };
        if !first_record_matches(&mut open(active)?, id)?
            || !equal_streams(&mut open(active)?, &mut open(archive)?).ok()?
            || !consistent_native_identity(open(active)?, id, true)?
        {
            return Some(false);
        }
    } else {
        // Preserve the original plain-file proof without extra file opens.
        let mut a = BufReader::with_capacity(64 * 1024, File::open(active).ok()?);
        let mut b = BufReader::with_capacity(64 * 1024, File::open(archive).ok()?);
        if !first_record_matches(&mut a, id)? {
            return Some(false);
        }
        a.rewind().ok()?;
        if !equal_streams(&mut a, &mut b).ok()? {
            return Some(false);
        }
        a.rewind().ok()?;
        if !consistent_native_identity(&mut a, id, false)? {
            return Some(false);
        }
    }
    // A concurrent replacement/truncation/append invalidates the observation;
    // never persist copy proof in the cache. The scan is not a file-system lock.
    Some(
        fs::symlink_metadata(active).ok()?.is_file()
            && fs::symlink_metadata(archive).ok()?.is_file()
            && fingerprint(active).ok()? == a_stamp
            && fingerprint(archive).ok()? == b_stamp,
    )
}
