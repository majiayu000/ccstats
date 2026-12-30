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

test("qualifies spike comparisons after a partial history read and clears the warning on recovery", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageHistory;
    let scans = 0;
    bridge.usageHistory = async (source, range) => {
      const data = await read(source, range);
      scans += 1;
      const points = scans === 2 ? [] : data.points;
      return { ...data, points, quality: { ...data.quality, valid_entries: points.length, parse_error_entries: scans === 1 ? 1 : scans === 2 ? 1234 : 0 } };
    };
  });
  await page.getByRole("button", { name: "Top consumers" }).click();
  const comparison = page.getByRole("status", { name: "Usage spike comparison" });
  await expect(comparison).toContainText("Usage spike detected (available records only)");
  await expect(comparison).toContainText("History scan: 1 malformed record. Their dates are unknown");
  await expect(page.getByTestId("anomaly-change")).toHaveText("393.2%");
  const refresh = page.getByRole("button", { name: "Refresh ledger" });
  await refresh.click();
  await expect(comparison).toContainText("Not enough history (available records only)");
  await expect(comparison).toContainText("History scan: 1,234 malformed records.");
  await expect(page.getByRole("cell", { name: "ccstats" })).toBeVisible();
  await refresh.click();
  await expect(comparison.locator("strong")).toHaveText("Usage spike detected");
  await expect(comparison).not.toContainText("History scan:");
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

test("Top qualifies project scan errors separately from overview and recovers on refresh", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.projectDrilldown;
    let scans = 0;
    bridge.projectDrilldown = async (source, range) => {
      const data = await read(source, range);
      scans += 1;
      if (scans === 1) data.quality.parse_error_entries = 1;
      if (scans === 2) {
        data.projects = [];
        data.quality = { valid_entries: 0, dedup_skipped_entries: 0, parse_error_entries: 1234 };
      }
      return data;
    };
  });

  await page.getByRole("button", { name: "Top" }).click();
  const refresh = page.getByRole("button", { name: "Refresh ledger" });
  const project = page.getByRole("cell", { name: "ccstats" });
  const pane = page.locator(".consumer-pane").filter({ has: page.getByRole("heading", { name: "Projects", exact: true }) });
  await expect(page.getByRole("status").filter({ hasText: "Project scan:" })).toHaveText("Project scan: 1 malformed record. Project ranking may be incomplete.");
  await expect(project).toBeVisible();
  await expect(pane).toContainText("Share uses cost across available project data.");
  await expect(pane).not.toContainText("complete ranking");
  await expect(page.getByText("Usage spike detected")).toBeVisible();

  await refresh.click();
  await expect(page.getByRole("alert").filter({ hasText: "Project scan:" })).toHaveText("Project scan: 1,234 malformed records. No project rows returned; usage is uncertain.");
  await expect(project).toHaveCount(0);
  await expect(page.getByRole("cell", { name: "claude-sonnet-4-6" })).toBeVisible();

  await refresh.click();
  await expect(project).toBeVisible();
  await expect(page.getByText(/^Project scan:/)).toHaveCount(0);
  await expect(pane).toContainText("Share uses cost across this complete ranking.");
});

test("shows the denominator when Top displays only five rows", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const result = await original(source, range);
      const projects = Array.from({ length: range === "this_week" ? 5 : 10 }, (_, index) => ({
        ...result.projects[0],
        project_path: `/work/p${index}`,
        project_name: `p${index}`,
      }));
      const quality = { ...result.quality, parse_error_entries: range === "this_month" ? 2 : 0 };
      return { ...result, projects, quality };
    };
  });
  await page.getByRole("button", { name: "Top consumers", exact: true }).click();
  const projects = page.locator(".consumer-pane").filter({ has: page.getByRole("heading", { name: "Projects", exact: true }) });
  await expect(projects).toContainText("Showing 5 of 10. Shares use cost across all ranked rows.");
  await expect(projects.locator("tbody tr")).toHaveCount(5);
  await expect(projects.getByRole("cell", { name: "10.0%", exact: true })).toHaveCount(5);
  await page.getByRole("button", { name: "This week" }).click();
  await expect(projects).toContainText("Share uses cost across this complete ranking.");
  await expect(projects.getByRole("cell", { name: "20.0%", exact: true })).toHaveCount(5);

  await page.getByRole("button", { name: "This month" }).click();
  await expect(projects).toContainText("Showing 5 of 10. Shares use cost across available project data.");
  await expect(page.getByRole("status").filter({ hasText: "Project scan:" })).toHaveText("Project scan: 2 malformed records. Project ranking may be incomplete.");
  await expect(projects.getByRole("cell", { name: "10.0%", exact: true })).toHaveCount(5);
});

test("Top distinguishes small paid shares from truly free projects", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const result = await original(source, range);
      const base = result.projects[0];
      const amounts = range === "today" ? [99.99, 0.01] : [100, 0];
      const projects = amounts.map((cost, index) => ({
        ...base, project_path: "/work/p" + index, project_name: "p" + index,
        metrics: { ...base.metrics, cost, cost_usd: cost },
      }));
      return { ...result, projects };
    };
  });
  await page.getByRole("button", { name: "Top consumers", exact: true }).click();
  const pane = page.locator(".consumer-pane").filter({ has: page.getByRole("heading", { name: "Projects", exact: true }) });
  const cells = pane.locator("tbody tr td:nth-child(4)");
  await expect(cells).toHaveText([">99.9%", "<0.1%"]);
  await page.getByRole("button", { name: "This week" }).click();
  await expect(cells).toHaveText(["100.0%", "0.0%"]);
});

test("keeps review amounts visible without using them for consumer rankings", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const result = await original(source, range);
      const project = result.projects[0];
      const small = {
        ...project, project_path: "/work/small", project_name: "small",
        metrics: {
          ...project.metrics, cost: 4, cost_usd: 4,
          tokens: { ...project.metrics.tokens, input_tokens: 0, total_tokens: 300 },
        },
      };
      project.metrics.pricing_source = "fallback";
      return { ...result, projects: [small, project] };
    };
  });
  await page.getByRole("button", { name: "Top consumers" }).click();
  const pane = (name: string) => page.locator(".consumer-pane").filter({ has: page.getByRole("heading", { name, exact: true }) });
  const projects = pane("Projects");
  await expect(projects.locator(".identity-cell")).toHaveText(["ccstats", "small"]);
  await expect(projects.locator("td:nth-child(4)")).toHaveText(["80.0%", "20.0%"]);
  await expect(projects.locator("td.unknown-cost")).toHaveText("≈ $2.40");
  await expect(projects.locator("td.known-cost")).toHaveText("$4.00");
  await expect(pane("Models").locator("td.unknown-cost")).toHaveText("Unknown");
  await page.getByRole("button", { name: "This week" }).click();
  await expect(pane("Models").locator("td.unknown-cost")).toHaveText("≥ $7.42");
  await page.getByLabel("Usage source").selectOption("all");
  await expect(pane("Sources").locator("td.unknown-cost")).toHaveText("≥ $7.42");
  await page.getByRole("button", { name: "This month" }).click();
  await expect(pane("Sources").locator("td.known-cost")).toHaveText("$18.90");
});

test("Top distinguishes a missing share denominator from a zero share", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const report = await read(source, range);
      const base = report.projects[0];
      const projects = Array.from({ length: 7 }, (_, i) => {
        const total = range === "this_week" && i === 0 ? 10 : 0;
        return {
          ...base, project_name: "p" + i, project_path: "/p" + i,
          metrics: { ...base.metrics, cost: null, cost_usd: null,
            tokens: { input_tokens: total, output_tokens: 0, reasoning_tokens: 0,
              cache_creation_tokens: 0, cache_creation_1h_tokens: 0, cache_read_tokens: 0,
              reported_total_adjustment: 0, cache_hit_rate: null, total_tokens: total } },
        };
      });
      return { ...report, projects };
    };
  });
  await page.getByRole("button", { name: "Top consumers", exact: true }).click();
  const pane = page.locator(".consumer-pane").filter({ has: page.getByRole("heading", { name: "Projects", exact: true }) });
  const shares = pane.locator("tbody tr td:nth-child(4)");
  await expect(pane).toContainText("Showing 5 of 7. Share unavailable: the ranked rows have no recorded tokens.");
  await expect(shares).toHaveText(["—", "—", "—", "—", "—"]);
  await page.getByRole("button", { name: "This week" }).click();
  await expect(pane).toContainText("Showing 5 of 7. Shares use tokens across all ranked rows.");
  await expect(shares).toHaveText(["100.0%", "0.0%", "0.0%", "0.0%", "0.0%"]);
});
