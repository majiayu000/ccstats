import { hasExactCost, type CostSummary, type SourceDescriptor, type TokenBreakdown, type UsageOverview, type UsageRange } from "./bridge";
import { formatCost, formatTokens } from "./format";
import { Icon } from "./Icon";
import type { AnalyticsView } from "./App";
import { EmptyState } from "./shared";

function QualityStatus({ summary }: { summary: CostSummary }) {
  const hasWarnings = summary.skipped_entries > 0 || summary.parse_error_entries > 0;

  return (
    <aside className={`quality-status ${hasWarnings ? "quality-warning" : ""}`} role="status">
      <span className="quality-symbol" aria-hidden="true">{hasWarnings ? "!" : "✓"}</span>
      <div>
        <strong>{hasWarnings ? "Review needed" : "Ledger healthy"}</strong>
        <p>
          {hasWarnings
            ? `${summary.skipped_entries} deduplicated · ${summary.parse_error_entries} malformed in combined scan`
            : `${summary.valid_entries} records reconciled with no parse warnings`}
        </p>
      </div>
      <dl>
        <div><dt>Valid</dt><dd>{formatTokens(summary.valid_entries)}</dd></div>
        <div><dt>Deduped</dt><dd>{formatTokens(summary.skipped_entries)}</dd></div>
        <div><dt>Scan malformed</dt><dd>{formatTokens(summary.parse_error_entries)}</dd></div>
      </dl>
    </aside>
  );
}

function costIsLowerBound(summary: CostSummary) {
  return summary.cost !== null && summary.api_equivalent_cost_coverage?.cost_is_lower_bound === true;
}

function displayedCost(summary: CostSummary) {
  return `${costIsLowerBound(summary) ? "≥ " : summary.cost !== null && !hasExactCost(summary) ? "≈ " : ""}${formatCost(summary.cost, summary.currency)}`;
}

function TokenMap({ tokens }: { tokens: TokenBreakdown }) {
  const buckets = [
    { label: "Input", value: tokens.input_tokens, tone: "input", color: "#ca6546" },
    { label: "Output", value: tokens.output_tokens, tone: "output", color: "#e9ae89" },
    { label: "Reasoning", value: tokens.reasoning_tokens, tone: "reasoning", color: "#6d7f91" },
    { label: "Cache write", value: tokens.cache_creation_tokens, tone: "cache-write", color: "#c9bc9e" },
    { label: "Cache read", value: tokens.cache_read_tokens, tone: "cache-read", color: "#718477" },
    ...(tokens.reported_total_adjustment !== 0 ? [{ label: "Provider adjustment", value: tokens.reported_total_adjustment, tone: "adjustment", color: "#a494af" }] : []),
  ];
  const positiveTotal = buckets.reduce((sum, bucket) => sum + Math.max(bucket.value, 0), 0);
  let offset = 0;
  return (
    <div className="composition-layout">
      <div className="composition-ring">
        <svg viewBox="0 0 200 200" role="img" aria-label="Token composition; exact values in the legend">
          <circle cx="100" cy="100" r="82" fill="none" stroke="var(--line)" strokeWidth="20" />
          {buckets.filter((bucket) => bucket.value > 0).map((bucket) => {
            const share = bucket.value / positiveTotal * 100;
            const start = offset;
            offset += share;
            return <circle key={bucket.tone} cx="100" cy="100" r="82" fill="none" stroke={bucket.color} strokeWidth="20" pathLength="100" strokeDasharray={`${share} ${100 - share}`} strokeDashoffset={-start} transform="rotate(-90 100 100)" />;
          })}
        </svg>
        <div className="ring-label"><span>Token mix</span><strong>{new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 2 }).format(tokens.total_tokens)}</strong><small>Total tokens</small></div>
      </div>
      <dl className="token-key">
        {buckets.map((bucket) => <div key={bucket.tone}><dt><i className={`key-${bucket.tone}`} />{bucket.label}</dt><dd>{formatTokens(bucket.value)}</dd></div>)}
      </dl>
      {tokens.reported_total_adjustment < 0 ? <p className="token-adjustment-note">The provider-reported total is {formatTokens(Math.abs(tokens.reported_total_adjustment))} tokens below the named components. The total remains authoritative; the ring shows positive components.</p> : null}
    </div>
  );
}

function modelShareLabel(share: number, digits: 0 | 1) {
  const rounded = share.toFixed(digits);
  if (share > 0 && Number(rounded) === 0) return digits === 0 ? "<1" : "<0.1";
  if (share < 100 && Number(rounded) === 100) return digits === 0 ? ">99" : ">99.9";
  return rounded;
}

function ModelTable({ summary }: { summary: CostSummary }) {
  return (
    <section className="work-pane table-pane" aria-labelledby="models-title">
      <header className="pane-heading">
        <div><h2 id="models-title">Models</h2><p>Provider model attribution for this period.</p></div>
        <span>{summary.models.length} observed</span>
      </header>
      <div className="table-scroll">
        <table>
          <thead><tr><th>Model</th><th>Input</th><th>Output</th><th>Cache</th><th>Total</th><th>Cost</th></tr></thead>
          <tbody>
            {summary.models.map((model) => (
              <tr key={model.model}>
                <td className="identity-cell">{model.model}</td>
                <td>{formatTokens(model.tokens.input_tokens)}</td>
                <td>{formatTokens(model.tokens.output_tokens)}</td>
                <td>{formatTokens(model.tokens.cache_read_tokens)}</td>
                <td>{formatTokens(model.tokens.total_tokens)}</td>
                <td className={hasExactCost(summary) && hasExactCost(model) ? "known-cost" : "unknown-cost"}>{costIsLowerBound(summary) ? "≥ " : model.cost !== null && (!hasExactCost(summary) || !hasExactCost(model)) ? "≈ " : ""}{formatCost(model.cost, summary.currency)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function SourceTable({ overview, range }: { overview: UsageOverview; range: UsageRange }) {
  const rows = overview.source_overviews?.map((source) => ({
    source,
    summary: source.summaries.find((candidate) => candidate.range === range),
  })).filter((row): row is { source: UsageOverview; summary: CostSummary } => row.summary !== undefined) ?? [];

  if (rows.length === 0) return null;
  return (
    <section className="work-pane table-pane" aria-labelledby="sources-title">
      <header className="pane-heading">
        <div><h2 id="sources-title">Sources</h2><p>Every ready AI ledger included in the total.</p></div>
        <span>{rows.length} scanned</span>
      </header>
      <div className="table-scroll">
        <table>
          <thead><tr><th>Source</th><th>Records</th><th>Tokens</th><th>Cost</th></tr></thead>
          <tbody>
            {rows.map(({ source, summary }) => (
              <tr key={source.source_name}>
                <td className="identity-cell">{source.display_name}</td>
                <td>{formatTokens(summary.valid_entries)}</td>
                <td>{formatTokens(summary.tokens.total_tokens)}</td>
                <td className={hasExactCost(summary) ? "known-cost" : "unknown-cost"}>{displayedCost(summary)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

export function OverviewView({ overview, summary, sourceDescriptor, range, onNavigate, onChooseSource }: {
  overview: UsageOverview;
  summary: CostSummary;
  sourceDescriptor: SourceDescriptor | null;
  range: UsageRange;
  onNavigate: (view: AnalyticsView) => void;
  onChooseSource: () => void;
}) {
  const allSources = overview.source_name === "all";
  const models = [...summary.models].sort((a, b) => b.tokens.total_tokens - a.tokens.total_tokens);
  const modelTokens = models.reduce((sum, model) => sum + model.tokens.total_tokens, 0);
  const leadingShare = modelTokens > 0 && models[0] ? models[0].tokens.total_tokens / modelTokens * 100 : 0;
  const reportMetadata = <div className="report-meta"><div><span className="source-beacon" /><strong>{overview.display_name}</strong><span> / {range.replaceAll("_", " ")}</span></div><span>Updated {new Date(overview.generated_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</span></div>;
  if (summary.valid_entries === 0 && summary.tokens.total_tokens === 0) {
    return <>{reportMetadata}<EmptyState source={overview.display_name} range={range.replaceAll("_", " ")} parseErrors={summary.parse_error_entries} /></>;
  }
  return (
    <>
      {reportMetadata}
      <section className="metric-grid" aria-label="Usage snapshot">
        <article className="metric-card metric-primary"><div className="metric-label"><span>Total tokens</span><Icon name="activity" /></div><strong data-testid="total-tokens">{formatTokens(summary.tokens.total_tokens)}</strong><small><span className="metric-dot" />Across {summary.models.length} observed {summary.models.length === 1 ? "model" : "models"}</small></article>
        <article className="metric-card"><div className="metric-label"><span>{costIsLowerBound(summary) ? "Cost lower bound" : hasExactCost(summary) ? "Total cost" : "Cost to review"}</span><Icon name="trust" /></div><strong data-testid="total-cost" className={hasExactCost(summary) ? "" : "unknown-cost"}>{displayedCost(summary)}</strong><small data-testid={costIsLowerBound(summary) ? "cost-coverage" : undefined}>{costIsLowerBound(summary) && summary.api_equivalent_cost_coverage ? `${formatTokens(summary.api_equivalent_cost_coverage.priced_tokens)} / ${formatTokens(summary.api_equivalent_cost_coverage.total_tokens)} tokens priced (${summary.api_equivalent_cost_coverage.percent.toFixed(1)}%)` : summary.cost === null ? "Pricing is not available" : `${summary.pricing_source.replaceAll("_", " ")} pricing · ${summary.currency}`}</small></article>
        <article className="metric-card"><div className="metric-label"><span>Cache hit rate</span><Icon name="refresh" /></div><strong>{summary.tokens.cache_hit_rate === null ? "—" : summary.tokens.cache_hit_rate.toFixed(1)}{summary.tokens.cache_hit_rate !== null ? <em>%</em> : null}</strong><small>{formatTokens(summary.tokens.cache_read_tokens)} tokens reused</small></article>
        <article className="metric-card"><div className="metric-label"><span>Parsed records</span><Icon name="history" /></div><strong>{formatTokens(summary.valid_entries)}</strong><small>{overview.elapsed_ms.toFixed(1)} ms to scan this ledger</small></article>
      </section>

      <section className="overview-workbench">
        <article className="work-pane token-map-pane"><header className="pane-heading"><div><span className="eyebrow">THE BREAKDOWN</span><h2>Where your tokens go</h2></div><span className="subtle-tag">Tokens</span></header><TokenMap tokens={summary.tokens} /></article>
        <article className="work-pane model-distribution"><header className="pane-heading"><div><span className="eyebrow">MODEL MIX</span><h2>Your most-used models</h2></div><Icon name="top" /></header>
          {models.length > 0 ? (
            <>
              {modelTokens > 0 ? (
                <p className="model-insight"><strong>{modelShareLabel(leadingShare, 0)}<span>%</span></strong><span>of model-attributed tokens<br />from <b>{models[0].model}</b></span></p>
              ) : <p className="evidence-note">No model-attributed tokens in this period.</p>}
              <ol className="model-bars">
                {models.slice(0, 4).map((model, index) => (
                  <li key={model.model}>
                    <div>
                      <span><i className={`model-dot model-color-${index}`} />{model.model}</span>
                      <strong>{modelTokens > 0 ? `${modelShareLabel(model.tokens.total_tokens / modelTokens * 100, 1)}%` : "—"}</strong>
                    </div>
                    <div className="model-track"><i className={`model-color-${index}`} style={{ width: `${modelTokens > 0 ? model.tokens.total_tokens / modelTokens * 100 : 0}%` }} /></div>
                  </li>
                ))}
              </ol>
            </>
          ) : <p className="evidence-note">No model attribution was recorded for this period.</p>}
          <button className="text-action" onClick={() => onNavigate("top")}>Explore consumers <Icon name="arrow" /></button>
        </article>
      </section>
      <div className="quality-row"><QualityStatus summary={summary} /><button className="text-action" onClick={() => onNavigate("trust")}>Inspect pricing <Icon name="arrow" /></button></div>
      <SourceTable overview={overview} range={range} />
      <ModelTable summary={summary} />
      <aside className="explore-banner">
        <div className="banner-icon"><Icon name="projects" /></div>
        <div>
          <strong>Follow the numbers back to the work.</strong>
          <p>{allSources
            ? "Choose one usage source to inspect its turns or available projects."
            : sourceDescriptor?.has_projects
              ? "Explore the projects and sessions behind this usage."
              : "Inspect the recorded model turns behind this usage."}</p>
        </div>
        {allSources ? (
          <button type="button" onClick={onChooseSource}>Choose source<Icon name="arrow" /></button>
        ) : (
          <button type="button" onClick={() => onNavigate(sourceDescriptor?.has_projects ? "projects" : "activity")}>
            {sourceDescriptor?.has_projects ? "Open explorer" : "View activity"}<Icon name="arrow" />
          </button>
        )}
      </aside>
    </>
  );
}
