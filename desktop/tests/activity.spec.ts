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
