//! Opt in only for a known constant message ID. Never use filenames as proof
//! of separate calls: Claude can copy a response into another transcript.
use crate::core::{RawEntry, source_wide_message_id};
use std::collections::HashSet;
use std::sync::LazyLock;

static ID: LazyLock<Option<String>> = LazyLock::new(|| {
    std::env::var("CCSTATS_CLAUDE_GATEWAY_ID")
        .ok()
        .filter(|id| !id.trim().is_empty())
});

pub(super) fn id() -> Option<&'static str> {
    ID.as_deref()
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct Identity {
    request_id: Option<String>,
    session_id: Option<String>,
}

fn signature(e: &RawEntry) -> [i64; 7] {
    [
        e.timestamp_ms,
        e.input_tokens,
        e.output_tokens,
        e.cache_creation,
        e.cache_creation_1h,
        e.cache_read,
        e.reasoning_tokens,
    ]
}

// Temporary namespaces let the normal accumulator handle repeated writes.
// Never split a stream by its changing timestamp or token counts.
pub(super) fn key(identity: &Identity, e: &RawEntry) -> String {
    if let Some(request) = identity
        .request_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return source_wide_message_id("claude-request", request);
    }
    if e.stop_reason.is_some()
        && identity
            .session_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        return source_wide_message_id("claude-final", &format!("{:?}", signature(e)));
    }
    source_wide_message_id("claude-fallback", "")
}

pub(super) fn finalize(mut entries: Vec<RawEntry>) -> Vec<RawEntry> {
    let Some(id) = id() else { return entries };
    let request = source_wide_message_id("claude-request", "");
    let completed = source_wide_message_id("claude-final", "");
    let fallback = source_wide_message_id("claude-fallback", "");
    let mut known = HashSet::new();
    let mut has_requests = false;
    let mut has_finals = false;
    let mut fallback_complete = false;
    for e in &entries {
        let Some(key) = e.message_id.as_deref() else {
            continue;
        };
        if key.starts_with(&request) {
            has_requests = true;
            if e.stop_reason.is_some() {
                known.insert(signature(e));
            }
        } else if key.starts_with(&completed) {
            has_finals = true;
        } else if key == fallback {
            fallback_complete = e.stop_reason.is_some();
        }
    }
    // A copy can lack the request ID. Prefer explicit requests, but never
    // coalesce different request IDs, even when their signatures coincide.
    entries.retain_mut(|e| {
        let Some(key) = e.message_id.as_deref() else {
            return true;
        };
        let keep = if key.starts_with(&request) {
            e.stop_reason.is_some() || !(has_finals || fallback_complete)
        } else if key.starts_with(&completed) {
            !known.contains(&signature(e))
        } else if key == fallback {
            !has_finals && known.is_empty() && (fallback_complete || !has_requests)
        } else {
            return true;
        };
        e.message_id = Some(source_wide_message_id("claude", id));
        keep
    });
    entries
}
