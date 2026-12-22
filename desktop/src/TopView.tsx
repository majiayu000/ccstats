import { detectUsageAnomaly, hasExactCost, rankConsumers, type CostSummary, type ProjectDrilldownSummary, type RankedConsumer, type UsageHistory, type UsageOverview } from "./bridge";
import { formatCost, formatTokens } from "./format";
import { AnalysisQualityNotice, costSummaryQuality, projectLabel } from "./shared";

function ConsumerTable({ title, rows, currency }: { title: string; rows: RankedConsumer[]; currency: string }) {
  if (rows.length === 0) return null;
  return (
    <section className="work-pane table-pane consumer-pane">
      <header className="pane-heading"><div><h3>{title}</h3><p>Share uses {rows[0].share_basis} across this complete ranking.</p></div></header>
      <div className="table-scroll"><table>
        <thead><tr><th>#</th><th>Consumer</th><th>Tokens</th><th>Share</th><th>Cost</th></tr></thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.projectPath ?? row.name}>
              <td>{row.rank}</td>
              <td className="identity-cell">{row.projectPath === undefined ? row.name : projectLabel(row.name, row.projectPath)}</td>
              <td>{formatTokens(row.tokens)}</td>
              <td>{row.share.toFixed(1)}%</td>
              <td className={row.cost === null ? "unknown-cost" : "known-cost"}>{formatCost(row.cost, currency)}</td>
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
  const models = rankConsumers(summary.models.map((model) => ({ name: model.model, tokens: model.tokens.total_tokens, cost: hasExactCost(summary) && hasExactCost(model) ? model.cost : null })));
  const sources = rankConsumers(overview.source_overviews?.flatMap((source) => {
    const row = source.summaries.find((candidate) => candidate.range === summary.range);
    return row ? [{ name: source.display_name, tokens: row.tokens.total_tokens, cost: hasExactCost(row) ? row.cost : null }] : [];
  }) ?? []);
  const projectRows = rankConsumers(projects?.projects.map((project) => ({
    name: project.project_name,
    projectPath: project.project_path,
    tokens: project.metrics.tokens.total_tokens,
    cost: hasExactCost(project.metrics) ? project.metrics.cost : null,
  })) ?? []);
  const anomaly = detectUsageAnomaly(history);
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
              <strong>{anomaly.status === "spike" ? "Usage spike detected" : anomaly.status === "normal" ? "No usage spike" : "Not enough history"}</strong>
              {anomaly.date && <p>{anomaly.date}</p>}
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
      <div className="consumer-grid"><ConsumerTable title="Models" rows={models} currency={summary.currency} /><ConsumerTable title="Sources" rows={sources} currency={summary.currency} /><ConsumerTable title="Projects" rows={projectRows} currency={projects?.currency ?? summary.currency} /></div>
    </section>
  );
}
