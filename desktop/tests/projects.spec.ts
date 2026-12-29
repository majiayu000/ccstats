import { expect, test, type Page } from "@playwright/test";
import { injectMixedSources } from "./fixtures/mixed-sources";
import { injectBridge } from "./fixtures/overview-bridge";

test("drills from a project into its real sessions", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByRole("button", { name: "Projects" }).click();
  await expect(page.getByRole("heading", { name: "Projects & sessions" })).toBeVisible();
  await expect(page.getByRole("row", { name: /ccstats/ })).toContainText("1,200");
  await page.getByRole("button", { name: /ccstats/ }).click();
  await expect(page.getByText("session-abc123")).toBeVisible();
  await expect(page.locator(".session-title-text")).toHaveText("完善用量聚合");
  await expect(page.getByText(/Source summary/)).toBeVisible();
});

test("keeps a missing project path selectable and distinct from a named project", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const data = await read(source, range);
      const named = data.projects[0];
      named.project_name = "Unknown project";
      named.project_path = "/work/Unknown project";
      named.sessions[0].project_path = named.project_path;
      const metrics = {
        ...named.metrics, cost: null, cost_usd: null, pricing_source: "unknown",
        tokens: { ...named.metrics.tokens, input_tokens: 40, output_tokens: 0, reasoning_tokens: 0, cache_read_tokens: 0, cache_hit_rate: 0, total_tokens: 40 },
      };
      data.projects.push({
        ...named, project_name: "", project_path: "", metrics,
        sessions: [{ ...named.sessions[0], session_id: "no-path-session", project_path: "", metrics }],
      });
      return data;
    };
  });

  const missing = "Unknown project (no path recorded)";
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  const named = page.getByRole("button", { name: "Unknown project", exact: true });
  const unassigned = page.getByRole("button", { name: missing, exact: true });
  await named.click();
  await expect(page.locator(".session-identity")).toHaveText("session-abc123");
  await named.press("Tab");
  await expect(unassigned).toBeFocused();
  await unassigned.press("Enter");
  await expect(page.getByRole("heading", { name: missing })).toBeVisible();
  await expect(page.locator(".session-identity")).toHaveText("no-path-session");
  await expect(page.locator(".session-list dl")).toContainText("40");
  await expect(unassigned).toHaveAttribute("aria-pressed", "true");

  await page.getByRole("button", { name: "Top consumers" }).click();
  const rows = page.locator(".consumer-pane").filter({ hasText: "Projects" }).locator("tbody tr");
  await expect(rows.locator(".identity-cell")).toHaveText(["Unknown project", missing]);
  await expect(rows.locator("td:nth-child(4)")).toHaveText(["96.8%", "3.2%"]);
});

test("keeps manual titles and pending edits scoped to the selected project", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const data = await read(source, range);
      const first = data.projects[0];
      const path = "/work/second";
      data.projects.push({
        ...first, project_name: "second", project_path: path,
        sessions: first.sessions.map((session) => ({ ...session, project_path: path })),
      });
      return data;
    };
    localStorage.setItem('ccstats.session-title:["claude","session-abc123"]', "Legacy title");
  });

  await openSession(page);
  const title = page.locator(".session-title-text");
  const rename = page.getByRole("button", { name: "Rename session session-abc123" });
  const input = page.getByLabel("Session title", { exact: true });
  const first = page.getByRole("button", { name: "ccstats", exact: true });
  const second = page.getByRole("button", { name: "second", exact: true });
  await expect(title).toHaveText("Legacy title");
  await rename.click();
  await input.fill("First project only");
  await page.getByRole("button", { name: "Save title" }).click();
  await rename.click();
  await input.fill("Unsubmitted draft");
  await second.click();
  await expect(input).toHaveCount(0);
  await expect(title).toHaveText("Legacy title");
  await page.getByRole("button", { name: "Use source title" }).click();
  await expect(title).toHaveText("完善用量聚合");
  await first.click();
  await expect(title).toHaveText("First project only");
  await second.click();
  await expect(title).toHaveText("完善用量聚合");
});

async function openSession(page: Page) {
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  await page.getByRole("button", { name: "ccstats", exact: true }).click();
}

test("session titles persist locally, restore source names, and preserve usage and source identity", async ({ page }, testInfo) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => localStorage.setItem('ccstats.session-title:["codex","session-abc123"]', "Other source title"));
  await openSession(page);
  const usage = await page.locator(".session-list dl").innerText();
  await page.getByRole("button", { name: "Rename session session-abc123" }).click();
  await page.getByLabel("Session title", { exact: true }).fill("手动命名 <b>保留文本</b>");
  await page.getByRole("button", { name: "Save title" }).click();
  await expect(page.locator(".session-title-text")).toHaveText("手动命名 <b>保留文本</b>");
  await expect(page.locator(".session-title-text b")).toHaveCount(0);
  await expect(page.locator(".session-list dl")).toHaveText(usage, { useInnerText: true });
  await page.reload();
  await openSession(page);
  await expect(page.locator(".session-title-text")).toHaveText("手动命名 <b>保留文本</b>");
  await expect(page.getByText(/Manual title/)).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("session-title-saved.png"), fullPage: true });
  await page.getByRole("button", { name: "Use source title" }).click();
  await expect(page.locator(".session-title-text")).toHaveText("完善用量聚合");
  await expect(page.getByText(/Source summary/)).toBeVisible();
  await page.getByRole("button", { name: "Rename session session-abc123" }).click();
  await page.screenshot({ path: testInfo.outputPath("session-title-editor.png"), fullPage: true });
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(await page.evaluate(() => localStorage.getItem('ccstats.session-title:["codex","session-abc123"]'))).toBe("Other source title");
  await page.reload();
  await openSession(page);
  await expect(page.locator(".session-title-text")).toHaveText("完善用量聚合");
});

test("returns keyboard focus to the same session after title actions", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const read = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      const data = await read(source, range);
      const project = data.projects[0];
      project.sessions.push({ ...project.sessions[0], session_id: "session-second" });
      project.session_count = project.sessions.length;
      return data;
    };
  });
  await openSession(page);

  const first = page.getByRole("button", { name: "Rename session session-abc123" });
  const second = page.getByRole("button", { name: "Rename session session-second" });
  const input = page.getByLabel("Session title", { exact: true });
  await first.press("Tab");
  await expect(second).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(input).toBeFocused();
  await input.fill("Second session");
  await input.press("Enter");
  await expect(second).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Use source title" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(second).toBeFocused();

  await page.keyboard.press("Enter");
  await input.press("Tab");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Cancel", exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(second).toBeFocused();
});

test("missing session titles use project, first activity and short ID; empty edits do not save", async ({ page }) => {
  await injectBridge(page, { titleMode: "missing" });
  await page.goto("/");
  await openSession(page);
  const fallback = await page.evaluate(() => `ccstats · ${new Date("2026-08-31T06:00:00Z").toLocaleString()} · session-`);
  await expect(page.locator(".session-title-text")).toHaveText(fallback);
  await expect(page.getByText(/Session label/)).toBeVisible();
  await page.getByRole("button", { name: "Rename session session-abc123" }).click();
  await page.getByLabel("Session title", { exact: true }).fill("   ");
  await page.getByRole("button", { name: "Save title" }).click();
  await expect(page.getByRole("alert")).toContainText("Enter a title");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(page.locator(".session-title-text")).toHaveText(fallback);
});

test("source title errors remain visible while session usage stays available", { tag: "@desktop-handover" }, async ({ page }) => {
  await injectBridge(page, { titleMode: "error" });
  await page.goto("/");
  await openSession(page);
  await expect(page.getByRole("alert")).toContainText("Source titles could not be loaded");
  await expect(page.getByRole("alert")).toContainText("line 2");
  await expect(page.locator(".session-list dl")).toContainText("1,200");
  await expect(page.locator(".session-list dl")).toContainText("$2.40");
});

test("failed session title saves report an error and retain the current title", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await openSession(page);
  await page.evaluate(() => { Storage.prototype.setItem = () => { throw new DOMException("Storage is full", "QuotaExceededError"); }; });
  await page.getByRole("button", { name: "Rename session session-abc123" }).click();
  await page.getByLabel("Session title", { exact: true }).fill("New title");
  await page.getByRole("button", { name: "Save title" }).click();
  await expect(page.getByRole("alert")).toContainText("Title could not be saved");
  await expect(page.locator(".session-title-text")).toHaveText("完善用量聚合");
  await expect(page.getByLabel("Session title", { exact: true })).toHaveValue("New title");
});

test("failed saved title reads report an error and can be retried", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await page.evaluate(() => {
    const read = Storage.prototype.getItem;
    Storage.prototype.getItem = function(key) {
      Storage.prototype.getItem = read;
      throw new DOMException(`Storage blocked for ${key}`, "SecurityError");
    };
  });
  await openSession(page);
  await expect(page.getByRole("alert")).toContainText("Saved title could not be read");
  await page.getByRole("button", { name: "Retry saved title" }).click();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Rename session session-abc123" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Rename session session-abc123" })).toBeFocused();
});

test("skips unsupported project scans and keeps the chosen period for activity", async ({ page }) => {
  await injectMixedSources(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const scan = bridge.projectDrilldown;
    bridge.projectDrilldown = async (source, range) => {
      window.__CCSTATS_TEST_CALLS__!.push(`projects:${source}:${range}`);
      if (source === "cursor") throw new Error("Source does not support project drilldown");
      return scan(source, range);
    };
  });

  const source = page.getByLabel("Usage source");
  await source.selectOption("claude");
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Projects & sessions" })).toBeVisible();
  await source.selectOption("cursor");
  const unavailable = page.getByRole("heading", { name: "Projects unavailable for Cursor" });
  await expect(unavailable).toBeVisible();
  await page.getByRole("button", { name: "This week" }).click();
  await expect(page.getByRole("button", { name: "Refresh ledger" })).toBeDisabled();
  await expect(unavailable).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Try again" })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Projects & sessions" })).toHaveCount(0);
  await page.getByRole("button", { name: "View activity" }).click();
  await expect(page.getByRole("heading", { name: "Turn and tool evidence" })).toBeVisible();
  await expect(source).toHaveValue("cursor");
  await expect(page.getByRole("button", { name: "This week" })).toHaveAttribute("aria-pressed", "true");

  await page.getByRole("button", { name: "Projects", exact: true }).click();
  await expect(unavailable).toBeVisible();
  await source.selectOption("claude");
  await expect(page.getByRole("heading", { name: "Projects & sessions" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Refresh ledger" })).toBeEnabled();
  expect(await page.evaluate(() => window.__CCSTATS_TEST_CALLS__!.filter((call) => call.startsWith("projects:"))))
    .toEqual(["projects:claude:today", "projects:claude:this_week"]);
});

test("keeps genuine project read failures retryable", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");
  await expect(page.getByTestId("overview-content")).toBeVisible();
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const scan = bridge.projectDrilldown;
    bridge.projectDrilldown = async () => {
      bridge.projectDrilldown = scan;
      throw new Error("Project read denied");
    };
  });
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("Project read denied");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("heading", { name: "Projects & sessions" })).toBeVisible();
});

test("requires a concrete source for project drilldown", async ({ page }) => {
  await injectBridge(page);
  await page.goto("/");

  await page.getByLabel("Usage source").selectOption("all");
  await page.getByRole("button", { name: "Projects" }).click();
  await expect(page.getByText("Choose a concrete source to inspect projects and sessions.")).toBeVisible();
});
