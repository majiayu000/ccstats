import { expect, test } from "@playwright/test";
import { injectBridge } from "./fixtures/overview-bridge";

test("shows real history dates and exports CSV and JSON", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByRole("button", { name: "History" }).click();
  await expect(page.getByRole("heading", { name: "History", exact: true })).toBeVisible();
  await expect(page.getByRole("row", { name: /2026-08-30/ })).toContainText("Unknown");
  await page.getByRole("button", { name: "Export CSV" }).click();
  await page.getByRole("button", { name: "Export JSON" }).click();
  await expect.poll(() => page.evaluate(() => window.__CCSTATS_TEST_EXPORT_CALLS__)).toEqual([
    "claude:today:csv",
    "claude:today:json",
  ]);
});

test("keeps history visible and retries a failed export without reloading", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "History" }).click();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.exportHistory;
    bridge.exportHistory = async () => {
      bridge.exportHistory = original;
      throw new Error("export unavailable");
    };
  });

  const csv = page.getByRole("button", { name: "Export CSV" });
  await csv.click();
  await expect(page.getByRole("alert")).toHaveText("CSV export failed: export unavailable");
  await expect(page.getByRole("row", { name: /2026-08-30/ })).toBeVisible();
  const download = page.waitForEvent("download");
  await csv.click();
  expect((await download).suggestedFilename()).toBe("ccstats-claude-today.csv");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("ignores an old export failure after changing the history range", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "History" }).click();
  await page.evaluate(() => {
    window.__CCSTATS_TEST_BRIDGE__!.exportHistory = () => new Promise<string>((_, reject) => {
      window.addEventListener("reject-export", () => reject(new Error("old export failed")), { once: true });
    });
  });

  const json = page.getByRole("button", { name: "Export JSON" });
  await json.click();
  await expect(page.getByRole("button", { name: "Export CSV" })).toBeDisabled();
  const week = page.getByRole("button", { name: "This week" });
  await week.click();
  await expect(week).toHaveAttribute("aria-pressed", "true");
  await expect(json).toBeDisabled();
  await page.evaluate(() => window.dispatchEvent(new Event("reject-export")));
  await expect(json).toBeEnabled();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByRole("row", { name: /2026-08-30/ })).toBeVisible();
});

test("keeps the latest history request when an older range finishes later", async ({ page }) => {
  await injectBridge(page);
  await page.addInitScript(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const original = bridge.usageHistory;
    bridge.usageHistory = async (source, range) => {
      const result = await original(source, range);
      await new Promise((resolve) => setTimeout(resolve, range === "today" ? 120 : 10));
      return { ...result, range, points: result.points.map((point, index) => ({ ...point, date: range === "today" ? `2026-09-${String(index + 1).padStart(2, "0")}` : `2026-08-${String(index + 27).padStart(2, "0")}` })) };
    };
  });
  await page.goto("/");

  await page.getByRole("button", { name: "History" }).click();
  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByRole("cell", { name: "2026-08-31", exact: true }).first()).toBeVisible();
  await page.waitForTimeout(150);
  await expect(page.getByRole("cell", { name: "2026-09-01", exact: true })).toHaveCount(0);
});

test("leaves a time slot for each unrecorded day between two history bars", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.usageHistory;
    bridge.usageHistory = async (source, range) => {
      const data = await read(source, range);
      return range === "today"
        ? { ...data, as_of_date: "2026-08-31", points: [data.points[4]] }
        : { ...data, as_of_date: "2026-08-31", points: [data.points[0], data.points[3]] };
    };
  });
  await page.getByRole("button", { name: "History", exact: true }).click();
  await page.getByRole("button", { name: "This month", exact: true }).click();
  const bars = page.getByRole("group", { name: "Token history chart" }).locator(".chart-slot");
  await expect(bars).toHaveCount(2);
  const metrics = await bars.evaluateAll((elements) => elements.map((element) => {
    const bounds = element.getBoundingClientRect();
    return { width: bounds.width, left: bounds.left, column: (element as HTMLElement).style.gridColumnStart };
  }));
  expect(metrics.map(({ column }) => column)).toEqual(["1", "4"]);
  expect(metrics[1].left - metrics[0].left).toBeGreaterThan(2.5 * metrics[0].width);
  await expect(page.locator(".history-chart figcaption")).toContainText("2 calendar days have no records");
  await expect(page.getByRole("row", { name: /2026-08-28|2026-08-29/ })).toHaveCount(0);
});
