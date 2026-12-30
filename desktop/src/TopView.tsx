import { detectUsageAnomaly, hasExactCost, rankConsumers, type CostEvidence, type CostSummary, type ProjectDrilldownSummary, type RankedConsumer, type UsageHistory, type UsageOverview } from "./bridge";
import { formatCost, formatTokens, percentLabel } from "./format";
import { AnalysisQualityNotice, costSummaryQuality, projectLabel } from "./shared";

function rankTable(input: Parameters<typeof rankConsumers>[0]) {
  return { rows: rankConsumers(input), totalRows: input.length };
}

function consumerCost(row: CostEvidence, scope: CostEvidence = row) {
  // Only trusted costs may rank consumers. Preserve review amounts separately.
  if (row.cost === null || (hasExactCost(scope) && hasExactCost(row))) return { cost: row.cost };
  const lowerBound = scope.cost !== null && scope.api_equivalent_cost_coverage?.cost_is_lower_bound === true;
  return { cost: null, reviewCost: { amount: row.cost, lowerBound } };
}

function consumerAmount(row: RankedConsumer, currency: string) {
  if (!row.reviewCost) return formatCost(row.cost, currency);
  return `${row.reviewCost.lowerBound ? "≥ " : "≈ "}${formatCost(row.reviewCost.amount, currency)}`;
}

function ConsumerTable({ title, rows, totalRows, currency, incomplete = false }: { title: string; rows: RankedConsumer[]; totalRows: number; currency: string; incomplete?: boolean }) {
  if (rows.length === 0) return null;
  // Cost ranking requires positive cost; otherwise the first row has the most tokens.
  const hasDenominator = rows[0].share_basis === "cost" || rows[0].tokens > 0;
  return (
    <section className="work-pane table-pane consumer-pane">
      <header className="pane-heading"><div><h3>{title}</h3><p>{rows.length < totalRows && `Showing ${formatTokens(rows.length)} of ${formatTokens(totalRows)}. `}{!hasDenominator
        ? "Share unavailable: the ranked rows have no recorded tokens."
        : rows.length < totalRows
          ? `Shares use ${rows[0].share_basis} across ${incomplete ? "available project data" : "all ranked rows"}.`
          : `Share uses ${rows[0].share_basis} across ${incomplete ? "available project data" : "this complete ranking"}.`}</p>
        {rows.some((row) => row.reviewCost) && <p>Amounts marked ≈ (review) or ≥ (lower bound) do not determine rank.</p>}</div></header>
      <div className="table-scroll"><table>
        <thead><tr><th>#</th><th>Consumer</th><th>Tokens</th><th>Share</th><th>Cost</th></tr></thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.projectPath ?? row.name}>
              <td>{row.rank}</td>
              <td className="identity-cell">{row.projectPath === undefined ? row.name : projectLabel(row.name, row.projectPath)}</td>
              <td>{formatTokens(row.tokens)}</td>
              <td>{hasDenominator ? `${percentLabel(row.share)}%` : "—"}</td>
              <td className={row.cost === null ? "unknown-cost" : "known-cost"}>{consumerAmount(row, currency)}</td>
            </tr>
          ))}
        </tbody>
      </table></div>
    </section>
  );
}

function formatAnomalyChange(change: number | null) {
  if (change === null) return "—";
  const label = `${change.toFixed(1)}%`;
  // Classification uses unrounded totals. Don't round a near miss into a doubling or a complete drop.
  if (change < 100 && label === "100.0%") return "<100.0%";
  if (change > -100 && label === "-100.0%") return ">-100.0%";
  if (change !== 0 && (label === "0.0%" || label === "-0.0%")) return `${Number(change.toPrecision(2))}%`;
  return label;
}

export function TopInsightsView({ overview, summary, history, projects, warnings }: { overview: UsageOverview; summary: CostSummary; history: UsageHistory | null; projects: ProjectDrilldownSummary | null; warnings: string[] }) {
  const models = rankTable(summary.models.map((model) => ({ name: model.model, tokens: model.tokens.total_tokens, ...consumerCost(model, summary) })));
  const sources = rankTable(overview.source_overviews?.flatMap((source) => {
    const row = source.summaries.find((candidate) => candidate.range === summary.range);
    return row ? [{ name: source.display_name, tokens: row.tokens.total_tokens, ...consumerCost(row) }] : [];
  }) ?? []);
  const projectRows = rankTable(projects?.projects.map((project) => ({
    name: project.project_name,
    projectPath: project.project_path,
    tokens: project.metrics.tokens.total_tokens,
    ...consumerCost(project.metrics),
  })) ?? []);
  const projectErrors = projects?.quality.parse_error_entries ?? 0;
  const projectWarning = projectErrors > 0
    ? `Project scan: ${formatTokens(projectErrors)} malformed ${projectErrors === 1 ? "record" : "records"}. ${projectRows.rows.length ? "Project ranking may be incomplete." : "No project rows returned; usage is uncertain."}`
    : null;
  const anomaly = detectUsageAnomaly(history);
  const historyErrors = history?.quality.parse_error_entries ?? 0;
  return (
    <section className="top-workbench" aria-labelledby="top-title">
      <AnalysisQualityNotice quality={costSummaryQuality(summary)} combinedScan />
      <header className="work-pane pane-heading top-heading"><div><h2 id="top-title">Top consumers</h2><p>Ranked by cost when every row is priced and total cost is positive; otherwise by tokens.</p></div></header>
      <aside className={`work-pane anomaly-pane anomaly-${anomaly.status}`} role="status" aria-label="Usage spike comparison">
        {!history ? (
          <div>
            <strong>Spike check unavailable</strong>
            <p>{overview.source_name === "all" ? "Choose one source to compare daily usage." : "Could not read usage history. Refresh the ledger to try again."}</p>
          </div>
        ) : (
          <>
            <div>
              <strong>{anomaly.status === "spike" ? "Usage spike detected" : anomaly.status === "normal" ? "No usage spike" : "Not enough history"}{historyErrors > 0 ? " (available records only)" : ""}</strong>
              {anomaly.date && <p>{anomaly.date}</p>}
              {historyErrors > 0 && <p>History scan: {formatTokens(historyErrors)} malformed {historyErrors === 1 ? "record" : "records"}. Their dates are unknown; the comparison may be incomplete.</p>}
              <p>{anomaly.status === "insufficient" ? "This comparison needs four complete days with usage." : "Days without usage are excluded."}</p>
            </div>
            <dl>
              <div><dt>Latest</dt><dd>{anomaly.tokens === null ? "—" : formatTokens(anomaly.tokens)}</dd></div>
              <div>
                <dt>{anomaly.baseline_tokens === null ? "Baseline" : `Average of ${anomaly.sample_days} prior daily totals`}</dt>
                <dd>{anomaly.baseline_tokens === null ? "—" : formatTokens(Math.round(anomaly.baseline_tokens))}</dd>
              </div>
              <div><dt>Change</dt><dd data-testid="anomaly-change">{formatAnomalyChange(anomaly.change_pct)}</dd></div>
            </dl>
          </>
        )}
      </aside>
      {warnings.map((warning) => <p className="inline-warning" key={warning}>{warning}</p>)}
      {projectWarning && <p className="inline-warning" role={projectRows.rows.length ? "status" : "alert"}>{projectWarning}</p>}
      <div className="consumer-grid"><ConsumerTable title="Models" {...models} currency={summary.currency} /><ConsumerTable title="Sources" {...sources} currency={summary.currency} /><ConsumerTable title="Projects" {...projectRows} incomplete={projectWarning !== null} currency={projects?.currency ?? summary.currency} /></div>
    </section>
  );
}
