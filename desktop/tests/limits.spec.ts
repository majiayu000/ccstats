import { expect, test } from "@playwright/test";
import { injectBridge } from "./fixtures/overview-bridge";

test("shows Codex quota and calculates a monthly budget", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByRole("button", { name: "Limits" }).click();

  await expect(page.getByRole("heading", { name: "Quota and budget", level: 2 })).toBeVisible();
  await expect(page.getByTestId("quota-used")).toHaveText("25.0%");
  await expect(page.getByTestId("quota-remaining")).toHaveText("75.0%");
  await expect(page.getByTestId("quota-value")).toHaveText("$40.00");
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");

  await page.getByRole("spinbutton", { name: "Monthly budget" }).fill("1000");
  await expect(page.getByTestId("budget-remaining")).toHaveText("$981.10");
});

test("keeps monthly budget available when quota is unavailable", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectBridge(page, { quotaFail: true });
  await page.goto("/");

  await page.getByRole("button", { name: "Limits" }).click();

  await expect(page.getByText("No current Codex weekly quota snapshot")).toBeVisible();
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");
});

test("keeps fresh quota visible when monthly usage fails and retries without stale spend", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Limits" }).click();
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");
  await page.getByRole("spinbutton", { name: "Monthly budget" }).fill("1000");

  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageOverview;
    const quota = bridge.codexQuotaOverview;
    bridge.usageOverview = async () => {
      bridge.usageOverview = read;
      throw new Error("Ledger busy");
    };
    bridge.codexQuotaOverview = async () => {
      const result = await quota();
      return { ...result, quota: { ...result.quota, used_pct: 40, remaining_pct: 60 } };
    };
  });
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByRole("alert")).toContainText("Ledger busy");
  await expect(page.getByTestId("quota-used")).toHaveText("40.0%");
  await expect(page.getByTestId("budget-spent")).toHaveText("Unknown");
  await expect(page.getByTestId("budget-remaining")).toHaveText("Unknown");
  await expect(page.getByRole("progressbar", { name: "Monthly budget used" })).toHaveCount(0);
  await expect(page.getByText(/days elapsed/)).toHaveCount(0);

  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByTestId("budget-remaining")).toHaveText("$981.10");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("distinguishes a missing monthly summary from a zero spend", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageOverview;
    let missing = true;
    bridge.usageOverview = async (source) => {
      const result = await read(source);
      if (missing) {
        missing = false;
        return { ...result, summaries: result.summaries.filter((row) => row.range !== "this_month") };
      }
      return { ...result, summaries: result.summaries.map((row) =>
        row.range === "this_month" ? { ...row, cost: 0, cost_usd: 0 } : row) };
    };
  });
  await page.getByRole("button", { name: "Limits" }).click();
  await expect(page.getByRole("alert")).toContainText("This month is missing");
  await expect(page.getByTestId("quota-used")).toHaveText("25.0%");
  await expect(page.getByText(/days elapsed/)).toHaveCount(0);

  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByTestId("budget-spent")).toHaveText("$0.00");
  await expect(page.getByTestId("budget-remaining")).toHaveText("$100.00");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("does not present a lower-bound monthly cost as exact budget spend", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectBridge(page);
  await page.addInitScript(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageOverview;
    bridge.usageOverview = async (source) => {
      const result = await original(source);
      return { ...result, summaries: result.summaries.map((summary) => summary.range === "this_month" ? { ...summary, api_equivalent_cost_coverage: { total_tokens: summary.tokens.total_tokens, priced_tokens: summary.tokens.total_tokens - 100, percent: 99.6, complete: false, cost_is_lower_bound: true } } : summary) };
    };
  });
  await page.goto("/");
  await page.getByRole("button", { name: "Limits" }).click();

  await expect(page.getByTestId("budget-spent")).toHaveText("≥ $18.90");
  await expect(page.getByTestId("budget-remaining")).toHaveText("Unknown");
  await expect(page.getByRole("definition").filter({ hasText: "Lower bound" })).toBeVisible();
});

test("keeps weekly quota boundaries distinct from rounded forecasts", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.codexQuotaOverview;
    const readings = [
      { used_pct: 99.99, remaining_pct: 0.01, projected_pct_at_reset: 100.01, status: "likely_exhausted" },
      { used_pct: 0.01, remaining_pct: 99.99, projected_pct_at_reset: 89.99, status: "on_track" },
      { used_pct: 100, remaining_pct: 0, projected_pct_at_reset: 105, status: "exhausted" },
    ] as const;
    let index = 0;
    bridge.codexQuotaOverview = async () => {
      const result = await read();
      return { ...result, quota: { ...result.quota, ...readings[index++] } };
    };
  });

  await page.getByRole("button", { name: "Limits" }).click();
  await expect(page.getByTestId("quota-used")).toHaveText(">99.9%");
  await expect(page.getByTestId("quota-remaining")).toHaveText("<0.1%");
  await expect(page.getByText(">100.0%", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByTestId("quota-used")).toHaveText("<0.1%");
  await expect(page.getByTestId("quota-remaining")).toHaveText(">99.9%");
  await expect(page.getByText("<90.0%", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByTestId("quota-used")).toHaveText("100.0%");
  await expect(page.getByTestId("quota-remaining")).toHaveText("0.0%");
  await expect(page.getByText("105.0%", { exact: true })).toBeVisible();
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");
});

test("expires weekly quota without losing monthly usage or reloading it automatically", async ({ page }) => {
  await page.clock.install({ time: new Date("2026-09-01T02:00:00Z") });
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.codexQuotaOverview;
    bridge.codexQuotaOverview = async () => {
      window.__CCSTATS_TEST_CALLS__!.push("weekly-quota");
      return read();
    };
  });
  await page.getByRole("button", { name: "Limits" }).click();
  await expect(page.getByTestId("quota-remaining")).toHaveText("75.0%");
  await page.getByRole("spinbutton", { name: "Monthly budget" }).fill("1000");
  const reads = await page.evaluate(() => window.__CCSTATS_TEST_CALLS__!);
  expect(reads.filter((name) => name === "weekly-quota")).toHaveLength(1);

  await page.clock.fastForward(6 * 86_400_000 + 1_000);
  await expect(page.getByText(/weekly quota snapshot expired/)).toBeVisible();
  await expect(page.getByRole("progressbar", { name: "Codex weekly quota used" })).toHaveCount(0);
  for (const key of ["quota-used", "quota-remaining", "quota-value"]) {
    await expect(page.getByTestId(key)).toHaveCount(0);
  }
  await expect(page.getByTestId("budget-remaining")).toHaveText("$981.10");
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual(reads);

  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByTestId("quota-remaining")).toHaveText("75.0%");
  await expect(page.getByText(/weekly quota snapshot expired/)).toHaveCount(0);
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__!.filter((name) => name === "weekly-quota"))).toHaveLength(2);
});

test("discards a weekly snapshot already expired when Limits first renders", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.codexQuotaOverview;
    bridge.codexQuotaOverview = async () => {
      const report = await read();
      const now = Date.now();
      report.quota.observed_at = new Date(now - 86_400_000).toISOString();
      report.quota.resets_at = new Date(now - 1).toISOString();
      return { ...report, value_estimate: null };
    };
  });
  await page.getByRole("button", { name: "Limits" }).click();
  await expect(page.getByText(/weekly quota snapshot expired/)).toBeVisible();
  await expect(page.getByTestId("quota-remaining")).toHaveCount(0);
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");
});
