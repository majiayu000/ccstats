import { expect, test } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { injectBridge } from "./fixtures/overview-bridge";

test("only de-indents oversized snapshot downloads and keeps an explicit backup warning", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Machines" }).click();
  await expect(page.getByRole("heading", { name: "Machine rollup", level: 2 })).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const cap = 10 * 1024 * 1024;
    const empty = '{"schema_version":2,"machines":[]}';
    const exact = empty + " ".repeat(cap - empty.length);
    const opaque = '{"schema_version":2,"machines":[{"captured_at_ms":9007199254740993,"machine_name":"中文  \\n  \\"x\\""}]}';
    const items = [exact, opaque.replace("{", "{\r\n" + " ".repeat(cap)), "\n" + exact + " ", empty];
    bridge.exportMachineBundle = async () => items.shift()!;
  });
  async function download() {
    const pending = page.waitForEvent("download");
    await page.getByRole("button", { name: "Export snapshots" }).click();
    const file = await pending;
    expect(file.suggestedFilename()).toBe("ccstats-machine-snapshots.json");
    return readFile(await file.path(), "utf8");
  }
  const cap = 10 * 1024 * 1024;
  expect(Buffer.byteLength(await download())).toBe(cap);
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(await download()).toBe('{"schema_version":2,"machines":[{"captured_at_ms":9007199254740993,"machine_name":"中文  \\n  \\"x\\""}]}');
  await expect(page.getByRole("alert")).toHaveCount(0);
  const backup = await download();
  expect(Buffer.byteLength(backup)).toBe(cap + 2);
  expect(backup.startsWith("\n{")).toBe(true);
  await expect(page.getByRole("alert")).toContainText("10 MiB import limit");
  expect(await download()).toBe('{"schema_version":2,"machines":[]}');
  await expect(page.getByRole("alert")).toHaveCount(0);
});
