import { type UsageHistory } from "./bridge";
import { formatCost, formatTokens } from "./format";
import { AnalysisQualityNotice, EmptyState } from "./shared";

export function HistoryView({ data, exporting, exportError, onExport }: { data: UsageHistory; exporting: boolean; exportError: string | null; onExport: (format: "csv" | "json") => void }) {
  const maxTokens = Math.max(...data.points.map((point) => point.tokens.total_tokens), 1);

  if (data.points.length === 0 && data.quality.parse_error_entries > 0) return <AnalysisQualityNotice quality={data.quality} />;
  if (data.points.length === 0) return <EmptyState source={data.display_name} range={data.range.replaceAll("_", " ")} parseErrors={0} />;

  // Use civil day numbers, not elapsed local time (which changes across DST).
  const days = data.points.map(({ date }) => Date.parse(`${date}T00:00:00Z`) / 86_400_000);
  const firstDay = days[0];
  const span = days[days.length - 1] - firstDay + 1;
  // The desktop only requests Today, This week, or This month.
  const calendarSlots = span >= data.points.length && span <= 31
    && days.every((day, index) => Number.isInteger(day) && (index === 0 || day > days[index - 1]));
  const slots = calendarSlots ? span : data.points.length;
  const blankDays = slots - data.points.length;
  return (
    <><AnalysisQualityNotice quality={data.quality} /><section className="work-pane history-workbench" aria-labelledby="history-title">
      <header className="pane-heading history-heading">
        <div><h2 id="history-title">History</h2><p>Daily token totals with exact records below.</p></div>
        <div className="export-actions"><button type="button" disabled={exporting} onClick={() => onExport("csv")}>Export CSV</button><button type="button" disabled={exporting} onClick={() => onExport("json")}>Export JSON</button></div>
      </header>
      {exportError ? <p className="inline-warning" role="alert">{exportError}</p> : null}
      <figure className="history-chart">
          <div className="chart-plot" role="group" aria-label="Token history chart" style={{ gridTemplateColumns: `repeat(${slots}, minmax(0, 1fr))`, minWidth: `${slots * 46}px` }}>
          {data.points.map((point, index) => (
            <div className="chart-slot" key={point.date} style={{ gridColumn: calendarSlots ? days[index] - firstDay + 1 : index + 1, gridRow: 1 }} title={`${point.date}: ${formatTokens(point.tokens.total_tokens)} tokens`}>
              <span className="chart-value">{formatTokens(point.tokens.total_tokens)}</span>
              <i style={{ height: `${(point.tokens.total_tokens / maxTokens) * 100}%` }} />
              <small>{point.date.slice(5)}</small>
            </div>
          ))}
        </div>
        <figcaption>
          All bars share a zero baseline.{" "}
          {blankDays > 0 ? `${formatTokens(blankDays)} calendar ${blankDays === 1 ? "day has" : "days have"} no records between the first and last entries. An empty slot does not indicate zero usage.` : "Dates without records are not fabricated."}
        </figcaption>
      </figure>
      <div className="table-scroll">
        <table>
          <thead><tr><th>Date</th><th>Records</th><th>Input</th><th>Output</th><th>Total</th><th>Cost</th></tr></thead>
          <tbody>
            {data.points.map((point) => (
              <tr key={point.date}>
                <td className="identity-cell">{point.date}</td>
                <td>{formatTokens(point.records)}</td>
                <td>{formatTokens(point.tokens.input_tokens)}</td>
                <td>{formatTokens(point.tokens.output_tokens)}</td>
                <td>{formatTokens(point.tokens.total_tokens)}</td>
                <td className={point.cost_status === "known" ? "known-cost" : "unknown-cost"}>{point.api_equivalent_cost_coverage?.cost_is_lower_bound ? "≥ " : point.cost_status === "partial" ? "≈ " : ""}{formatCost(point.cost, point.currency)}<small>{point.pricing_source}</small></td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section></>
  );
}
