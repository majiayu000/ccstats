import { expect, test } from "@playwright/test";
import { rankConsumers } from "../src/bridge";
import { injectBridge } from "./fixtures/overview-bridge";

test("token rankings do not prioritize a smaller priced row", () => {
  const rows = rankConsumers([
    { name: "small priced", tokens: 10, cost: 1 },
    { name: "large unpriced", tokens: 1_000_000, cost: null },
  ]);

  expect(rows.map((row) => row.name)).toEqual(["large unpriced", "small priced"]);
  expect(rows[0].share_basis).toBe("tokens");
});

test("ranks consumers and flags a daily usage spike", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByRole("button", { name: "Top" }).click();

  await expect(page.getByRole("heading", { name: "Top consumers", level: 2 })).toBeVisible();
  await expect(page.getByRole("cell", { name: "claude-sonnet-4-6" })).toBeVisible();
  await expect(page.getByRole("cell", { name: "ccstats" })).toBeVisible();
  await expect(page.getByText("Usage spike detected")).toBeVisible();
  await expect(page.getByRole("status", { name: "Usage spike comparison" })).toContainText("Average of 4 prior daily totals");
  await expect(page.getByTestId("anomaly-change")).toContainText("393.2%");

  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test("distinguishes unreadable, sparse and unrequested spike history", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageHistory;
    let reads = 0;
    bridge.usageHistory = async (source, range) => {
      if (++reads === 1) throw new Error("Daily records unavailable");
      const history = await original(source, range);
      const points = history.points.map((point, index) => ({
        ...point, date: ["2028-02-01", "2028-02-07", "2028-02-13", "2028-02-28", "2028-02-29"][index],
      }));
      return { ...history, as_of_date: "2028-02-29", points: reads === 2 ? points.slice(1) : points };
    };
  });

  await page.getByRole("button", { name: "Top consumers" }).click();
  const comparison = page.getByRole("status", { name: "Usage spike comparison" });
  await expect(comparison).toContainText("Could not read usage history");
  await expect(comparison).not.toContainText("Not enough history");
  await expect(page.getByText("Daily records unavailable")).toBeVisible();
  await expect(page.getByRole("cell", { name: "ccstats" })).toBeVisible();

  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(comparison).toContainText("Not enough history");
  await expect(comparison).not.toContainText("Average of");
  await expect(page.getByText("Daily records unavailable")).toHaveCount(0);

  await page.getByRole("button", { name: "This week" }).click();
  await expect(comparison).toContainText("Average of 3 prior daily totals");
  await expect(comparison).toContainText("2028-02-28");
  await expect(comparison.getByText("110", { exact: true })).toBeVisible();
  await expect(page.getByTestId("anomaly-change")).toHaveText("263.6%");

  await page.getByLabel("Usage source").selectOption("all");
  await expect(comparison).toContainText("Choose one source");
  await expect(comparison).not.toContainText("Could not read");
});

test("uses the project scan currency without relabeling model costs in Top", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const report = await original(source, range);
      report.currency = "EUR";
      for (const project of report.projects) {
        project.metrics.currency = "EUR";
        for (const session of project.sessions) session.metrics.currency = "EUR";
      }
      return report;
    };
  });
  await page.getByRole("button", { name: "This month" }).click();
  await page.getByRole("button", { name: "Top" }).click();
  await expect(page.getByRole("row", { name: /ccstats/ })).toContainText("€2.40");
  await expect(page.getByRole("row", { name: /claude-sonnet-4-6/ })).toContainText("$7.42");
});

test("identifies each failed Top read even with identical errors and clears them on recovery", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const history = bridge.usageHistory;
    const projects = bridge.projectDrilldown;
    let historyReads = 0;
    let projectReads = 0;
    bridge.usageHistory = async (source, range) => {
      if (++historyReads === 1) throw new Error("Ledger busy");
      return history(source, range);
    };
    bridge.projectDrilldown = async (source, range) => {
      if (++projectReads <= 2) throw new Error("Ledger busy");
      return projects(source, range);
    };
  });

  await page.getByRole("button", { name: "Top consumers" }).click();
  const warnings = page.locator(".top-workbench > .inline-warning");
  await expect(warnings).toHaveText(["Usage history unavailable: Ledger busy", "Project ranking unavailable: Ledger busy"]);
  await expect(page.getByRole("cell", { name: "claude-sonnet-4-6" })).toBeVisible();

  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByText("Usage spike detected")).toBeVisible();
  await expect(warnings).toHaveText(["Project ranking unavailable: Ledger busy"]);

  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByRole("cell", { name: "ccstats" })).toBeVisible();
  await expect(warnings).toHaveCount(0);
});

test("keeps rounded spike changes consistent with complete-day totals", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageHistory;
    bridge.usageHistory = async (source, range) => {
      const result = await read(source, range);
      const latest = Number(document.body.dataset.latestTokens);
      return {
        ...result, as_of_date: "2028-02-05",
        points: result.points.slice(0, 4).map((point, i) => {
          const total = i === 3 ? latest : 10000;
          return {
            ...point, date: "2028-02-0" + (i + 1),
            tokens: { ...point.tokens, input_tokens: total, output_tokens: 0, total_tokens: total },
          };
        }),
      };
    };
  });
  const comparison = page.getByRole("status", { name: "Usage spike comparison" });
  for (const [total, label] of [
    [19999, "<100.0%"], [20000, "100.0%"], [1, ">-100.0%"],
    [10001, "0.01%"], [9999, "-0.01%"], [10000, "0.0%"],
  ] as const) {
    await page.evaluate((value) => { document.body.dataset.latestTokens = String(value); }, total);
    await page.getByRole("button", { name: total === 19999 ? "Top consumers" : "Refresh ledger" }).click();
    await expect(comparison.getByTestId("anomaly-change")).toHaveText(label);
    await expect(comparison).toContainText(total === 20000 ? "Usage spike detected" : "No usage spike");
  }
});
