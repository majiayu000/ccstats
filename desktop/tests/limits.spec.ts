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

test("withholds monthly budget conclusions when the combined scan has malformed records", async ({ page }) => {
  await injectBridge(page, { qualityWarning: true });
  await page.goto("/");
  await page.getByRole("button", { name: "Limits" }).click();

  const pane = page.getByRole("region", { name: "Monthly budget", exact: true });
  await expect(pane.getByText("Spend in parsed records", { exact: true })).toBeVisible();
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");
  await expect(page.getByTestId("budget-remaining")).toHaveText("Unknown");
  await expect(pane.getByText("Month-end forecast", { exact: true }).locator("..").getByRole("definition")).toHaveText("Unknown");
  await expect(pane.getByRole("definition").last()).toHaveText("Scan incomplete");
  await expect(pane.getByRole("progressbar")).toHaveCount(0);
  await expect(page.getByTestId("quota-used")).toHaveText("25.0%");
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

test("monthly budget accepts whole amounts and steps by one cent", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Limits" }).click();

  const budget = page.getByRole("spinbutton", { name: "Monthly budget" });
  const isValid = () => budget.evaluate((input) => input instanceof HTMLInputElement && input.validity.valid);
  await expect(budget).toHaveValue("100");
  expect(await isValid()).toBe(true);
  await budget.fill("100.25");
  expect(await isValid()).toBe(true);
  await expect(page.getByTestId("budget-remaining")).toHaveText("$81.35");
  await budget.press("ArrowUp");
  await expect(budget).toHaveValue("100.26");
  await expect(page.getByTestId("budget-remaining")).toHaveText("$81.36");
  await budget.press("ArrowDown");
  await expect(budget).toHaveValue("100.25");
  await budget.fill("1000");
  expect(await isValid()).toBe(true);
  await expect(page.getByTestId("budget-remaining")).toHaveText("$981.10");
  await budget.fill("0");
  expect(await isValid()).toBe(false);
  await expect(page.getByText("Enter a positive monthly budget.")).toBeVisible();
});

test("keeps monthly forecasts on exact budget and watch boundaries", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageOverview;
    let first = true;
    bridge.usageOverview = async (source) => {
      const result = await read(source);
      const cost = first ? 10.14 : 10.17;
      first = false;
      return { ...result, summaries: result.summaries.map((row) =>
        row.range === "this_month" ? { ...row, cost, cost_usd: cost, until: "2026-08-02" } : row) };
    };
  });
  await page.getByRole("button", { name: "Limits" }).click();
  const budget = page.getByRole("spinbutton", { name: "Monthly budget" });
  const status = page.getByRole("region", { name: "Monthly budget" }).getByRole("definition").last();
  await expect(page.getByTestId("budget-spent")).toHaveText("$10.14");
  // 10.14 × 31 / 2 = 157.17 exactly.
  await budget.fill("157.17");
  await expect(status).toHaveText("Watch");
  await budget.fill("157.16");
  await expect(status).toHaveText("Over budget");

  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByTestId("budget-spent")).toHaveText("$10.17");
  // 10.17 × 31 / 2 = 157.635, exactly 90% of 175.15.
  await budget.fill("175.15");
  await expect(status).toHaveText("Watch");
  await budget.fill("175.16");
  await expect(status).toHaveText("On track");
});

test("keeps entered monthly budgets separate when a refresh changes currency", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Limits" }).click();
  const budget = page.getByRole("spinbutton", { name: "Monthly budget" });
  const remaining = page.getByTestId("budget-remaining");
  const refresh = page.getByRole("button", { name: "Refresh ledger" });
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");
  await budget.fill("250");
  await expect(remaining).toHaveText("$231.10");

  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageOverview;
    let refreshes = 0;
    bridge.usageOverview = async (source) => {
      const result = await read(source);
      refreshes += 1;
      if (refreshes === 2) return result;
      if (refreshes === 3) throw new Error("Temporary ledger error");
      return {
        ...result, currency: "EUR",
        summaries: result.summaries.map((row) => ({
          ...row, currency: "EUR", cost: row.range === "this_month" ? 15 : row.cost,
        })),
      };
    };
  });
  await refresh.click();
  await expect(page.getByTestId("budget-spent")).toHaveText("€15.00");
  await expect(budget).toHaveValue("");
  await expect(remaining).toHaveText("Unknown");
  await expect(page.getByRole("progressbar", { name: "Monthly budget used" })).toHaveCount(0);
  await expect(page.getByTestId("quota-value")).toHaveText("$40.00");
  await budget.fill("80");
  await expect(remaining).toHaveText("€65.00");

  await refresh.click();
  await expect(remaining).toHaveText("$231.10");
  await expect(budget).toHaveValue("250");
  await refresh.click();
  await expect(page.getByRole("alert")).toContainText("Temporary ledger error");
  await expect(budget).toHaveCount(0);
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(remaining).toHaveText("€65.00");
  await expect(budget).toHaveValue("80");
});

test("keeps cent totals at the budget boundary when All Sources adds them", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const diagnostics = bridge.sourceDiagnostics;
    const read = bridge.usageOverview;
    bridge.sourceDiagnostics = async () => (await diagnostics()).map((row) => ({ ...row, status: "detected" as const }));
    bridge.usageOverview = async (source) => {
      const overview = await read(source);
      const cost = source === "codex" ? 0.20 : 0.10;
      return { ...overview, summaries: overview.summaries.map((row) =>
        row.range === "this_month" ? { ...row, cost, cost_usd: cost } : row) };
    };
  });
  await page.getByRole("button", { name: "Limits" }).click();
  await page.getByLabel("Usage source").selectOption("all");
  await expect(page.getByTestId("budget-spent")).toHaveText("$0.30");
  const budget = page.getByRole("spinbutton", { name: "Monthly budget" });
  const meter = page.getByRole("progressbar", { name: "Monthly budget used" });
  const status = page.getByRole("region", { name: "Monthly budget" }).getByRole("definition").last();
  await budget.fill("0.30");
  await expect(page.getByTestId("budget-remaining")).toHaveText("$0.00");
  await expect(status).toHaveText("Watch");
  await expect(meter).not.toHaveClass(/meter-watch/);
  await budget.fill("0.29");
  await expect(page.getByTestId("budget-remaining")).toHaveText("-$0.01");
  await expect(status).toHaveText("Over budget");
  await expect(meter).toHaveClass(/meter-watch/);
});

test("ignores budgets below the input minimum without hiding spend or quota", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Limits" }).click();
  const budget = page.getByRole("spinbutton", { name: "Monthly budget" });
  const meter = page.getByRole("progressbar", { name: "Monthly budget used" });
  const remaining = page.getByTestId("budget-remaining");
  const status = page.locator(".limit-pane").filter({ has: budget }).getByRole("definition").filter({ hasText: /^Unavailable$/ });

  await expect(page.getByTestId("quota-remaining")).toHaveText("75.0%");
  const calls = await page.evaluate(() => window.__CCSTATS_TEST_CALLS__);
  await budget.fill("0.001");
  expect(await budget.evaluate((node) => node instanceof HTMLInputElement && node.validity.rangeUnderflow)).toBe(true);
  await expect(page.getByText("Enter a monthly budget of at least 0.01.")).toBeVisible();
  await expect(remaining).toHaveText("Unknown");
  await expect(meter).toHaveCount(0);
  await expect(status).toBeVisible();
  await expect(page.getByTestId("budget-spent")).toHaveText("$18.90");
  await expect(page.getByTestId("quota-remaining")).toHaveText("75.0%");

  await budget.fill("0.01");
  expect(await budget.evaluate((node) => node instanceof HTMLInputElement && node.validity.valid)).toBe(true);
  await expect(page.getByText("Enter a monthly budget of at least 0.01.")).toHaveCount(0);
  await expect(remaining).toHaveText("-$18.89");
  await expect(meter).toBeVisible();
  await expect(status).toHaveCount(0);
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual(calls);
});
