import { hasExactCost, type CostSummary, type ModelCostSummary } from "./bridge";

const integer = new Intl.NumberFormat("en-US");

export function formatTokens(value: number) {
  return integer.format(value);
}

export function formatCost(value: number | null, currency: string) {
  if (value === null) return "Unknown";
  try {
    return new Intl.NumberFormat("en-US", {
      style: "currency",
      currency,
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    }).format(value);
  } catch {
    return "Invalid currency";
  }
}

/** Rounds a share without the unit. A partial share never reads as exactly 0 or 100. */
export function percentLabel(value: number, digits = 1) {
  const rounded = value.toFixed(digits);
  if (value > 0 && Number(rounded) === 0) return `<${10 ** -digits}`;
  if (value < 100 && Number(rounded) === 100) return `>${100 - 10 ** -digits}`;
  return rounded;
}

export function costIsLowerBound(summary: CostSummary) {
  return summary.cost !== null && summary.api_equivalent_cost_coverage?.cost_is_lower_bound === true;
}

export function displayedCost(summary: CostSummary, model?: ModelCostSummary) {
  const row = model ?? summary;
  const amount = formatCost(row.cost, summary.currency);
  if (row.cost === null) return amount;
  if (costIsLowerBound(summary)) return `≥ ${amount}`;
  return hasExactCost(summary) && hasExactCost(row) ? amount : `≈ ${amount}`;
}

export function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}
