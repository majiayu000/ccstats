import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  aggregateUsageOverviews,
  readySourcesForAggregation,
  hasExactCost,
  type CostSummary,
  type DesktopBridge,
  type SourceDescriptor,
  type SourceDiagnosticDescriptor,
  type UsageOverview,
} from "./bridge";
import { errorMessage, formatCost, formatTokens } from "./format";

function hasNoUsage(summary: CostSummary) {
  return summary.valid_entries === 0 && summary.tokens.total_tokens === 0;
}

export function useLiveUsage(
  bridge: DesktopBridge,
  sources: SourceDescriptor[],
  selectedSource: string,
  active: boolean,
  onDiagnostics: (rows: SourceDiagnosticDescriptor[]) => void,
) {
  const [overview, setOverview] = useState<UsageOverview | null>(null);
  const [start, setStart] = useState<{ scope: string; summary: CostSummary; at: string } | null>(null);
  const [updatedAt, setUpdatedAt] = useState<string | null>(null);
  const [monitoring, setMonitoring] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestId = useRef(0);
  const refreshingRef = useRef(false);
  // Keep each contributor's last trusted total within the current ledger scope.
  const lastToday = useRef<{ scope: string; tokensBySource: Map<string, number> } | null>(null);

  const refresh = useCallback(async (resetBaseline = false, poll?: { active: boolean }) => {
    if (!selectedSource || (!resetBaseline && refreshingRef.current)) return;
    const request = ++requestId.current;
    const isCurrent = () => request === requestId.current && poll?.active !== false;
    refreshingRef.current = true;
    setRefreshing(true);
    if (resetBaseline) {
      lastToday.current = null;
      setOverview(null);
      setStart(null);
      setUpdatedAt(null);
    }
    // A manual retry keeps the warning while an earlier snapshot is still on screen.
    if (!poll && !lastToday.current) setError(null);
    try {
      const findings = selectedSource === "all" ? await bridge.sourceDiagnostics() : [];
      // Check the request and polling lifetime before publishing readiness or starting a scan.
      if (!isCurrent()) return;
      if (selectedSource === "all") onDiagnostics(findings);
      const names = readySourcesForAggregation(sources, findings);
      if (selectedSource === "all" && names.length === 0) throw new Error("No detected or configured sources are ready to aggregate.");
      const next = selectedSource === "all" ? aggregateUsageOverviews(await bridge.usageOverviews(names)) : await bridge.usageOverview(selectedSource);
      const today = next.summaries.find((summary) => summary.range === "today");
      if (!today) throw new Error("Today is missing from the usage response.");
      // A scan's day follows the ledger timezone. Never subtract across days,
      // currencies, or a change in which ledgers contribute to All Sources.
      const scope = JSON.stringify([selectedSource, [...names].sort(), today.since, today.until, today.currency]);
      // Failed reads can resolve as an empty summary, but scan errors carry no date:
      // one old malformed record must not block Live on a quiet day. Reject the zero
      // only when every period is empty or it contradicts this day's last snapshot.
      const tokensBySource = new Map<string, number>();
      for (const source of next.source_overviews ?? [next]) {
        const row = source.summaries.find((summary) => summary.range === "today")!;
        const previous = lastToday.current?.scope === scope ? lastToday.current.tokensBySource.get(source.source_name) : 0;
        if (row.parse_error_entries > 0 && hasNoUsage(row) && ((previous ?? 0) > 0 || source.summaries.every(hasNoUsage))) {
          const label = next.source_overviews ? ` for ${source.display_name}` : "";
          throw new Error(`Cannot confirm today's usage${label}: no valid entries today. Combined scan errors: ${formatTokens(row.parse_error_entries)}. Their dates are unknown.`);
        }
        tokensBySource.set(source.source_name, row.tokens.total_tokens);
      }
      if (!isCurrent()) return;
      const now = new Date().toISOString();
      setError(null);
      setOverview(next);
      setUpdatedAt(now);
      lastToday.current = { scope, tokensBySource };
      setStart((previous) => !resetBaseline && previous?.scope === scope
        ? previous
        : { scope, summary: today, at: now });
    } catch (nextError) {
      if (isCurrent()) setError(errorMessage(nextError));
    } finally {
      if (request === requestId.current) {
        refreshingRef.current = false;
        setRefreshing(false);
      }
    }
  }, [bridge, onDiagnostics, selectedSource, sources]);

  useEffect(() => {
    if (!active || !selectedSource) return;
    setMonitoring(true);
    void refresh(true);
    return () => {
      requestId.current += 1;
      refreshingRef.current = false;
      setRefreshing(false);
    };
  }, [active, refresh, selectedSource]);

  useEffect(() => {
    if (!active || !monitoring) return;
    // Resume starts a new lifetime. Never revive an old poll or invalidate manual refreshes.
    const poll = { active: true };
    const timer = window.setInterval(() => void refresh(false, poll), 15_000);
    return () => {
      poll.active = false;
      window.clearInterval(timer);
    };
  }, [active, monitoring, refresh]);

  return {
    summary: useMemo(() => overview?.summaries.find((summary) => summary.range === "today") ?? null, [overview]),
    baseline: start?.summary ?? null,
    startedAt: start?.at ?? null,
    updatedAt,
    monitoring,
    refreshing,
    error,
    refresh,
    toggleMonitoring: () => setMonitoring((current) => !current),
  };
}

export type LiveUsage = ReturnType<typeof useLiveUsage>;

export function LiveView({ live }: { live: LiveUsage }) {
  if (!live.summary) {
    const monitoringControl = (
      <button type="button" onClick={live.toggleMonitoring}>
        {live.monitoring ? "Pause monitoring" : "Resume monitoring"}
      </button>
    );
    return live.error ? (
      <section className="state-pane error-state" role="alert">
        <span aria-hidden="true">!</span>
        <div>
          <h2>Live baseline unavailable.</h2>
          <p>{live.error}</p>
          <p>{live.monitoring ? "Automatic retries every 15 seconds." : "Automatic retries paused."}</p>
          <button type="button" disabled={live.refreshing} onClick={() => void live.refresh()}>Try again</button>{" "}
          {monitoringControl}
        </div>
      </section>
    ) : (
      <section className="loading-state" aria-live="polite">
        <div><i /><i /><i /></div><strong>Establishing live baseline…</strong><span>Scanning today’s local ledger</span>
        {monitoringControl}
      </section>
    );
  }

  const tokenDelta = live.summary.tokens.total_tokens - (live.baseline?.tokens.total_tokens ?? live.summary.tokens.total_tokens);
  const exactCost = hasExactCost(live.summary);
  const costDelta = live.baseline && exactCost && hasExactCost(live.baseline)
    ? live.summary.cost! - live.baseline.cost!
    : null;
  const costPrefix = live.summary.api_equivalent_cost_coverage?.cost_is_lower_bound ? "≥ " : exactCost ? "" : "≈ ";

  return (
    <section className="live-workbench" aria-labelledby="live-title">
      <header className="work-pane pane-heading live-heading"><div><h2 id="live-title">Live usage</h2><p>Today’s local ledger, rescanned every 15 seconds while monitoring.</p></div><div className={`live-state ${live.monitoring ? "active" : "paused"}`}><i aria-hidden="true" /><strong>{live.monitoring ? "Monitoring" : "Paused"}</strong></div></header>
      {live.error ? <p className="inline-warning" role="alert">Refresh failed; showing the last trusted snapshot. {live.error}</p> : null}
      {live.summary.parse_error_entries > 0 ? <p className="inline-warning" role="status">{formatTokens(live.summary.parse_error_entries)} malformed records were rejected in the combined scan; their dates cannot be assigned to Today.</p> : null}
      <div className="live-reading-grid"><article className="work-pane live-primary"><span>Tokens today</span><strong data-testid="live-total-tokens">{formatTokens(live.summary.tokens.total_tokens)}</strong><small>{live.summary.valid_entries} parsed records</small></article><article className="work-pane live-metric"><span>Since monitoring started</span><strong data-testid="live-token-delta">{`${tokenDelta >= 0 ? "+" : "−"}${formatTokens(Math.abs(tokenDelta))}`}</strong><small>Token change</small></article><article className="work-pane live-metric"><span>Cost today</span><strong>{costPrefix}{formatCost(live.summary.cost, live.summary.currency)}</strong><small data-testid="live-cost-delta">{costDelta === null ? `Cost delta unavailable · ${live.summary.pricing_source}` : `${costDelta >= 0 ? "+" : "−"}${formatCost(Math.abs(costDelta), live.summary.currency)}`}</small></article></div>
      <aside className="work-pane live-control"><dl><div><dt>Started</dt><dd>{live.startedAt ? new Date(live.startedAt).toLocaleTimeString() : "—"}</dd></div><div><dt>Last refresh</dt><dd>{live.updatedAt ? new Date(live.updatedAt).toLocaleTimeString() : "—"}</dd></div><div><dt>Scan duration</dt><dd>{live.summary.elapsed_ms.toFixed(1)} ms</dd></div></dl><button type="button" aria-label={live.monitoring ? "Pause monitoring" : "Resume monitoring"} onClick={live.toggleMonitoring}>{live.monitoring ? "Pause" : "Resume"}</button></aside>
    </section>
  );
}
