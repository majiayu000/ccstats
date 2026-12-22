import { expect, test } from "@playwright/test";
import { injectBridge } from "./fixtures/overview-bridge";

test("separates model turns from independently counted tool calls", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByRole("button", { name: "Turns & tools" }).click();

  await expect(page.getByRole("heading", { name: "Turn and tool evidence" })).toBeVisible();
  await expect(page.getByTestId("activity-turn-count")).toHaveText("2");
  await expect(page.getByTestId("activity-tool-count")).toHaveText("5");
  await expect(page.getByText("Read", { exact: true })).toBeVisible();
  await expect(page.getByText("Tool tokens remain unknown")).toBeVisible();

  await page.getByLabel("Usage source").selectOption("codex");
  await expect(page.getByText("This source does not expose tool-call records.")).toBeVisible();
  await expect(page.getByTestId("activity-turn-count")).toHaveText("2");
});

test("explains signed provider adjustments on individual turns even when they cancel out", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.turnToolBreakdown;
    bridge.turnToolBreakdown = async (source, range) => {
      const result = await original(source, range);
      if (range === "today") {
        result.turns.forEach(({ tokens }, index) => {
          const adjustment = index === 0 ? 25 : -25;
          tokens.reported_total_adjustment = adjustment;
          tokens.total_tokens += adjustment;
        });
      } else if (range === "this_week") {
        // Keep one explicit zero and simulate a missing field on the other row.
        Reflect.deleteProperty(result.turns[1].tokens, "reported_total_adjustment");
      }
      return result;
    };
  });

  await page.getByRole("button", { name: "Turns & tools" }).click();
  const totals = page.getByRole("region", { name: "Recent model turns" }).locator("tbody td:last-child");
  await expect(totals).toHaveText([/^625\s*Provider adjustment: \+25$/, /^575\s*Provider adjustment: -25$/]);
  await expect(page.getByTestId("activity-tool-count")).toHaveText("5");

  await page.getByRole("button", { name: "This week" }).click();
  await expect(totals).toHaveText(["600", "600"]);
});

test("counts model calls in shown records separately from turns and tools", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.turnToolBreakdown;
    bridge.turnToolBreakdown = async (source, range) => {
      const result = await original(source, range);
      const total = range === "today" ? 1 : range === "this_week" ? 137 : 0;
      const turns = Array.from({ length: Math.min(100, total) }, (_, i) => ({
        ...result.turns[0],
        message_id: `m-${i}`,
        model_call_count: i === 0 ? 5 : 1,
      }));
      return { ...result, turns, total_turns: total, quality: { ...result.quality, valid_entries: total } };
    };
  });

  await page.getByRole("button", { name: "Turns & tools" }).click();
  const calls = page.getByTestId("activity-shown-model-calls");
  await expect(page.getByTestId("activity-turn-count")).toHaveText("1");
  await expect(calls).toHaveText("Model calls in shown rows: 5");
  await expect(page.getByText("5 calls", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByTestId("activity-turn-count")).toHaveText("137");
  await expect(calls).toHaveText("Model calls in shown rows: 104");
  await expect(page.getByTestId("activity-tool-count")).toHaveText("5");

  await page.getByRole("button", { name: "This month" }).click();
  await expect(page.getByText("0 shown", { exact: true })).toBeVisible();
  await expect(calls).toHaveCount(0);
});

test("keeps rare calls visible without claiming the other tool made every call", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.turnToolBreakdown;
    bridge.turnToolBreakdown = async (source, range) => {
      const result = await original(source, range);
      if (range === "today") {
        result.tools = [{ name: "Read", calls: 9999 }, { name: "Bash", calls: 1 }];
        result.tool_calls_total = 10000;
      } else {
        result.tools = [{ name: "Read", calls: 10001 }];
        result.tool_calls_total = 10001;
      }
      return result;
    };
  });
  await page.getByRole("button", { name: "Turns & tools" }).click();
  await expect(page.getByTestId("activity-tool-count")).toHaveText("10,000");
  await expect(page.getByText("9,999 · >99.9%", { exact: true })).toBeVisible();
  await expect(page.getByText("1 · <0.1%", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByText("10,001 · 100.0%", { exact: true })).toBeVisible();
});

test("explains tool matching only for sources with tool records", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Turns & tools" }).click();

  const method = page.getByRole("complementary", { name: "Evidence method" });
  const source = page.getByLabel("Usage source");
  await expect(method).toContainText("Without a full identity, each record counts.");
  await expect(page.getByTestId("activity-tool-count")).toHaveText("5");

  await source.selectOption("codex");
  await expect(method).toContainText("Not applicable: this source does not report tool calls.");
  await expect(method).not.toContainText("tool-use ID");
  await expect(page.getByTestId("activity-tool-count")).toHaveText("—");

  await source.selectOption("claude");
  await expect(method).toContainText("Repeated session key + message ID + tool-use ID combinations count once.");
  await expect(method).not.toContainText("Not applicable:");
  await expect(page.getByTestId("activity-tool-count")).toHaveText("5");
});

test("does not carry Activity results or failures into the next source or period", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.turnToolBreakdown;
    bridge.turnToolBreakdown = async (source, range) => {
      // This runs inside the committed scope's effect, before its loading update can mask stale UI.
      if (document.querySelector(".workspace-content .activity-workbench, .workspace-content .error-state")) {
        throw new Error("Previous activity still mounted when the next scan started");
      }
      if (source === "codex" && range === "this_week") throw new Error("Weekly scan failed");
      return read(source, range);
    };
  });

  await page.getByRole("button", { name: "Turns & tools" }).click();
  await expect(page.getByTestId("activity-tool-count")).toHaveText("5");
  await page.getByLabel("Usage source").selectOption("codex");
  await expect(page.getByTestId("activity-tool-count")).toHaveText("—");
  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByRole("alert")).toContainText("Weekly scan failed");
  await page.getByRole("button", { name: "Today", exact: true }).click();
  await expect(page.getByTestId("activity-turn-count")).toHaveText("2");
  await expect(page.getByRole("alert")).toHaveCount(0);
});
