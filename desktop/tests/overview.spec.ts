import { expect, test } from "@playwright/test";
import { injectBridge } from "./fixtures/overview-bridge";

test("loads the audit overview and preserves unknown cost", async ({ page }) => {
  await injectBridge(page, { delay: 2_000 });
  await page.goto("/", { waitUntil: "domcontentloaded" });

  await expect(page.getByText("Auditing registered sources…")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Usage overview" })).toBeVisible();
  await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
  await expect(page.getByTestId("total-cost")).toHaveText("Unknown");
  await expect(page.getByRole("cell", { name: "Unknown" })).toBeVisible();
});

test("reconciles a provider-authoritative total adjustment", async ({ page }) => {
  await injectBridge(page, { totalAdjustment: true });
  await page.goto("/");

  await expect(page.getByText("Provider adjustment")).toBeVisible();
  await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
});

test("explains pricing provenance and partial API-equivalent coverage", async ({ page }) => {
  await injectBridge(page);
  await page.addInitScript(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageOverview;
    bridge.usageOverview = async (source) => {
      const result = await original(source);
      return { ...result, summaries: result.summaries.map((summary) => summary.range === "this_month" ? { ...summary, pricing_source: "fallback" } : summary) };
    };
  });
  await page.goto("/");

  await page.getByRole("button", { name: "Cost evidence" }).click();
  await expect(page.getByRole("heading", { name: "Cost evidence" })).toBeVisible();
  await expect(page.getByTestId("trust-displayed-cost")).toHaveText("Unknown");
  await expect(page.getByTestId("trust-pricing-source")).toHaveText("Unknown");

  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByTestId("trust-pricing-source")).toHaveText("Stale price catalog");
  await expect(page.getByTestId("trust-coverage")).toHaveText("75.0%");
  await expect(page.getByText("Displayed cost is a lower bound")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Source evidence" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Model evidence" })).toBeVisible();
  await expect(page.getByRole("row", { name: /claude-sonnet-4-6/ })).toContainText("≥ $7.42");

  await page.getByRole("button", { name: "This month" }).click();
  await expect(page.getByTestId("trust-displayed-cost")).toHaveText("≈ $18.90");
  const sourceCost = page.getByRole("row", { name: /Claude Code/ }).getByRole("cell", { name: "≈ $18.90", exact: true });
  await expect(sourceCost).toHaveClass("unknown-cost");
  await page.getByRole("button", { name: "Overview" }).click();
  await expect(page.getByTestId("total-cost")).toHaveText("≈ $18.90");
  await page.getByRole("button", { name: "Top" }).click();
  await expect(page.getByText("Share uses tokens across this complete ranking.").first()).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test("keeps core evidence in the first viewport and reflows without page overflow", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  const total = await page.getByTestId("total-tokens").boundingBox();
  expect(total?.y).toBeLessThan(650);

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.getByLabel("Usage source")).toBeVisible();
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test("switches windows and sources, then refreshes", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByTestId("total-tokens")).toHaveText("8,420");
  await expect(page.getByTestId("total-cost")).toContainText("7.42");

  await page.getByLabel("Usage source").selectOption("codex");
  await expect(page.getByRole("cell", { name: "gpt-5" })).toBeVisible();
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect
    .poll(() => page.evaluate(() => window.__CCSTATS_TEST_CALLS__))
    .toEqual(["claude", "codex", "codex"]);
});

test("surfaces data quality warnings", async ({ page }) => {
  await injectBridge(page, { qualityWarning: true });
  await page.goto("/");

  await expect(page.getByRole("status")).toContainText("Review needed");
  await expect(page.getByRole("status")).toContainText("2 deduplicated");
  await expect(page.getByRole("status")).toContainText("1 malformed");
});

test("shows a recoverable error without fallback data", async ({ page }) => {
  await injectBridge(page, { fail: true });
  await page.goto("/");

  await expect(page.getByRole("alert")).toContainText("ledger is unavailable");
  await expect(page.getByTestId("overview-content")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Try again" })).toBeVisible();
});

test("reports a missing requested range instead of leaving the page blank", async ({ page }) => {
  await injectBridge(page, { omitWeek: true });
  await page.goto("/");

  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByRole("alert")).toContainText("This week is missing from the usage response");
});

test("does not attribute combined-scan parse errors to the selected period", async ({ page }) => {
  await injectBridge(page, { allMalformed: true });
  await page.goto("/");

  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "No valid Claude Code records in this window." })).toBeVisible();
  await expect(page.getByTestId("unattributed-parse-errors")).toContainText("3 malformed records were rejected during the combined scan");
  await expect(page.getByTestId("unattributed-parse-errors")).toContainText("cannot be assigned to today");
  await expect(page.getByText("ledger is quiet")).toHaveCount(0);
});

test("shows each view's actual scope without resetting the chosen period", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  const footer = page.getByRole("contentinfo");
  const open = (name: string) => page.getByRole("button", { name, exact: true }).click();

  await expect(page.getByTestId("overview-content")).toBeVisible();
  await open("This month");
  await expect(footer).toContainText("Claude Code · This month");
  await open("Live");
  await expect(page.getByTestId("live-total-tokens")).toHaveText("1,240");
  await expect(footer).toContainText("Claude Code · Today");
  await open("Limits");
  await expect(footer).toContainText("Weekly Codex quota · Monthly budget for Claude Code");
  await open("Diagnostics");
  await expect(footer).toContainText("All registered sources");
  await open("Machines");
  await expect(footer).toContainText("Machine snapshots · Today, this week, this month");

  await open("Overview");
  await expect(page.getByRole("button", { name: "This month" })).toHaveAttribute("aria-pressed", "true");
  await expect(footer).toContainText("Claude Code · This month");
});

test("keeps model mix shares distinct from rounded limits and absent denominators", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  const bars = page.locator(".model-bars strong");
  const lead = page.locator(".model-insight > strong");
  await expect(bars).toHaveText(["100.0%"]);
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageOverview;
    bridge.usageOverview = async (source) => {
      const result = await original(source);
      for (const summary of result.summaries) {
        const counts = { today: [1, 9_999], this_week: [4, 996], this_month: [0, 0] }[summary.range];
        const tokens = (total: number) => ({
          ...summary.tokens, input_tokens: total, output_tokens: 0, reasoning_tokens: 0,
          cache_read_tokens: 0, cache_hit_rate: null, total_tokens: total,
        });
        summary.models = counts.map((total, index) => ({
          ...summary.models[0], model: `model-${index}`, tokens: tokens(total),
        }));
        summary.tokens = tokens(counts[0] + counts[1]);
      }
      return result;
    };
  });
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(lead).toHaveText(">99%");
  await expect(bars).toHaveText([">99.9%", "<0.1%"]);
  await page.getByRole("button", { name: "This week" }).click();
  await expect(lead).toHaveText(">99%");
  await expect(bars).toHaveText(["99.6%", "0.4%"]);
  await page.getByRole("button", { name: "This month" }).click();
  await expect(lead).toHaveCount(0);
  await expect(page.getByText("No model-attributed tokens in this period.")).toBeVisible();
  await expect(bars).toHaveText(["—", "—"]);
});

test("keeps unpriced totals unknown when one source has a lower bound", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const discover = bridge.sourceDiagnostics;
    bridge.sourceDiagnostics = async () => (await discover()).map((row) => ({ ...row, status: "detected" as const, files: 1 }));
    const read = bridge.usageOverview;
    bridge.usageOverview = async (source) => {
      const result = await read(source);
      if (source === "codex") {
        const week = result.summaries.find((summary) => summary.range === "this_week")!;
        week.cost = week.cost_usd = null;
        week.pricing_source = "unknown";
        week.api_equivalent_cost_coverage = null;
        week.models[0].cost = week.models[0].cost_usd = null;
        week.models[0].pricing_source = "unknown";
      }
      return result;
    };
  });

  await page.getByLabel("Usage source").selectOption("all");
  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByTestId("total-tokens")).toHaveText("16,840");
  await expect(page.getByTestId("total-cost")).toHaveText("Unknown");
  await page.getByRole("button", { name: "Inspect pricing" }).click();
  await expect(page.getByTestId("trust-displayed-cost")).toHaveText("Unknown");
  await expect(page.getByText("Displayed cost is a lower bound")).toHaveCount(0);
  await expect(page.getByRole("row", { name: /Claude Code/ })).toContainText("≥ $7.42");
  await expect(page.getByRole("row", { name: /gpt-5/ }).locator("td.unknown-cost")).toHaveText("Unknown");

  await page.getByRole("button", { name: "This month" }).click();
  await expect(page.getByTestId("trust-displayed-cost")).toHaveText("$37.80");
  await expect(page.getByRole("row", { name: /OpenAI Codex/ }).getByRole("cell", { name: "$18.90" })).toHaveClass("known-cost");
});

test("overview and cost evidence keep partial pricing coverage distinct from exact endpoints", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageOverview;
    bridge.usageOverview = async (source) => {
      const result = await read(source);
      for (const summary of result.summaries) {
        const priced = { today: 9_999, this_week: 1, this_month: 10_000 }[summary.range];
        summary.cost = summary.cost_usd = 1;
        summary.api_equivalent_cost_coverage = {
          total_tokens: 10_000, priced_tokens: priced, percent: priced / 10_000 * 100,
          complete: priced === 10_000, cost_is_lower_bound: priced < 10_000,
        };
      }
      return result;
    };
  });
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  const card = page.getByTestId("cost-coverage");
  await expect(card).toHaveText("9,999 / 10,000 tokens priced (>99.9%)");
  await page.getByRole("button", { name: "This week" }).click();
  await expect(card).toHaveText("1 / 10,000 tokens priced (<0.1%)");
  await page.getByRole("button", { name: "Today" }).click();
  await page.getByRole("button", { name: "Cost evidence" }).click();
  const coverage = page.getByTestId("trust-coverage");
  const sourceRow = page.getByRole("row", { name: /Claude Code/ });
  await expect(coverage).toHaveText(">99.9%");
  await expect(sourceRow.getByRole("cell", { name: ">99.9%", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "This week" }).click();
  await expect(coverage).toHaveText("<0.1%");
  await page.getByRole("button", { name: "This month" }).click();
  await expect(coverage).toHaveText("100.0%");
});

test("counts cache reads and writes once in the model table", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  const table = page.getByRole("region", { name: "Models", exact: true });
  const cacheCell = table.getByRole("row", { name: /claude-sonnet-4-6/ }).getByRole("cell").nth(3);
  await expect(cacheCell).toHaveText("100");

  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageOverview;
    bridge.usageOverview = async (source) => {
      const result = await read(source);
      for (const summary of result.summaries) {
        for (const tokens of [summary.tokens, summary.models[0].tokens]) {
          tokens.input_tokens -= 500;
          tokens.cache_creation_tokens = 500;
          tokens.cache_creation_1h_tokens = 250;
        }
      }
      return result;
    };
  });
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(cacheCell).toHaveText("600");
  await expect(table.getByRole("columnheader", { name: "Cache read + write" })).toBeVisible();
});
