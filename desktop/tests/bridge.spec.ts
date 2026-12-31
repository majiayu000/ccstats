import { expect, test } from "@playwright/test";
import {
  aggregateUsageOverviews,
  rankConsumers,
  type CostSummary,
  type TokenBreakdown,
  type UsageOverview,
  type UsageRange,
} from "../src/bridge";

function tokens(input: number, cacheRead: number, cacheHitRate: number | null): TokenBreakdown {
  return {
    input_tokens: input,
    output_tokens: 0,
    reasoning_tokens: 0,
    cache_creation_tokens: 0,
    cache_creation_1h_tokens: 0,
    cache_read_tokens: cacheRead,
    reported_total_adjustment: 0,
    cache_hit_rate: cacheHitRate,
    total_tokens: input + cacheRead,
  };
}

function overview(name: string, tokenCounts: TokenBreakdown): UsageOverview {
  const summary = (range: UsageRange): CostSummary => ({
    range,
    since: "2026-09-02",
    until: "2026-09-02",
    currency: "USD",
    cost: 0,
    cost_usd: 0,
    estimated_cost: null,
    estimated_cost_usd: null,
    cost_kind: "real",
    pricing_source: "recorded",
    api_equivalent_cost_coverage: null,
    tokens: { ...tokenCounts },
    models: [{
      model: "shared-model",
      cost: 0,
      cost_usd: 0,
      estimated_cost: null,
      estimated_cost_usd: null,
      cost_kind: "real",
      pricing_source: "recorded",
      tokens: { ...tokenCounts },
    }],
    valid_entries: 1,
    skipped_entries: 0,
    parse_error_entries: 0,
    elapsed_ms: 1,
  });

  return {
    source: name,
    source_name: name,
    display_name: name,
    currency: "USD",
    generated_at: "2026-09-02T00:00:00Z",
    summaries: [summary("today"), summary("this_week"), summary("this_month")],
    elapsed_ms: 3,
  };
}

test("an unpriced observed zero-token record does not become free in All Sources", () => {
  const unpriced = overview("unpriced", tokens(0, 0, null));
  const paid = overview("paid", tokens(100, 0, null));
  const quiet = overview("quiet", tokens(0, 0, null));
  for (const row of unpriced.summaries) {
    row.cost = row.cost_usd = row.models[0].cost = row.models[0].cost_usd = null;
    row.pricing_source = row.models[0].pricing_source = "unknown";
  }
  for (const row of paid.summaries) {
    row.cost = row.cost_usd = row.models[0].cost = row.models[0].cost_usd = 3;
  }
  for (const row of quiet.summaries) {
    row.valid_entries = 0;
    row.models = [];
    row.cost = row.cost_usd = null;
  }
  for (const inputs of [[unpriced], [unpriced, paid]]) {
    for (const row of aggregateUsageOverviews(inputs).summaries) {
      expect([row.cost, row.cost_usd, row.models[0].cost, row.models[0].cost_usd]).toEqual([null, null, null, null]);
    }
  }
  for (const row of aggregateUsageOverviews([paid, quiet]).summaries) {
    expect([row.cost, row.cost_usd, row.models[0].cost, row.models[0].cost_usd]).toEqual([3, 3, 3, 3]);
  }
});

test("recorded zero costs use token shares across the full ranking", () => {
  const rows = [
    { name: "small", tokens: 100, cost: 0 },
    { name: "large", tokens: 600, cost: 0 },
    { name: "medium", tokens: 300, cost: 0 },
  ];

  expect(rankConsumers(rows, 2)).toEqual([
    { ...rows[1], rank: 1, share_basis: "tokens", share: 60 },
    { ...rows[2], rank: 2, share_basis: "tokens", share: 30 },
  ]);
});

test("a positive total still uses known costs even with a free row", () => {
  const rows = [{ name: "free", tokens: 900, cost: 0 }, { name: "paid", tokens: 100, cost: 1 }];
  expect(rankConsumers(rows)).toEqual([
    { ...rows[1], rank: 1, share_basis: "cost", share: 100 },
    { ...rows[0], rank: 2, share_basis: "cost", share: 0 },
  ]);
});

test("a zero-cost empty ledger has finite zero shares", () => {
  const rows = [{ name: "idle", tokens: 0, cost: 0 }];
  expect(rankConsumers(rows)).toEqual([{ ...rows[0], rank: 1, share_basis: "tokens", share: 0 }]);
});

test("cache aggregation excludes sources without cache-hit evidence", () => {
  const aggregate = aggregateUsageOverviews([
    overview("cache-aware", tokens(50, 50, 50)),
    overview("cache-opaque", tokens(900, 0, null)),
  ]);

  for (const summary of aggregate.summaries) {
    expect(summary.tokens.total_tokens).toBe(1_000);
    expect(summary.tokens.cache_hit_rate).toBe(50);
    expect(summary.models[0].tokens.total_tokens).toBe(1_000);
    expect(summary.models[0].tokens.cache_hit_rate).toBe(50);
  }
});

test("a separate proxy estimate cannot turn the All Sources total into a lower bound", () => {
  const partial = overview("partial", tokens(100, 0, null));
  const other = overview("other", tokens(80, 0, null));
  for (const row of partial.summaries) {
    row.cost = row.cost_usd = row.models[0].cost = row.models[0].cost_usd = 4;
    row.api_equivalent_cost_coverage = {
      total_tokens: 100, priced_tokens: 40, percent: 40, complete: false, cost_is_lower_bound: true,
    };
  }
  for (const kind of ["real", "estimated_proxy", "mixed"]) {
    for (const row of other.summaries) {
      for (const evidence of [row, row.models[0]]) {
        evidence.cost = evidence.cost_usd = 12;
        evidence.cost_kind = kind;
        evidence.estimated_cost = evidence.estimated_cost_usd = kind === "real" ? null : kind === "mixed" ? 6 : 12;
      }
    }
    for (const pair of [[partial, other], [other, partial]]) {
      for (const row of aggregateUsageOverviews(pair).summaries) {
        expect(row.cost).toBe(16);
        expect(row.api_equivalent_cost_coverage).toEqual({
          ...partial.summaries[0].api_equivalent_cost_coverage,
          cost_is_lower_bound: kind === "real",
        });
      }
    }
  }
});
