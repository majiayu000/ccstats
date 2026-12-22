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

export function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}
