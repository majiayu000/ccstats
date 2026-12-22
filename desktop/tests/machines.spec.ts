import { expect, test } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { corruptCursorCredentials, cursorCredentialError, injectMixedSources } from "./fixtures/mixed-sources";
import { injectBridge } from "./fixtures/overview-bridge";

test("persists this machine and imports a remote machine rollup", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Machines" }).click();

  await expect(page.getByRole("heading", { name: "Machine rollup", level: 2 })).toBeVisible();
  await expect(page.getByText("No machine snapshots yet.")).toBeVisible();
  await page.getByLabel("Local machine name").fill("Studio Mac");
  await page.getByRole("button", { name: "Capture this machine" }).click();
  await expect(page.getByRole("row", { name: /Studio Mac/ })).toBeVisible();
  await expect(page.getByTestId("machines-month")).toHaveText("24,900");

  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: "Export snapshots" }).click();
  const exported = await download;
  expect(exported.suggestedFilename()).toBe("ccstats-machine-snapshots.json");
  const bundle = JSON.parse(await readFile(await exported.path(), "utf8"));
  expect(bundle).toMatchObject({
    schema_version: 2,
    machines: [{ machine_id: "local-1", machine_name: "Studio Mac" }],
  });
  const remote = { ...bundle.machines[0], machine_id: "remote-1", machine_name: "Remote laptop" };
  await page.getByLabel("Import machine snapshots").setInputFiles({
    name: "remote.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify({ ...bundle, machines: [remote] })),
  });
  await expect(page.getByRole("row", { name: /Remote laptop/ })).toBeVisible();
  await expect(page.getByTestId("machines-month")).toHaveText("49,800");

  await page.getByLabel("Import machine snapshots").setInputFiles({
    name: "unsupported.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify({ ...bundle, schema_version: 99, machines: [remote] })),
  });
  await expect(page.getByRole("alert")).toHaveText("unsupported machine snapshot bundle version 99");
  await expect(page.getByRole("row", { name: /Remote laptop/ })).toBeVisible();
  await expect(page.getByTestId("machines-month")).toHaveText("49,800");

  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test("rejects mixed ready/error diagnostics before saving a machine snapshot", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectMixedSources(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Machines", exact: true }).click();
  await expect(page.getByText("No machine snapshots yet.")).toBeVisible();
  await corruptCursorCredentials(page);

  await page.getByRole("button", { name: "Capture this machine" }).click();
  await expect(page.getByRole("alert")).toContainText(cursorCredentialError);
  await expect(page.getByText("No machine snapshots yet.")).toBeVisible();
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual([]);

  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const diagnostics = bridge.sourceDiagnostics;
    bridge.sourceDiagnostics = async () => (await diagnostics()).map((row) => row.name === "cursor"
      ? { ...row, status: "missing", detail: "No credentials configured" } : row);
  });
  await page.getByRole("button", { name: "Capture this machine" }).click();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByTestId("machines-today")).toHaveText("1,240");
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__)).toEqual(["usageOverviews", "codex", "saveMachineSnapshot"]);
});

test("distinguishes missing machine snapshots from measured zero and unknown cost", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  const machines = page.getByRole("button", { name: "Machines", exact: true });
  await machines.click();
  const cards = page.locator(".machine-totals");
  await expect(cards.locator("strong")).toHaveText(["—", "—", "—"]);
  await expect(cards.getByText("No current snapshot", { exact: true })).toHaveCount(3);

  await page.getByRole("button", { name: "Overview", exact: true }).click();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const totals = { today_tokens: 0, week_tokens: 0, month_tokens: 1250, today_cost: 0, week_cost: 0, month_cost: null };
    bridge.machineRollup = async () => ({
      local_machine_id: "local-1", local_machine_name: null, currency: "USD",
      today_current_machines: 0, week_current_machines: 1, month_current_machines: 1,
      totals,
      machines: [{
        machine_id: "remote-1", machine_name: "Remote laptop", captured_at_ms: 1_788_316_800_000,
        is_local: false, source_count: 1, currency: "USD",
        today_current: false, week_current: true, month_current: true, totals,
      }],
    });
  });
  await machines.click();
  await expect(cards.locator("strong")).toHaveText(["—", "0", "1,250"]);
  await expect(cards.locator("small")).toHaveText(["No current snapshot", "$0.00", "Unknown"]);
  await expect(page.getByRole("status")).toContainText("Stale ranges");
  await expect(page.getByRole("row", { name: /Remote laptop/ })).toBeVisible();
});
