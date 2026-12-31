use crate::core::{DateFilter, DedupAccumulator, RawEntry};
use crate::source::Source;
use crate::utils::Timezone;

use super::DataLoader;

impl DataLoader<'_> {
    pub(in crate::source) fn load_entries(
        &self,
        filter: &DateFilter,
        timezone: Timezone,
    ) -> (Vec<RawEntry>, i64, usize) {
        if self.source.capabilities().needs_dedup {
            return self.load_deduped_entries_incremental(filter, timezone);
        }

        match self.par_process(
            filter,
            timezone,
            |filtered| filtered,
            Vec::new,
            |mut entries, partial| {
                entries.extend(partial);
                entries
            },
        ) {
            Some((entries, parse_errors)) => {
                (self.source.finalize_entries(entries), 0, parse_errors)
            }
            None => (Vec::new(), 0, 0),
        }
    }
}

// Keep the CLI and SDK counts in sync when a source reconciles further
// copies (e.g. explicit and anonymous Claude gateway completions).
impl DedupAccumulator<RawEntry> {
    pub(crate) fn finalize_for(self, source: &dyn Source) -> (Vec<RawEntry>, i64) {
        let (entries, skipped) = self.finalize();
        let before = entries.len();
        let entries = source.finalize_entries(entries);
        let removed = before.saturating_sub(entries.len());
        (entries, skipped + removed as i64)
    }
}
