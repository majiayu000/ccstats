import { expect, test } from "@playwright/test";
import { injectBridge } from "./fixtures/overview-bridge";

test("an unreadable turn scan preserves independent tools and recovers on refresh", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.turnToolBreakdown;
    let failed = false;
    bridge.turnToolBreakdown = async (source, range) => {
      const result = await original(source, range);
      if (failed) return result;
      failed = true;
      return {
        ...result,
        total_turns: 0,
        turns: [],
        quality: { valid_entries: 0, dedup_skipped_entries: 0, parse_error_entries: 5 },
      };
    };
  });

  await page.getByRole("button", { name: "Turns & tools" }).click();
  const activity = page.getByRole("region", { name: "Turn and tool evidence" });
  await expect(activity.getByRole("alert")).toContainText("No model turns returned for this period.");
  await expect(activity.getByTestId("activity-turn-count")).toHaveText("—");
  await expect(activity.getByText("Scan errors: 5", { exact: false })).toBeVisible();
  await expect(activity.getByText("Complete window")).toHaveCount(0);
  await expect(activity.getByText("No usage-bearing turns in this window.")).toHaveCount(0);
  await expect(activity.getByTestId("activity-tool-count")).toHaveText("5");
  await expect(activity.getByText("Read", { exact: true })).toBeVisible();

  await activity.getByRole("button", { name: "Refresh activity" }).click();
  await expect(activity.getByTestId("activity-turn-count")).toHaveText("2");
  await expect(activity.getByText("Complete window")).toBeVisible();
  await expect(activity.getByRole("alert")).toHaveCount(0);
});

test("partial scans keep the row cap and healthy empty scans still report zero", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.turnToolBreakdown;
    bridge.turnToolBreakdown = async (source, range) => {
      const result = await original(source, range);
      const total = range === "today" ? 2 : range === "this_week" ? 101 : 0;
      return {
        ...result,
        total_turns: total,
        turns: Array.from({ length: Math.min(total, 100) }, (_, index) => ({
          ...result.turns[0], message_id: "turn-" + index,
        })),
        quality: { valid_entries: total, dedup_skipped_entries: 0, parse_error_entries: total ? 1 : 0 },
      };
    };
  });

  await page.getByRole("button", { name: "Turns & tools" }).click();
  const activity = page.getByRole("region", { name: "Turn and tool evidence" });
  await expect(activity.getByRole("status")).toContainText("Turn counts may be incomplete.");
  await expect(activity.getByText("Complete window")).toHaveCount(0);
  await expect(activity.locator("tbody tr")).toHaveCount(2);
  await page.getByRole("button", { name: "This week" }).click();
  await expect(activity.getByTestId("activity-turn-count")).toHaveText("101");
  await expect(activity.getByText("Latest 100 shown")).toBeVisible();
  await expect(activity.getByRole("status")).toContainText("Turn counts may be incomplete.");
  await expect(activity.locator("tbody tr")).toHaveCount(100);

  await page.getByRole("button", { name: "This month" }).click();
  await expect(activity.getByTestId("activity-turn-count")).toHaveText("0");
  await expect(activity.getByText("No usage-bearing turns in this window.")).toBeVisible();
  await expect(activity.getByRole("status")).toHaveCount(0);
  await expect(activity.getByRole("alert")).toHaveCount(0);
});
