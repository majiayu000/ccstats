import { type AnalyticsQuality, type CostSummary } from "./bridge";
import { formatTokens } from "./format";

export function AnalysisQualityNotice({ quality, combinedScan = false }: { quality: AnalyticsQuality; combinedScan?: boolean }) {
  if (quality.parse_error_entries === 0 && quality.dedup_skipped_entries === 0) return null;
  // A filtered scan can include file-level errors without timestamps.
  const undatedErrors = !combinedScan && quality.parse_error_entries > 0;
  const noValidRecords = undatedErrors && quality.valid_entries === 0;
  const errors = formatTokens(quality.parse_error_entries);
  return (
    <aside className={`quality-notice ${noValidRecords ? "quality-notice-error" : ""}`} role={noValidRecords ? "alert" : "status"}>
      <strong>{noValidRecords ? "No valid records returned for this period." : "Data quality needs review."}</strong>
      <span>
        {undatedErrors ? `Scan errors: ${errors}` : `${errors} malformed`} · {formatTokens(quality.dedup_skipped_entries)} deduplicated
        {combinedScan ? " in the combined scan; malformed dates are not attributable to this selected period."
          : undatedErrors ? ". These errors cannot be assigned to a specific period." : " in this period."}
      </span>
    </aside>
  );
}

export function costSummaryQuality(summary: CostSummary): AnalyticsQuality { return { valid_entries: summary.valid_entries, dedup_skipped_entries: summary.skipped_entries, parse_error_entries: summary.parse_error_entries }; }

export function EmptyState({ source, range, parseErrors }: { source: string; range: string; parseErrors: number }) {
  return (
    <section className="state-pane empty-state">
      <span aria-hidden="true">○</span>
      <div>
        <h2>{parseErrors > 0 ? `No valid ${source} records in this window.` : `The ${source} ledger is quiet in this window.`}</h2>
        {parseErrors > 0
          ? <p data-testid="unattributed-parse-errors">{formatTokens(parseErrors)} malformed records were rejected during the combined scan. Their dates are unavailable, so they cannot be assigned to {range}.</p>
          : <p>Run the source once or choose a wider period. ccstats never invents missing usage.</p>}
      </div>
    </section>
  );
}

export function projectLabel(name: string, path: string) {
  // Keep missing metadata distinct from a real project named "Unknown project".
  const label = name || path;
  if (!label) return "Unknown project (no path recorded)";
  return label.trim() ? label : JSON.stringify(label);
}
