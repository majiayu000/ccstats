import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  aggregateUsageOverviews,
  readySourcesForAggregation,
  desktopBridge,
  type CodexQuotaOverview,
  type ProjectDrilldownSummary,
  type SourceDescriptor,
  type SourceDiagnosticDescriptor,
  type UsageHistory,
  type UsageOverview,
  type UsageRange,
} from "./bridge";
import { errorMessage } from "./format";
import { ActivityView } from "./ActivityView";
import { CostTrustView } from "./CostTrustView";
import { DiagnosticsView } from "./DiagnosticsView";
import { HistoryView } from "./HistoryView";
import { QuotaBudgetView } from "./LimitsView";
import { LiveView, useLiveUsage } from "./LiveView";
import { MachinesView } from "./MachinesView";
import { OverviewView } from "./OverviewView";
import { ProjectView } from "./ProjectView";
import { TopInsightsView } from "./TopView";
import { Icon } from "./Icon";
import { AnalysisQualityNotice, costSummaryQuality } from "./shared";

export type AnalyticsView = "overview" | "trust" | "live" | "top" | "limits" | "machines" | "activity" | "projects" | "history" | "diagnostics";
const VIEW_GROUPS: ReadonlyArray<{ label: string; views: ReadonlyArray<{ value: AnalyticsView; label: string }> }> = [
  { label: "Workspace", views: [
    { value: "overview", label: "Overview" },
    { value: "live", label: "Live" },
    { value: "top", label: "Top consumers" },
  ] },
  { label: "Explore", views: [
    { value: "activity", label: "Turns & tools" },
    { value: "projects", label: "Projects" },
    { value: "history", label: "History" },
  ] },
  { label: "Manage", views: [
    { value: "trust", label: "Cost evidence" },
    { value: "limits", label: "Limits" },
    { value: "diagnostics", label: "Diagnostics" },
  ] },
  { label: "Devices", views: [
    { value: "machines", label: "Machines" },
  ] },
];

const RANGE_OPTIONS: ReadonlyArray<{ value: UsageRange; label: string }> = [
  { value: "today", label: "Today" }, { value: "this_week", label: "This week" }, { value: "this_month", label: "This month" },
];

function workspaceScope(view: AnalyticsView, source: string, range: string) {
  switch (view) {
    case "live": return `${source} · Today`;
    case "limits": return `Weekly Codex quota · Monthly budget for ${source}`;
    case "diagnostics": return "All registered sources";
    case "machines": return "Machine snapshots · Today, this week, this month";
    default: return `${source} · ${range}`;
  }
}

export default function App() {
  const bridge = useMemo(() => desktopBridge(), []);
  const sourceSelect = useRef<HTMLSelectElement>(null);
  const requestId = useRef(0);
  const [sources, setSources] = useState<SourceDescriptor[]>([]);
  const [selectedSource, setSelectedSource] = useState("");
  const [selectedRange, setSelectedRange] = useState<UsageRange>("today");
  const [view, setView] = useState<AnalyticsView>("overview");
  const [overview, setOverview] = useState<UsageOverview | null>(null);
  const [drilldown, setDrilldown] = useState<ProjectDrilldownSummary | null>(null);
  const [history, setHistory] = useState<UsageHistory | null>(null);
  const [diagnostics, setDiagnostics] = useState<SourceDiagnosticDescriptor[] | null>(null);
  const [quotaOverview, setQuotaOverview] = useState<CodexQuotaOverview | null>(null);
  const [quotaError, setQuotaError] = useState<string | null>(null);
  const [monthlyError, setMonthlyError] = useState<string | null>(null);
  const [monthlyBudgets, setMonthlyBudgets] = useState(() => new Map<string, string>());
  const [insightHistory, setInsightHistory] = useState<UsageHistory | null>(null);
  const [insightProjects, setInsightProjects] = useState<ProjectDrilldownSummary | null>(null);
  const [insightWarnings, setInsightWarnings] = useState<string[]>([]);
  const [exporting, setExporting] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const readySourceNames = useMemo(() => {
    const ready = new Set(diagnostics?.filter((row) => (row.status === "detected" || row.status === "configured")).map((row) => row.name) ?? []);
    return sources.filter((source) => source.name !== "all" && ready.has(source.name)).map((source) => source.name);
  }, [diagnostics, sources]);
  const readiness = diagnostics === null ? "readiness unknown" : `${readySourceNames.length} ready`;
  const sourceSummary = sources.length > 0
    ? `${sources.length - 1} registered · ${readiness}`
    : loading ? "Checking sources…" : "Source counts unavailable";
  const readOverview = useCallback(async (source: string) => {
    if (source !== "all") return bridge.usageOverview(source);
    const request = requestId.current;
    const findings = await bridge.sourceDiagnostics().catch((discoveryError: unknown) => {
      if (request === requestId.current) setDiagnostics(null);
      throw discoveryError;
    });
    // Top can change periods before discovery finishes; don't refresh readiness or scan stale sources.
    if (request !== requestId.current) return null;
    setDiagnostics(findings);
    const names = readySourcesForAggregation(sources, findings);
    if (names.length === 0) throw new Error("No detected or configured sources are ready to aggregate.");
    return aggregateUsageOverviews(await bridge.usageOverviews(names));
  }, [bridge, sources]);

  const loadView = useCallback(async (nextView: AnalyticsView, source: string, range: UsageRange) => {
    const request = ++requestId.current;
    setView(nextView);
    setExportError(null);
    if (nextView === "live" || nextView === "machines" || nextView === "activity") { setLoading(false); setError(null); return; }
    setLoading(true);
    setError(null);
    try {
      if (nextView === "overview" || nextView === "trust") {
        const nextOverview = await readOverview(source);
        if (request !== requestId.current) return;
        setOverview(nextOverview);
      } else if (nextView === "top") {
        const supportsProjects = sources.find((item) => item.name === source)?.has_projects ?? false;
        const [nextOverview, nextHistory, nextProjects] = await Promise.allSettled([
          readOverview(source),
          source === "all" ? Promise.resolve(null) : bridge.usageHistory(source, "this_month"),
          source !== "all" && supportsProjects ? bridge.projectDrilldown(source, range) : Promise.resolve(null),
        ]);
        if (request !== requestId.current) return;
        if (nextOverview.status === "rejected") throw nextOverview.reason;
        setOverview(nextOverview.value);
        setInsightHistory(nextHistory.status === "fulfilled" ? nextHistory.value : null);
        setInsightProjects(nextProjects.status === "fulfilled" ? nextProjects.value : null);
        const warnings: string[] = [];
        if (nextHistory.status === "rejected") warnings.push(`Usage history unavailable: ${errorMessage(nextHistory.reason)}`);
        if (nextProjects.status === "rejected") warnings.push(`Project ranking unavailable: ${errorMessage(nextProjects.reason)}`);
        setInsightWarnings(warnings);
      } else if (nextView === "projects") {
        const descriptor = sources.find((item) => item.name === source);
        const next = source === "all" || descriptor?.has_projects === false
          ? null
          : await bridge.projectDrilldown(source, range);
        if (request !== requestId.current) return;
        setHistory(null); setDrilldown(next);
      } else if (nextView === "history") {
        const next = source === "all" ? null : await bridge.usageHistory(source, range);
        if (request !== requestId.current) return;
        setDrilldown(null); setHistory(next);
      } else if (nextView === "diagnostics") {
        const next = await bridge.sourceDiagnostics();
        if (request !== requestId.current) return;
        setDrilldown(null); setHistory(null); setDiagnostics(next);
      } else {
        const [nextOverview, nextQuota] = await Promise.allSettled([
          readOverview(source),
          bridge.codexQuotaOverview(),
        ]);
        if (request !== requestId.current) return;
        // The selected usage source and the provider's weekly quota are independent reads.
        setOverview(nextOverview.status === "fulfilled" ? nextOverview.value : null);
        setMonthlyError(nextOverview.status === "rejected" ? errorMessage(nextOverview.reason) : null);
        if (nextQuota.status === "fulfilled") {
          setQuotaOverview(nextQuota.value);
          setQuotaError(null);
        } else {
          setQuotaOverview(null);
          setQuotaError(errorMessage(nextQuota.reason));
        }
      }
    } catch (nextError) {
      if (request !== requestId.current) return;
      if (nextView === "top") { setOverview(null); setInsightHistory(null); setInsightProjects(null); }
      else if (nextView === "projects") setDrilldown(null);
      else if (nextView === "history") setHistory(null);
      else if (nextView === "diagnostics") setDiagnostics(null);
      else setOverview(null);
      setError(errorMessage(nextError));
    } finally {
      if (request === requestId.current) setLoading(false);
    }
  }, [bridge, readOverview, sources]);

  const initialize = useCallback(async () => {
    const request = ++requestId.current;
    setLoading(true);
    setError(null);
    setOverview(null);
    try {
      const [catalog, findings] = await Promise.all([bridge.listSources(), bridge.sourceDiagnostics()]);
      if (catalog.length === 0) throw new Error("No usage sources are registered");
      const allSources: SourceDescriptor = {
        source: "all",
        name: "all",
        display_name: "All Sources",
        aliases: [],
        has_projects: false,
        has_reasoning_tokens: catalog.some((source) => source.has_reasoning_tokens),
        has_cache_creation: catalog.some((source) => source.has_cache_creation),
        has_cache_read: catalog.some((source) => source.has_cache_read),
      };
      if (request !== requestId.current) return;
      const ready = new Set(findings.filter((row) => (row.status === "detected" || row.status === "configured")).map((row) => row.name));
      const initial = catalog.find((source) => ready.has(source.name));
      setSources([allSources, ...catalog]);
      setDiagnostics(findings);
      setSelectedSource((initial ?? catalog.find((source) => source.name === "claude") ?? catalog[0]).name);
      if (!initial) { setView("diagnostics"); setOverview(null); return; }
      const nextOverview = await bridge.usageOverview(initial.name);
      if (request === requestId.current) setOverview(nextOverview);
    } catch (nextError) {
      if (request === requestId.current) setError(errorMessage(nextError));
    } finally {
      if (request === requestId.current) setLoading(false);
    }
  }, [bridge]);

  useEffect(() => { void initialize(); }, [initialize]);
  const live = useLiveUsage(bridge, sources, selectedSource, view === "live", setDiagnostics);

  const summary = overview?.summaries.find((item) => item.range === selectedRange) ?? null;
  const monthlySummary = overview?.summaries.find((item) => item.range === "this_month") ?? null;
  // A refreshed ledger can use a different CLI currency. Never reinterpret a typed amount.
  const budgetCurrency = monthlySummary?.currency;
  const monthlyBudget = budgetCurrency
    ? monthlyBudgets.get(budgetCurrency) ?? (monthlyBudgets.size === 0 ? "100" : "")
    : "";
  function setMonthlyBudget(value: string) {
    if (!budgetCurrency) return;
    setMonthlyBudgets((current) => new Map(current).set(budgetCurrency, value));
  }
  const sourceDescriptor = sources.find((source) => source.name === selectedSource) ?? null;
  const projectsUnsupported = view === "projects" && selectedSource !== "all" && sourceDescriptor?.has_projects === false;
  const selectedRangeLabel = RANGE_OPTIONS.find((range) => range.value === selectedRange)?.label ?? "";
  const selectedSourceLabel = sources.find((source) => source.name === selectedSource)?.display_name ?? "Usage source";
  const missingRangeError = (view === "overview" || view === "trust" || view === "top") && overview && !summary
    ? `${selectedRangeLabel} is missing from the usage response.`
    : null;

  function changeSource(source: string) {
    setSelectedSource(source);
    void loadView(view, source, selectedRange);
  }

  function changeRange(range: UsageRange) {
    setSelectedRange(range);
    if (view === "top" || view === "projects" || view === "history") void loadView(view, selectedSource, range);
  }

  function retry() {
    if (sources.length === 0) void initialize();
    else void loadView(view, selectedSource, selectedRange);
  }

  async function exportHistory(format: "csv" | "json") {
    const request = requestId.current;
    setExporting(true);
    setExportError(null);
    try {
      const content = await bridge.exportHistory(selectedSource, selectedRange, format);
      const url = URL.createObjectURL(new Blob([content], { type: format === "csv" ? "text/csv" : "application/json" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = `ccstats-${selectedSource}-${selectedRange}.${format}`;
      link.click();
      URL.revokeObjectURL(url);
    } catch (nextError) {
      if (request === requestId.current) setExportError(`${format.toUpperCase()} export failed: ${errorMessage(nextError)}`);
    } finally {
      setExporting(false);
    }
  }

  const pageTitle = view === "overview" ? "Usage overview" : view === "trust" ? "Cost trust" : view === "live" ? "Live usage" : view === "top" ? "Top consumers" : view === "limits" ? "Quota and budget" : view === "machines" ? "Machine rollup" : view === "activity" ? "Turns and tools" : view === "projects" ? "Project explorer" : view === "history" ? "Usage history" : "Source diagnostics";
  const pageDescription = view === "overview"
    ? "A little clarity on everything your AI is using."
    : view === "trust"
      ? "Trace every displayed amount to its usage basis, pricing source, and coverage boundary."
    : view === "live"
      ? "Watch today’s local ledger and measure growth from a trusted baseline."
    : view === "top"
      ? "Find dominant consumers and compare the latest complete day with its baseline."
      : view === "limits"
      ? "Track the provider quota window and forecast monthly spend."
      : view === "machines"
      ? "Persist aggregate snapshots and combine usage from your other devices."
      : view === "activity"
      ? "Inspect deduplicated model responses and independently counted tool calls."
      : view === "projects"
      ? "Trace a project total into the sessions that produced it."
      : view === "history"
        ? "Inspect daily movement and export the underlying ledger."
        : "Check every registered source and see the next setup action.";

  return (
    <div className="ledger-shell">
      <aside className="sidebar">
        <div className="brand-lockup"><span className="brand-mark" aria-hidden="true"><i /><i /><i /></span><strong>ccstats<span>.</span></strong><small>DESKTOP</small></div><div className="workspace-label"><span className="workspace-avatar">P</span><div><strong>Personal workspace</strong><small>Local usage analytics</small></div></div>
        <nav className="side-nav" aria-label="Analytics view">
          {VIEW_GROUPS.map((group) => <section className="nav-group" aria-label={group.label} key={group.label}><h2>{group.label}</h2>{group.views.map((item) => <button type="button" key={item.value} className={view === item.value ? "active" : ""} aria-label={item.label} aria-pressed={view === item.value} disabled={loading || sources.length === 0} onClick={() => void loadView(item.value, selectedSource, selectedRange)}><Icon name={item.value} /><strong>{item.label}</strong>{item.value === "live" ? <i className="nav-live-dot" /> : null}</button>)}</section>)}
        </nav>
        <div className="sidebar-source">
          <label htmlFor="source-select">Usage source</label>
          <div>
            <select id="source-select" ref={sourceSelect} value={selectedSource} onChange={(event) => changeSource(event.target.value)} disabled={loading || sources.length === 0}>
              {sources.map((source) => <option key={source.name} value={source.name}>{source.display_name}</option>)}
            </select>
            <span aria-hidden="true">⌄</span>
          </div>
          <small>{sourceSummary}</small>
        </div>
        <div className="local-status"><Icon name="shield" /><div><strong>Your data stays yours.</strong><small>No transcript upload</small></div></div>
      </aside>

      <div className="workspace">
        <div className="workspace-topbar"><div><Icon name={view} /><span>Workspace</span><span className="breadcrumb-divider">/</span><strong>{VIEW_GROUPS.flatMap((group) => group.views).find((item) => item.value === view)?.label}</strong></div><span className="local-badge"><i />Local workspace</span></div>
        <header className="workspace-toolbar">
          <div className="page-heading"><span className="eyebrow">{view === "machines" ? "YOUR CONNECTED DEVICES" : "YOUR AI, ACCOUNTED FOR"}</span><h1>{pageTitle}</h1><p>{pageDescription}</p></div>
          <div className="toolbar-actions">
            {view !== "diagnostics" && view !== "limits" && view !== "live" && view !== "machines" ? <div className="period-control" aria-label="Usage period">
              {RANGE_OPTIONS.map((range) => <button type="button" key={range.value} aria-label={range.label} aria-pressed={selectedRange === range.value} className={selectedRange === range.value ? "active" : ""} onClick={() => changeRange(range.value)}>{range.label}</button>)}
            </div> : null}
            {view !== "machines" && view !== "activity" ? <button type="button" className="refresh-button" aria-label="Refresh ledger" onClick={() => view === "live" ? void live.refresh(false) : void loadView(view, selectedSource, selectedRange)} disabled={loading || live.refreshing || selectedSource.length === 0 || projectsUnsupported}><Icon name="refresh" /> Refresh</button> : null}
          </div>
        </header>

        <main className="workspace-content">
          {loading ? (
            <section className="loading-state" aria-live="polite"><div><i /><i /><i /></div><strong>{view === "overview" ? "Auditing registered sources…" : view === "limits" ? "Reading quota and budget evidence…" : view === "projects" ? "Resolving projects and sessions…" : view === "history" ? "Building daily history…" : "Checking source readiness…"}</strong><span>Discover · parse · deduplicate · price</span></section>
          ) : error || missingRangeError ? (
            <section className="state-pane error-state" role="alert"><span aria-hidden="true">!</span><div><h2>Could not read this source.</h2><p>{error ?? missingRangeError}</p><button type="button" onClick={retry}>Try again</button></div></section>
          ) : view === "live" ? (
            <LiveView live={live} />
          ) : view === "machines" ? (
            <MachinesView bridge={bridge} sources={sources} onDiagnostics={setDiagnostics} />
          ) : view === "activity" ? (
            <ActivityView key={JSON.stringify([selectedSource, selectedRange])} bridge={bridge} source={selectedSource} range={selectedRange} />
          ) : view === "trust" ? (
            summary && overview ? <><AnalysisQualityNotice quality={costSummaryQuality(summary)} combinedScan /><CostTrustView overview={overview} summary={summary} range={selectedRange} /></> : null
          ) : view === "top" ? (
            summary && overview ? <TopInsightsView overview={overview} summary={summary} history={insightHistory} projects={insightProjects} warnings={insightWarnings} /> : null
          ) : view === "limits" ? (
            <QuotaBudgetView quota={quotaOverview} quotaError={quotaError} monthly={monthlySummary} monthlyError={monthlyError} budget={monthlyBudget} onBudgetChange={setMonthlyBudget} onRetry={retry} />
          ) : view === "diagnostics" ? (
            diagnostics ? <DiagnosticsView rows={diagnostics} /> : null
          ) : view === "projects" ? (
            selectedSource === "all"
              ? <section className="state-pane empty-state"><span aria-hidden="true">↳</span><div><h2>Choose one source</h2><p>Choose a concrete source to inspect projects and sessions.</p></div></section>
              : projectsUnsupported
                ? <section className="state-pane empty-state">
                  <span aria-hidden="true">↳</span>
                  <div>
                    <h2>Projects unavailable for {selectedSourceLabel}</h2>
                    <p>This source does not support project drilldown. Choose another usage source or inspect turns and tools.</p>
                    <button type="button" onClick={() => void loadView("activity", selectedSource, selectedRange)}>View activity</button>
                  </div>
                </section>
                : drilldown ? <ProjectView data={drilldown} /> : null
          ) : view === "history" ? (
            selectedSource === "all"
              ? <section className="state-pane empty-state"><span aria-hidden="true">↳</span><div><h2>Choose one source</h2><p>Choose a concrete source to inspect and export daily history.</p></div></section>
              : history ? <HistoryView data={history} exporting={exporting} exportError={exportError} onExport={(format) => void exportHistory(format)} /> : null
          ) : summary && overview ? (
            <div data-testid="overview-content"><OverviewView overview={overview} summary={summary} sourceDescriptor={sourceDescriptor} range={selectedRange} onNavigate={(nextView) => void loadView(nextView, selectedSource, selectedRange)} onChooseSource={() => sourceSelect.current?.focus()} /></div>
          ) : null}
        </main>
        <footer className="workspace-footer"><span><span className="footer-mark">cc.</span> A clearer picture of your AI usage.</span><span>{workspaceScope(view, selectedSourceLabel, selectedRangeLabel)}</span></footer>
      </div>
    </div>
  );
}
