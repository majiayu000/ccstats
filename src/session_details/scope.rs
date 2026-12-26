//! File selection happens before parsing so unrelated damage cannot poison a report.
use crate::{
    core::DateFilter,
    source::{Capabilities, ParseOutput, Source, filter_codex_report_files},
    utils::Timezone,
};
use agent_sessions::{Agent, Discovery, FileKind, Origin, RawReadOptions, Roots};
use std::path::{Path, PathBuf};

pub(super) struct Selection<'a> {
    source: &'a dyn Source,
    files: Vec<PathBuf>,
    codex_root: Option<PathBuf>,
    partition: String,
    pub(super) discovery_errors: usize,
    pub(super) unattributed_files: usize,
}

fn native_context(agent: Agent, path: &Path) -> (Option<String>, bool) {
    // Identity recovery must not depend on usage or timestamp validity. The
    // selected source's accounting parser will report those errors afterwards.
    let options = RawReadOptions {
        max_line_bytes: None,
        max_read_bytes: None,
        ..Default::default()
    };
    let reader: Box<
        dyn Iterator<Item = Result<agent_sessions::RawRecord, agent_sessions::StreamError>>,
    > = if agent == Agent::Codex && crate::source::codex_compressed::compressed(path) {
        let Ok(input) = crate::source::codex_compressed::open(agent, path) else {
            return (None, false);
        };
        let Ok(reader) = agent_sessions::read_raw_from(
            std::io::BufReader::new(input),
            &RawReadOptions {
                max_line_bytes: Some(crate::source::codex_compressed::MAX_LINE),
                ..options
            },
        ) else {
            return (None, false);
        };
        Box::new(reader)
    } else {
        let Ok(reader) = agent_sessions::read_raw_file(path, &options) else {
            return (None, false);
        };
        Box::new(reader)
    };
    let mut subagent = false;
    for record in reader.flatten() {
        let Ok(value) = serde_json::from_slice(&record.bytes) else {
            continue;
        };
        let meta = agent_sessions::project_transcript(agent, &value).meta;
        subagent |= meta.origin == Some(Origin::Subagent);
        if let Some(cwd) = meta.cwd.filter(|v| !v.is_empty()) {
            return (Some(cwd), subagent);
        }
    }
    (None, subagent)
}

impl<'a> Selection<'a> {
    pub(super) fn new(
        source: &'a dyn Source,
        agent: Agent,
        roots: &Roots,
        discovery: Discovery,
        workdirs: &[String],
        exclude_subagents: bool,
    ) -> Self {
        // A partial discovery cannot prove that the copy group is unambiguous.
        let codex_root = if agent == Agent::Codex && discovery.errors.is_empty() {
            roots.codex.clone()
        } else {
            None
        };
        let mut workdirs = workdirs.to_vec();
        workdirs.sort();
        workdirs.dedup();
        let project_roots: Vec<_> = roots
            .claude
            .iter()
            .flat_map(|root| {
                workdirs
                    .iter()
                    .map(move |wd| root.join("projects").join(wd.replace('/', "-")))
            })
            .collect();
        let discovery_errors = discovery
            .errors
            .iter()
            .filter(|error| {
                if exclude_subagents
                    && error
                        .path
                        .components()
                        .any(|p| p.as_os_str() == "subagents")
                {
                    return false;
                }
                agent != Agent::ClaudeCode
                    || workdirs.is_empty()
                    || project_roots
                        .iter()
                        .any(|root| error.path.starts_with(root))
                    || roots
                        .claude
                        .as_ref()
                        .is_some_and(|root| error.path == root.join("projects"))
            })
            .count();
        let mut unattributed_files = 0;
        let files = discovery
            .files
            .into_iter()
            .filter_map(|file| {
                if exclude_subagents && file.kind == FileKind::Subagent {
                    return None;
                }
                if workdirs.is_empty() && !exclude_subagents {
                    return Some(file.path);
                }
                let (cwd, subagent) = native_context(agent, &file.path);
                if exclude_subagents && subagent {
                    return None;
                }
                if workdirs.is_empty() {
                    return Some(file.path);
                }
                if let Some(cwd) = cwd {
                    return workdirs.binary_search(&cwd).is_ok().then_some(file.path);
                }
                // Directory encoding is lossy (/a/b and /a-b both become -a-b).
                // Use it only when no native identity can be recovered.
                if agent == Agent::ClaudeCode
                    && project_roots.iter().any(|root| file.path.starts_with(root))
                {
                    Some(file.path)
                } else {
                    if agent == Agent::Codex {
                        unattributed_files += 1;
                    }
                    None
                }
            })
            .collect();
        let partition = format!(
            "{}:scope={}",
            source.cache_partition(),
            serde_json::json!({"workdirs": workdirs, "exclude_subagents": exclude_subagents})
        );
        Self {
            source,
            files,
            codex_root,
            partition,
            discovery_errors,
            unattributed_files,
        }
    }
}

impl Source for Selection<'_> {
    fn name(&self) -> &'static str {
        self.source.name()
    }
    fn capabilities(&self) -> Capabilities {
        self.source.capabilities()
    }
    fn find_files(&self) -> (Vec<PathBuf>, usize) {
        (self.files.clone(), 0)
    }
    fn find_files_for_filter(
        &self,
        filter: &DateFilter,
        timezone: Timezone,
    ) -> (Vec<PathBuf>, usize) {
        let files = self.files.clone();
        // Preserve the default Source behavior for any watermark-backed
        // selection. Native Claude/Codex reports currently use per-file caching.
        if self.cache_policy() == crate::source::CachePolicy::Watermark {
            return (files, 0);
        }
        (
            filter_codex_report_files(files, filter, timezone, self.codex_root.as_deref()),
            0,
        )
    }
    fn parse_file(&self, path: &Path, timezone: Timezone, debug: bool) -> ParseOutput {
        self.source.parse_file(path, timezone, debug)
    }
    fn cache_policy(&self) -> crate::source::CachePolicy {
        self.source.cache_policy()
    }
    fn finalize_entries(&self, entries: Vec<crate::core::RawEntry>) -> Vec<crate::core::RawEntry> {
        self.source.finalize_entries(entries)
    }
    fn cache_partition(&self) -> &str {
        &self.partition
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_scope_is_canonical_and_includes_subagent_policy() {
        let source =
            crate::source::CodexSource::with_accounting_diagnostics(crate::source::CodexScope::All);
        let make = |workdirs: &[&str], exclude| {
            Selection::new(
                &source,
                Agent::Codex,
                &Roots::default(),
                Discovery::default(),
                &workdirs.iter().map(|v| (*v).into()).collect::<Vec<_>>(),
                exclude,
            )
            .partition
        };
        assert_eq!(make(&["/b", "/a", "/a"], false), make(&["/a", "/b"], false));
        assert_ne!(make(&["/a"], false), make(&["/b"], false));
        assert_ne!(make(&["/a"], false), make(&["/a"], true));
    }
}
