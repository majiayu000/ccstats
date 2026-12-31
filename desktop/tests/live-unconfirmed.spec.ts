import { expect, test } from "@playwright/test";
import { injectBridge } from "./fixtures/overview-bridge";
import { injectMixedSources } from "./fixtures/mixed-sources";

for (const scenario of ["unconfirmed baseline", "unconfirmed refresh", "clean zero", "quiet day with undated errors"] as const) {
  test(`handles a Live scan with no valid records: ${scenario}`, async ({ page }) => {
    await page.clock.install();
    await injectBridge(page, { liveGrowth: true });
    await page.goto("/");
    await expect(page.getByTestId("overview-content")).toBeVisible();
    await page.evaluate((scenario) => {
      const bridge = window.__CCSTATS_TEST_BRIDGE__!;
      const original = bridge.usageOverview;
      let reads = 0;
      bridge.usageOverview = async (source) => {
        const result = await original(source);
        if (++reads !== (scenario === "unconfirmed refresh" ? 2 : 1)) return result;
        return { ...result, summaries: result.summaries.map((row) => row.range !== "today" && scenario !== "unconfirmed baseline" ? row : {
          ...row, valid_entries: 0, parse_error_entries: scenario === "clean zero" ? 0 : 3,
          models: [], cost: 0, cost_usd: 0, pricing_source: "cache",
          tokens: { ...row.tokens, input_tokens: 0, output_tokens: 0, reasoning_tokens: 0, cache_read_tokens: 0, cache_hit_rate: null, total_tokens: 0 },
        }) };
      };
    }, scenario);
    await page.getByRole("button", { name: "Live", exact: true }).click();
    const total = page.getByTestId("live-total-tokens");
    const delta = page.getByTestId("live-token-delta");
    const alert = page.getByRole("alert");
    if (scenario === "unconfirmed refresh") {
      await expect(total).toHaveText("1,240");
      await page.clock.fastForward(15_000);
    }
    const zeroBaseline = scenario === "clean zero" || scenario === "quiet day with undated errors";
    if (zeroBaseline) {
      await expect(total).toHaveText("0");
      await expect(alert).toHaveCount(0);
      await expect(page.getByText("3 malformed records were rejected")).toHaveCount(scenario === "clean zero" ? 0 : 1);
    } else {
      await expect(alert).toContainText("Cannot confirm today's usage");
      await expect(alert).toContainText("Combined scan errors: 3");
      if (scenario === "unconfirmed baseline") {
        await expect(total).toHaveCount(0);
        await expect(delta).toHaveCount(0);
      } else {
        await expect(alert).toContainText("showing the last trusted snapshot");
        await expect(total).toHaveText("1,240");
        await expect(delta).toHaveText("+0");
        await expect(page.getByTestId("live-cost-delta")).toHaveText("+$0.00");
      }
    }
    await page.clock.fastForward(15_000);
    await expect(alert).toHaveCount(0);
    await expect(total).toHaveText(scenario === "unconfirmed refresh" ? "1,740" : "1,490");
    await expect(delta).toHaveText(zeroBaseline ? "+1,490" : scenario === "unconfirmed refresh" ? "+500" : "+0");
    await expect(page.getByTestId("live-cost-delta")).toHaveText(zeroBaseline ? "+$2.50" : scenario === "unconfirmed refresh" ? "+$1.00" : "+$0.00");
  });
}

for (const firstFailedRead of [true, false]) {
  test(`keeps All Sources Live totals trustworthy when one ledger fails on the ${firstFailedRead ? "first read" : "refresh"}`, async ({ page }) => {
    await page.clock.install();
    await injectMixedSources(page);
    await page.goto("/");
    await page.getByLabel("Usage source").selectOption("all");
    await expect(page.getByTestId("total-tokens")).toHaveText("2,480");
    await page.evaluate((firstFailedRead) => {
      const bridge = window.__CCSTATS_TEST_BRIDGE__!;
      const original = bridge.usageOverviews;
      let reads = 0;
      bridge.usageOverviews = async (names) => {
        const rows = await original(names);
        if (++reads !== (firstFailedRead ? 1 : 2)) return rows;
        return rows.map((source) => source.source_name !== "codex" ? source : {
          ...source, summaries: source.summaries.map((row) => !firstFailedRead && row.range !== "today" ? row : {
            ...row, valid_entries: 0, parse_error_entries: 3, models: [], cost: null, cost_usd: null,
            tokens: { ...row.tokens, input_tokens: 0, output_tokens: 0, reasoning_tokens: 0, cache_read_tokens: 0, cache_hit_rate: null, total_tokens: 0 },
          }),
        });
      };
    }, firstFailedRead);
    await page.getByRole("button", { name: "Live", exact: true }).click();
    const total = page.getByTestId("live-total-tokens");
    const delta = page.getByTestId("live-token-delta");
    if (!firstFailedRead) {
      await expect(total).toHaveText("2,480");
      await page.clock.fastForward(15_000);
    }
    await expect(page.getByRole("alert")).toContainText("Cannot confirm today's usage for OpenAI Codex");
    if (firstFailedRead) await expect(total).toHaveCount(0);
    else {
      await expect(total).toHaveText("2,480");
      await expect(delta).toHaveText("+0");
    }
    await page.clock.fastForward(15_000);
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(total).toHaveText("2,480");
    await expect(delta).toHaveText("+0");
  });
}

test("retains a valid zero-token record when a later Live scan cannot confirm it", async ({ page }) => {
  await page.clock.install();
  await injectBridge(page, { liveGrowth: true });
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageOverview;
    let reads = 0;
    bridge.usageOverview = async (source) => {
      const result = await original(source);
      const read = ++reads;
      if (read > 2) return result;
      return { ...result, summaries: result.summaries.map((row) => row.range !== "today" ? row : {
        ...row, valid_entries: read === 1 ? 1 : 0, parse_error_entries: read === 1 ? 0 : 3,
        cost: read === 1 ? 2 : 0, cost_usd: read === 1 ? 2 : 0, models: [],
        tokens: { ...row.tokens, input_tokens: 0, output_tokens: 0, reasoning_tokens: 0, cache_read_tokens: 0, cache_hit_rate: null, total_tokens: 0 },
      }) };
    };
  });
  await page.getByRole("button", { name: "Live", exact: true }).click();
  const costDelta = page.getByTestId("live-cost-delta");
  await expect(costDelta).toHaveText("+$0.00");
  await page.clock.fastForward(15_000);
  await expect(page.getByRole("alert")).toContainText("Cannot confirm today's usage");
  await expect(costDelta).toHaveText("+$0.00");
  await page.clock.fastForward(15_000);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(costDelta).toHaveText("+$1.00");
});
