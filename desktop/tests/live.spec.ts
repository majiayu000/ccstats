import { expect, test } from "@playwright/test";
import { corruptCursorCredentials, cursorCredentialError, injectMixedSources } from "./fixtures/mixed-sources";
import { injectBridge } from "./fixtures/overview-bridge";

test("monitors live growth, preserves trusted data on failure, and pauses polling", { tag: "@desktop-handover" }, async ({ page }) => {
  await page.clock.install();
  await injectBridge(page, { liveGrowth: true, liveFailAfterGrowth: true });
  await page.goto("/");

  await page.getByRole("button", { name: "Live" }).click();
  await expect(page.getByRole("heading", { name: "Live usage", level: 2 })).toBeVisible();
  await expect(page.getByTestId("live-total-tokens")).toHaveText("1,240");
  await expect(page.getByText("Monitoring", { exact: true })).toBeVisible();

  await page.clock.fastForward(15_000);
  await expect(page.getByTestId("live-total-tokens")).toHaveText("1,490");
  await expect(page.getByTestId("live-token-delta")).toHaveText("+250");
  await expect(page.getByTestId("live-cost-delta")).toHaveText("+$0.50");

  await page.clock.fastForward(15_000);
  await expect(page.getByRole("alert")).toContainText("Refresh failed; showing the last trusted snapshot");
  await expect(page.getByTestId("live-total-tokens")).toHaveText("1,490");

  await page.getByRole("button", { name: "Pause monitoring" }).click();
  await page.clock.fastForward(30_000);
  await expect.poll(() => page.evaluate(() => window.__CCSTATS_TEST_CALLS__?.length)).toBe(4);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

for (const change of ["ledger day", "currency"] as const) {
  test(`rebases Live on a new ${change} after a failed refresh`, async ({ page }) => {
    await page.clock.install();
    await injectBridge(page, { liveGrowth: true });
    await page.goto("/");
    await page.getByRole("button", { name: "Live", exact: true }).click();
    await expect(page.getByTestId("live-total-tokens")).toHaveText("1,240");
    await page.clock.fastForward(15_000);
    await expect(page.getByTestId("live-token-delta")).toHaveText("+250");

    await page.evaluate((change) => {
      const bridge = window.__CCSTATS_TEST_BRIDGE__!;
      const original = bridge.usageOverview;
      let reads = 0;
      bridge.usageOverview = async (source) => {
        if (++reads === 1) throw new Error("temporary read failure");
        const next = await original(source);
        const currency = change === "currency" ? "EUR" : next.currency;
        return {
          ...next, currency,
          summaries: next.summaries.map((row) => row.range !== "today" ? row : {
            ...row, currency,
            ...(change === "ledger day" ? { since: "2026-09-01", until: "2026-09-01" } : {}),
            tokens: { ...row.tokens, total_tokens: 30 + 25 * (reads - 2) },
            cost: 0.25 * (reads - 1),
          }),
        };
      };
    }, change);
    await page.clock.fastForward(15_000);
    await expect(page.getByRole("alert")).toContainText("temporary read failure");
    await expect(page.getByTestId("live-token-delta")).toHaveText("+250");
    await page.clock.fastForward(15_000);
    await expect(page.getByTestId("live-total-tokens")).toHaveText("30");
    await expect(page.getByTestId("live-token-delta")).toHaveText("+0");
    await expect(page.getByTestId("live-cost-delta")).toHaveText(change === "currency" ? "+€0.00" : "+$0.00");
    await page.clock.fastForward(15_000);
    await expect(page.getByTestId("live-token-delta")).toHaveText("+25");
    await expect(page.getByTestId("live-cost-delta")).toHaveText(change === "currency" ? "+€0.25" : "+$0.25");
  });
}

test("keeps the last Live snapshot when All Sources scans straddle midnight", async ({ page }) => {
  await page.clock.install();
  await injectMixedSources(page);
  await page.goto("/");
  await page.getByLabel("Usage source").selectOption("all");
  await expect(page.getByTestId("total-tokens")).toHaveText("2,480");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageOverviews;
    let scans = 0;
    bridge.usageOverviews = async (names) => {
      const scan = scans++;
      const rows = await original(names);
      return rows.map((row, index) => {
        const newDay = scan > 1 || (scan === 1 && index === 1);
        const day = newDay ? "2026-08-28" : "2026-08-27";
        return {
          ...row,
          summaries: row.summaries.map((summary) => summary.range !== "today" ? summary : {
            ...summary, since: day, until: day,
            tokens: { ...summary.tokens, total_tokens: newDay ? 10 * scan : 1_240 },
          }),
        };
      });
    };
  });
  await page.getByRole("button", { name: "Live", exact: true }).click();
  await expect(page.getByTestId("live-total-tokens")).toHaveText("2,480");
  await page.clock.fastForward(15_000);
  await expect(page.getByRole("alert")).toContainText("inconsistent dates for today");
  await expect(page.getByTestId("live-total-tokens")).toHaveText("2,480");
  await expect(page.getByTestId("live-token-delta")).toHaveText("+0");
  await page.clock.fastForward(15_000);
  await expect(page.getByTestId("live-total-tokens")).toHaveText("40");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByTestId("live-token-delta")).toHaveText("+0");
  await page.clock.fastForward(15_000);
  await expect(page.getByTestId("live-token-delta")).toHaveText("+20");
});

test("rebases Live when All Sources changes membership", async ({ page }) => {
  await page.clock.install();
  await injectMixedSources(page);
  await page.goto("/");
  await page.getByLabel("Usage source").selectOption("all");
  await expect(page.getByTestId("total-tokens")).toHaveText("2,480");
  await page.getByRole("button", { name: "Live", exact: true }).click();
  await expect(page.getByTestId("live-total-tokens")).toHaveText("2,480");
  await expect(page.getByText("3 registered · 2 ready")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const diagnostics = bridge.sourceDiagnostics;
    bridge.sourceDiagnostics = async () => (await diagnostics()).filter((row) => row.name !== "cursor");
  });
  await page.clock.fastForward(15_000);
  await expect(page.getByTestId("live-total-tokens")).toHaveText("1,240");
  await expect(page.getByText("3 registered · 1 ready")).toBeVisible();
  await expect(page.getByTestId("live-token-delta")).toHaveText("+0");
  await expect(page.getByTestId("live-cost-delta")).toContainText("Cost delta unavailable");

  await page.evaluate(() => { window.__CCSTATS_TEST_BRIDGE__!.sourceDiagnostics = async () => []; });
  await page.clock.fastForward(15_000);
  await expect(page.getByText("3 registered · 0 ready")).toBeVisible();
  await expect(page.getByRole("alert")).toContainText("showing the last trusted snapshot");
  await expect(page.getByTestId("live-total-tokens")).toHaveText("1,240");
});

for (const action of ["switching source", "pausing and resuming"] as const) {
  test(`ignores pending Live discovery after ${action}`, async ({ page }) => {
    await page.clock.install();
    await injectMixedSources(page);
    await page.goto("/");
    await page.getByLabel("Usage source").selectOption("all");
    await page.getByRole("button", { name: "Live", exact: true }).click();
    await expect(page.getByTestId("live-total-tokens")).toHaveText("2,480");
    await page.evaluate(() => {
      const bridge = window.__CCSTATS_TEST_BRIDGE__!;
      const discover = bridge.sourceDiagnostics;
      window.__CCSTATS_TEST_CALLS__!.length = 0;
      bridge.sourceDiagnostics = async () => {
        bridge.sourceDiagnostics = discover;
        const rows = await discover();
        await new Promise<void>((resolve) => {
          window.addEventListener("finish-live-discovery", () => resolve(), { once: true });
        });
        return rows.filter((row) => row.name !== "cursor");
      };
    });

    await page.clock.fastForward(15_000);
    await expect(page.getByRole("button", { name: "Refresh ledger" })).toBeDisabled();
    if (action === "switching source") {
      await page.getByLabel("Usage source").selectOption("codex");
      await expect(page.getByTestId("live-total-tokens")).toHaveText("1,240");
    } else {
      await page.getByRole("button", { name: "Pause monitoring" }).click();
      await page.getByRole("button", { name: "Resume monitoring" }).click();
    }
    await page.evaluate(() => window.dispatchEvent(new Event("finish-live-discovery")));

    await expect(page.getByRole("button", { name: "Refresh ledger" })).toBeEnabled();
    expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual(action === "switching source" ? ["codex"] : []);
    await expect(page.getByText("3 registered · 2 ready")).toBeVisible();
    await expect(page.getByTestId("live-token-delta")).toHaveText("+0");

    if (action === "pausing and resuming") {
      await page.clock.fastForward(15_000);
      await expect.poll(() => page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual(["usageOverviews", "codex", "cursor"]);
    }
  });
}

test("a paused poll preserves the last warning and allows manual refresh", async ({ page }) => {
  await page.clock.install();
  await injectBridge(page, { liveGrowth: true });
  await page.goto("/");
  await page.getByRole("button", { name: "Live", exact: true }).click();
  const total = page.getByTestId("live-total-tokens");
  const refresh = page.getByRole("button", { name: "Refresh ledger" });
  await expect(total).toHaveText("1,240");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageOverview;
    let reads = 0;
    bridge.usageOverview = async (source) => {
      if (++reads === 1) throw new Error("Latest scan failed");
      bridge.usageOverview = original;
      const snapshot = await original(source);
      await new Promise<void>((resolve) => {
        window.addEventListener("finish-paused-scan", () => resolve(), { once: true });
      });
      return snapshot;
    };
  });

  await page.clock.fastForward(15_000);
  await expect(page.getByRole("alert")).toContainText("Latest scan failed");
  await page.clock.fastForward(15_000);
  await expect(refresh).toBeDisabled();
  await page.getByRole("button", { name: "Pause monitoring" }).click();
  await page.evaluate(() => window.dispatchEvent(new Event("finish-paused-scan")));

  await expect(refresh).toBeEnabled();
  await expect(total).toHaveText("1,240");
  await expect(page.getByRole("alert")).toContainText("Latest scan failed");
  await refresh.click();
  await expect(total).toHaveText("1,740");
  await expect(page.getByRole("button", { name: "Resume monitoring" })).toBeVisible();
});

test("rejects mixed ready/error diagnostics before starting live All Sources", async ({ page }) => {
  await injectMixedSources(page);
  await page.goto("/");
  await page.getByLabel("Usage source").selectOption("all");
  await expect(page.getByTestId("total-tokens")).toHaveText("2,480");
  await corruptCursorCredentials(page);

  await page.getByRole("button", { name: "Live", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText(cursorCredentialError);
  await expect(page.getByTestId("live-total-tokens")).toHaveCount(0);
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);
});

test("rejects mixed ready/error diagnostics on live refresh and labels retained data", { tag: "@desktop-handover" }, async ({ page }) => {
  await page.clock.install();
  await injectMixedSources(page);
  await page.goto("/");
  await page.getByLabel("Usage source").selectOption("all");
  await expect(page.getByTestId("total-tokens")).toHaveText("2,480");
  await page.getByRole("button", { name: "Live", exact: true }).click();
  await expect(page.getByTestId("live-total-tokens")).toHaveText("2,480");
  await corruptCursorCredentials(page);

  await page.clock.fastForward(15_000);
  await expect(page.getByRole("alert")).toContainText(cursorCredentialError);
  await expect(page.getByRole("alert")).toContainText("Refresh failed; showing the last trusted snapshot");
  await expect(page.getByTestId("live-total-tokens")).toHaveText("2,480");
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);
});

for (const source of ["claude", "all"] as const) {
  test(`controls automatic retries before the first Live snapshot for ${source}`, async ({ page }) => {
    await page.clock.install();
    await injectBridge(page);
    await page.goto("/");
    await expect(page.getByTestId("total-tokens")).toHaveText("1,240");
    if (source === "all") {
      await page.getByLabel("Usage source").selectOption("all");
      await expect(page.getByRole("button", { name: "Live", exact: true })).toBeEnabled();
    }
    await page.evaluate(() => {
      const bridge = window.__CCSTATS_TEST_BRIDGE__!;
      const original = bridge.usageOverview;
      window.__CCSTATS_TEST_CALLS__!.length = 0;
      let reads = 0;
      bridge.usageOverview = async (name) => {
        const row = await original(name);
        if (++reads === 1) throw new Error("Initial scan failed");
        if (reads === 2) await new Promise<void>((resolve) => {
          window.addEventListener("finish-first-live-retry", () => resolve(), { once: true });
        });
        return row;
      };
    });
    const reads = () => page.evaluate(() => window.__CCSTATS_TEST_CALLS__!.length);
    const pause = page.getByRole("button", { name: "Pause monitoring" });
    const resume = page.getByRole("button", { name: "Resume monitoring" });
    const retry = page.getByRole("button", { name: "Try again" });

    await page.getByRole("button", { name: "Live", exact: true }).click();
    await expect(page.getByRole("alert")).toContainText("Initial scan failed");
    await expect(page.getByRole("alert")).toContainText("Automatic retries every 15 seconds");
    await pause.click();
    await page.clock.fastForward(30_000);
    expect(await reads()).toBe(1);
    await resume.click();
    await page.clock.fastForward(15_000);
    await expect.poll(reads).toBe(2);
    await expect(retry).toBeDisabled();
    await pause.click();
    await page.evaluate(() => window.dispatchEvent(new Event("finish-first-live-retry")));
    await expect(retry).toBeEnabled();
    await expect(page.getByRole("alert")).toContainText("Automatic retries paused");
    await expect(page.getByTestId("live-total-tokens")).toHaveCount(0);
    await retry.click();
    await expect(page.getByTestId("live-total-tokens")).toHaveText("1,240");
    await expect(page.getByTestId("live-token-delta")).toHaveText("+0");
    await expect(resume).toBeVisible();
    await page.clock.fastForward(30_000);
    expect(await reads()).toBe(3);
  });
}

test("keeps the last snapshot warning throughout a manual Live retry", async ({ page }) => {
  await page.clock.install();
  await injectBridge(page, { liveGrowth: true });
  await page.goto("/");
  await page.getByRole("button", { name: "Live", exact: true }).click();
  const total = page.getByTestId("live-total-tokens");
  const refresh = page.getByRole("button", { name: "Refresh ledger" });
  const warning = page.getByRole("alert");
  await expect(total).toHaveText("1,240");
  await page.getByRole("button", { name: "Pause monitoring" }).click();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageOverview;
    let attempts = 0;
    bridge.usageOverview = async (source) => {
      if (++attempts === 1) throw new Error("Ledger temporarily busy");
      await new Promise<void>((resolve) => {
        window.addEventListener("finish-manual-live-read", () => resolve(), { once: true });
      });
      return original(source);
    };
  });

  await refresh.click();
  await expect(warning).toContainText("Ledger temporarily busy");
  await refresh.click();
  await expect(refresh).toBeDisabled();
  await expect(total).toHaveText("1,240");
  await expect(warning).toContainText("showing the last trusted snapshot");
  await expect(warning).toContainText("Ledger temporarily busy");
  await page.evaluate(() => window.dispatchEvent(new Event("finish-manual-live-read")));
  await expect(total).toHaveText("1,490");
  await expect(warning).toHaveCount(0);
  await expect(refresh).toBeEnabled();
  await expect(page.getByRole("button", { name: "Resume monitoring" })).toBeVisible();
});
