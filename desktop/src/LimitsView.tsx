import { useEffect, useState } from "react";
import { hasExactCost, type CodexQuotaOverview, type CostSummary } from "./bridge";
import { formatCost, percentLabel } from "./format";
import { AnalysisQualityNotice, costSummaryQuality } from "./shared";

function formatPercent(value: number, projected = false) {
  const rounded = value.toFixed(1);
  // Keep the forecast on the same side of the 90% and 100% status thresholds.
  if (projected && value > 100 && rounded === "100.0") return ">100.0%";
  if (projected && value < 90 && rounded === "90.0") return "<90.0%";
  return `${percentLabel(value)}%`;
}

function formatTimestamp(value: string | null) {
  if (value === null) return "Not projected";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
}

function useExpiredQuota(resetsAt: string | undefined) {
  const deadline = resetsAt ? Date.parse(resetsAt) : Number.NaN;
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!Number.isFinite(deadline)) return;
    let timer: number | undefined;
    const check = () => {
      window.clearTimeout(timer);
      const time = Date.now();
      setNow(time);
      if (time < deadline) {
        timer = window.setTimeout(check, Math.min(deadline - time, 2_147_483_647));
      }
    };

    // Recheck the wall clock when the webview returns from sleep.
    check();
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, [deadline]);

  return Number.isFinite(deadline) && now >= deadline;
}

export function QuotaBudgetView({ quota, quotaError, monthly, monthlyError, budget, onBudgetChange, onRetry }: {
  quota: CodexQuotaOverview | null;
  quotaError: string | null;
  monthly: CostSummary | null;
  monthlyError: string | null;
  onRetry: () => void;
  budget: string;
  onBudgetChange: (value: string) => void;
}) {
  const quotaExpired = useExpiredQuota(quota?.quota.resets_at);
  const limit = Number(budget);
  const minimumBudget = 0.01;
  const validLimit = Number.isFinite(limit) && limit >= minimumBudget;
  const incompleteScan = (monthly?.parse_error_entries ?? 0) > 0;
  const spent = monthly?.cost ?? null;
  const spentIsLowerBound = monthly?.api_equivalent_cost_coverage?.cost_is_lower_bound === true;
  const spentIsExact = monthly !== null && hasExactCost(monthly);
  const spentPrefix = spentIsLowerBound ? "≥ " : spent !== null && !spentIsExact ? "≈ " : "";
  const [asOfYear, asOfMonth, daysElapsed] = monthly?.until?.split("-").map(Number) ?? [];
  const daysInMonth = asOfYear && asOfMonth ? new Date(Date.UTC(asOfYear, asOfMonth, 0)).getUTCDate() : 0;
  const projected = incompleteScan || spent === null || !daysElapsed || !daysInMonth ? null : spent * daysInMonth / daysElapsed;
  const remaining = incompleteScan || spent === null || !validLimit || !spentIsExact ? null : limit - spent;
  // Allow only floating-point noise at the 90% and 100% thresholds.
  // Rounding the forecast to cents here would hide real sub-cent overages.
  // Cap the margin so even very large budgets keep meaningful differences.
  const forecastTolerance = Math.min(limit * (4 * Number.EPSILON), 1e-9);
  const displayedRemaining = remaining !== null && Math.abs(remaining) <= forecastTolerance ? 0 : remaining;
  const budgetStatus = incompleteScan ? "Scan incomplete" : spentIsLowerBound ? "Lower bound" : spent !== null && !spentIsExact ? "Review" : spent === null || projected === null || !validLimit
    ? "Unavailable"
    : projected > limit + forecastTolerance
      ? "Over budget"
      : projected >= limit * 0.9 - forecastTolerance ? "Watch" : "On track";

  return (
    <section className="limits-workbench" aria-labelledby="limits-title">
      {monthly ? <AnalysisQualityNotice quality={costSummaryQuality(monthly)} combinedScan /> : null}
      <header className="work-pane pane-heading limits-heading">
        <div><h2 id="limits-title">Quota and budget</h2><p>Provider quota stays separate from local cost forecasting.</p></div>
      </header>
      <div className="limits-grid">
        <section className="work-pane limit-pane" aria-labelledby="quota-title">
          <header className="pane-heading"><div><h3 id="quota-title">Codex weekly quota</h3><p>Latest provider-reported weekly window.</p></div></header>
          {quota && quotaExpired ? (
            <p className="inline-warning" role="status">This weekly quota snapshot expired at {formatTimestamp(quota.quota.resets_at)}. Refresh the ledger for a current reading.</p>
          ) : quota ? (
            <>
              <div className={`usage-meter ${quota.quota.projected_pct_at_reset > 100 ? "meter-watch" : ""}`} role="progressbar" aria-label="Codex weekly quota used" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(100, Math.max(0, quota.quota.used_pct))}><i style={{ width: `${Math.min(100, Math.max(0, quota.quota.used_pct))}%` }} /></div>
              <dl className="limit-metrics">
                <div><dt>Used</dt><dd data-testid="quota-used">{formatPercent(quota.quota.used_pct)}</dd></div>
                <div><dt>Remaining</dt><dd data-testid="quota-remaining">{formatPercent(quota.quota.remaining_pct)}</dd></div>
                <div><dt>Projected at reset</dt><dd>{formatPercent(quota.quota.projected_pct_at_reset, true)}</dd></div>
                <div><dt>Status</dt><dd>{quota.quota.status.replaceAll("_", " ")}</dd></div>
              </dl>
              <dl className="limit-details">
                <div><dt>Resets</dt><dd>{formatTimestamp(quota.quota.resets_at)}</dd></div>
                <div><dt>Projected depletion</dt><dd>{formatTimestamp(quota.quota.estimated_depletion_at)}</dd></div>
                <div><dt>API-equivalent weekly value</dt><dd data-testid="quota-value">{quota.value_estimate ? formatCost(quota.value_estimate.estimated_weekly_value_usd, "USD") : "Unavailable"}</dd></div>
              </dl>
              {quota.value_estimate_error ? <p className="inline-warning">{quota.value_estimate_error}</p> : null}
            </>
          ) : <p className="inline-warning">{quotaError ?? "Quota snapshot unavailable"}</p>}
        </section>

        <section className="work-pane limit-pane" aria-labelledby="budget-title">
          <header className="pane-heading"><div><h3 id="budget-title">Monthly budget</h3><p>Forecast from confirmed month-to-date cost.</p></div></header>
          {!monthly ? (
            <div className="inline-warning">
              <p role="alert">{monthlyError === null ? "This month is missing from the usage response." : `Monthly usage unavailable: ${monthlyError}`}</p>
              <button type="button" onClick={onRetry}>Try again</button>
            </div>
          ) : null}
          {monthly ? (
            <>
              <p className="limit-note">Budget currency: {monthly.currency}. Amounts stay separate by currency.</p>
              <label className="budget-input">Monthly budget<input aria-label="Monthly budget" type="number" min={minimumBudget} step="0.01" value={budget} onChange={(event) => onBudgetChange(event.target.value)} /></label>
              {!validLimit ? <p className="inline-warning">{limit > 0 ? `Enter a monthly budget of at least ${minimumBudget}.` : "Enter a positive monthly budget."}</p> : null}
            </>
          ) : null}
          {!incompleteScan && validLimit && spentIsExact && spent !== null ? <div className={`usage-meter ${spent > limit + forecastTolerance ? "meter-watch" : ""}`} role="progressbar" aria-label="Monthly budget used" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(100, Math.max(0, spent / limit * 100))}><i style={{ width: `${Math.min(100, Math.max(0, spent / limit * 100))}%` }} /></div> : null}
          <dl className="limit-metrics">
            <div><dt>{incompleteScan ? "Spend in parsed records" : "Spent"}</dt><dd data-testid="budget-spent">{spentPrefix}{formatCost(spent, monthly?.currency ?? "USD")}</dd></div>
            <div><dt>Remaining</dt><dd data-testid="budget-remaining">{formatCost(displayedRemaining, monthly?.currency ?? "USD")}</dd></div>
            <div><dt>Month-end forecast</dt><dd>{projected === null ? "" : spentPrefix}{formatCost(projected, monthly?.currency ?? "USD")}</dd></div>
            <div><dt>Status</dt><dd>{budgetStatus}</dd></div>
          </dl>
          <p className="limit-note">{daysElapsed && daysInMonth ? `${daysElapsed} of ${daysInMonth} days elapsed. ` : null}Unknown costs remain unknown.</p>
        </section>
      </div>
    </section>
  );
}
