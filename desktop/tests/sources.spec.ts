import { expect, test } from "@playwright/test";
import { corruptCursorCredentials, cursorCredentialError, injectMixedSources } from "./fixtures/mixed-sources";
import { injectBridge } from "./fixtures/overview-bridge";

test("shows source diagnostics and actionable setup guidance", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByRole("button", { name: "Diagnostics" }).click();

  await expect(page.getByRole("heading", { name: "Source diagnostics", level: 2 })).toBeVisible();
  await expect(page.getByText("1 detected")).toBeVisible();
  await expect(page.getByText("1 missing")).toBeVisible();
  await expect(page.getByRole("cell", { name: "Claude Code" })).toBeVisible();
  await expect(page.getByText("Run Codex once")).toBeVisible();
});

test("counts failed source diagnostics separately and updates the totals on refresh", async ({ page }) => {
  await injectBridge(page, { noReadySources: true });
  await page.goto("/");
  const totals = page.getByLabel("Diagnostic totals").locator("strong");
  await expect(totals).toHaveText(["0 detected", "0 configured", "2 missing", "0 errors"]);

  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const discover = bridge.sourceDiagnostics;
    let failures = 2;
    bridge.sourceDiagnostics = async () => {
      const count = failures--;
      return (await discover()).map((row, index) => index < count
        ? { ...row, status: "error" as const, detail: "Discovery failed" }
        : row);
    };
  });

  const refresh = page.getByRole("button", { name: "Refresh ledger" });
  await refresh.click();
  await expect(totals).toHaveText(["0 detected", "0 configured", "0 missing", "2 errors"]);
  await expect(page.getByText("Discovery failed")).toHaveCount(2);
  const fileCounts = page.locator(".diagnostics-pane tbody tr td:nth-child(3)");
  await expect(fileCounts).toHaveText(["Unknown", "Unknown"]);
  await refresh.click();
  await expect(totals).toHaveText(["0 detected", "0 configured", "1 missing", "1 error"]);
  await expect(fileCounts).toHaveText(["Unknown", "0"]);
  await expect(page.getByText("Run Codex once")).toBeVisible();
  await refresh.click();
  await expect(totals).toHaveText(["0 detected", "0 configured", "2 missing", "0 errors"]);
  await expect(fileCounts).toHaveText(["0", "0"]);
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);
});

test("refreshes discovery before aggregating all sources", async ({ page }) => {
  await injectBridge(page);
  await page.addInitScript(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.sourceDiagnostics;
    let scans = 0;
    bridge.sourceDiagnostics = async () => {
      const findings = await original();
      scans += 1;
      return scans === 1 ? findings : findings.map((row) => row.name === "codex" ? { ...row, status: "detected", files: 1 } : row);
    };
  });
  await page.goto("/");

  await page.getByLabel("Usage source").selectOption("all");
  await expect.poll(() => page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toContain("codex");
  await expect(page.getByTestId("total-tokens")).toHaveText("2,480");
});

for (const failCurrent of [false, true]) {
  test(`skips a superseded All Sources scan when the latest Top request ${failCurrent ? "fails" : "succeeds"}`, async ({ page }) => {
    await injectBridge(page);
    await page.goto("/");
    await page.getByLabel("Usage source").selectOption("all");
    await page.getByRole("button", { name: "Top consumers" }).click();
    const sources = page.getByRole("heading", { name: "Sources", exact: true });
    await expect(sources).toBeVisible();

    await page.evaluate((fail) => {
      const bridge = window.__CCSTATS_TEST_BRIDGE__!;
      const discover = bridge.sourceDiagnostics;
      window.__CCSTATS_TEST_CALLS__!.length = 0;
      let first = true;
      bridge.sourceDiagnostics = async () => {
        const stale = first;
        first = false;
        const rows = await discover();
        if (!stale) {
          return fail ? rows.map((row) => row.name === "codex"
            ? { ...row, status: "error" as const, detail: "new discovery failed" } : row) : rows;
        }
        await new Promise<void>((resolve) => {
          window.addEventListener("finish-old-discovery", () => resolve(), { once: true });
        });
        return rows.map((row) => ({ ...row, status: "detected" as const, files: 1 }));
      };
    }, failCurrent);

    await page.getByRole("button", { name: "This week" }).click();
    await expect(page.getByText("Checking source readiness…")).toBeVisible();
    await page.getByRole("button", { name: "This month" }).click();
    const result = failCurrent ? page.getByRole("alert") : sources;
    await expect(result).toContainText(failCurrent ? "new discovery failed" : "Sources");
    await page.evaluate(() => window.dispatchEvent(new Event("finish-old-discovery")));

    expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual(failCurrent ? [] : ["claude"]);
    await expect(page.getByText("2 registered · 1 ready")).toBeVisible();
    await expect(result).toContainText(failCurrent ? "new discovery failed" : "Sources");
    await expect(page.getByRole("row", { name: /OpenAI Codex/ })).toHaveCount(0);
  });
}

test("reports both Limits failures without scanning a partially ready source list", async ({ page }) => {
  await injectMixedSources(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Limits" }).click();
  await expect(page.getByTestId("quota-used")).toHaveText("25.0%");
  await corruptCursorCredentials(page);
  await page.evaluate(() => {
    window.__CCSTATS_TEST_BRIDGE__!.codexQuotaOverview = async () => { throw new Error("Weekly snapshot unavailable"); };
  });
  await page.getByLabel("Usage source").selectOption("all");

  await expect(page.getByRole("alert")).toContainText(cursorCredentialError);
  await expect(page.getByText("Weekly snapshot unavailable")).toBeVisible();
  await expect(page.getByTestId("quota-used")).toHaveCount(0);
  await expect(page.getByTestId("budget-spent")).toHaveText("Unknown");
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);
});

test("rejects mixed ready/error diagnostics when refreshing All Sources", async ({ page }) => {
  await injectMixedSources(page);
  await page.goto("/");
  await page.getByLabel("Usage source").selectOption("all");
  await expect(page.getByTestId("total-tokens")).toHaveText("2,480");

  await corruptCursorCredentials(page);
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByRole("alert")).toContainText(cursorCredentialError);
  await expect(page.getByTestId("overview-content")).toHaveCount(0);
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);
});

test("aggregates ready sources without scanning missing ledgers", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByLabel("Usage source").selectOption("all");
  await page.getByRole("button", { name: "This week" }).click();

  await expect(page.getByTestId("total-tokens")).toHaveText("8,420");
  await expect(page.getByTestId("total-cost")).toContainText("7.42");
  await expect(page.getByRole("heading", { name: "Sources" })).toBeVisible();
  await expect(page.getByRole("row", { name: /Claude Code/ })).toBeVisible();
  await expect(page.getByRole("row", { name: /OpenAI Codex/ })).toHaveCount(0);
});

test("retries source discovery when catalog initialization fails", async ({ page }) => {
  await injectBridge(page, { failCatalogOnce: true });
  await page.goto("/");

  await expect(page.getByRole("alert")).toContainText("catalog is unavailable");
  const summary = page.locator(".sidebar-source > small");
  await expect(summary).toHaveText("Source counts unavailable");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(summary).toHaveText("2 registered · 1 ready");
  await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
  await expect
    .poll(() => page.evaluate(() => window.__CCSTATS_TEST_CATALOG_CALLS__))
    .toBe(2);
});

test("opens diagnostics when no source is detected or configured", async ({ page }) => {
  await injectBridge(page, { noReadySources: true });
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "Source diagnostics", level: 1 })).toBeVisible();
  await expect.poll(() => page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);
  await expect(page.getByText("2 registered · 0 ready")).toBeVisible();
});

test("guides All Sources drilldown to the source picker without losing the overview", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  const source = page.getByLabel("Usage source");
  await expect(page.getByRole("button", { name: "Open explorer" })).toBeVisible();
  await source.selectOption("all");
  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByTestId("total-tokens")).toHaveText("8,420");
  const reads = await page.evaluate(() => [...window.__CCSTATS_TEST_CALLS__!]);
  await expect(page.getByRole("button", { name: "View activity" })).toHaveCount(0);
  await page.getByRole("button", { name: "Choose source" }).press("Enter");
  await expect(source).toBeFocused();
  await expect(source).toHaveValue("all");
  await expect(page.getByTestId("total-tokens")).toHaveText("8,420");
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual(reads);

  await source.selectOption("codex");
  await page.getByRole("button", { name: "View activity" }).click();
  await expect(page.getByRole("heading", { name: "Turn and tool evidence" })).toBeVisible();
  await expect(source).toHaveValue("codex");
  await expect(page.getByRole("button", { name: "This week" })).toHaveAttribute("aria-pressed", "true");
});

test("keeps an unavailable readiness count distinct from zero until diagnostics recover", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  const summary = page.locator(".sidebar-source > small");
  await expect(summary).toHaveText("2 registered · 1 ready");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const discover = bridge.sourceDiagnostics;
    bridge.sourceDiagnostics = async () => {
      bridge.sourceDiagnostics = discover;
      throw new Error("Discovery temporarily unavailable");
    };
  });

  await page.getByRole("button", { name: "Diagnostics" }).click();
  await expect(page.getByRole("alert")).toContainText("Discovery temporarily unavailable");
  await expect(summary).toHaveText("2 registered · readiness unknown");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(summary).toHaveText("2 registered · 1 ready");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

for (const view of ["Projects", "History"]) {
  test(`${view} keeps undated scan errors separate from the selected period`, async ({ page }) => {
    await injectBridge(page);
    await page.goto("/");
    await page.evaluate(() => {
      const bridge = window.__CCSTATS_TEST_BRIDGE__!;
      const history = bridge.usageHistory;
      const projects = bridge.projectDrilldown;
      bridge.usageHistory = async (source, range) => {
        const data = await history(source, range);
        data.quality.parse_error_entries = 1;
        if (range === "this_week") { data.points = []; data.quality.valid_entries = 0; }
        return data;
      };
      bridge.projectDrilldown = async (source, range) => {
        const data = await projects(source, range);
        data.quality.parse_error_entries = 1;
        if (range === "this_week") { data.projects = []; data.quality.valid_entries = 0; }
        return data;
      };
    });

    await page.getByRole("button", { name: view, exact: true }).click();
    const notice = page.locator(".quality-notice");
    await expect(notice).toHaveAttribute("role", "status");
    await expect(notice).toContainText("Scan errors: 1");
    await expect(notice).toContainText("These errors cannot be assigned to a specific period.");
    await expect(page.locator(".workspace-content tbody tr").first()).toBeVisible();
    await page.getByRole("button", { name: "This week", exact: true }).click();
    await expect(notice).toHaveAttribute("role", "alert");
    await expect(notice).toContainText("No valid records returned for this period.");
    await expect(notice).toContainText("These errors cannot be assigned to a specific period.");
    await expect(page.locator(".workspace-content tbody tr")).toHaveCount(0);
  });
}

test("All Sources clears stale readiness only when discovery itself fails", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  const source = page.getByLabel("Usage source");
  await source.selectOption("all");
  const summary = page.locator(".sidebar-source > small");
  await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const discover = bridge.sourceDiagnostics;
    const read = bridge.usageOverviews;
    bridge.sourceDiagnostics = async () => {
      bridge.sourceDiagnostics = discover;
      throw new Error("Discovery offline");
    };
    bridge.usageOverviews = async () => {
      bridge.usageOverviews = read;
      throw new Error("Usage scan failed");
    };
    window.__CCSTATS_TEST_CALLS__!.length = 0;
  });
  await page.getByRole("button", { name: "Refresh ledger" }).click();
  await expect(page.getByRole("alert")).toContainText("Discovery offline");
  await expect(summary).toHaveText("2 registered · readiness unknown");
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("alert")).toContainText("Usage scan failed");
  await expect(summary).toHaveText("2 registered · 1 ready");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
});
