import type { Page } from "@playwright/test";
import { injectBridge } from "./overview-bridge";

export async function injectMixedSources(page: Page) {
  await injectBridge(page);
  await page.addInitScript(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const listSources = bridge.listSources;
    bridge.listSources = async () => [...await listSources(), {
      source: "cursor", name: "cursor", display_name: "Cursor", aliases: [],
      has_projects: false, has_reasoning_tokens: false, has_cache_creation: false, has_cache_read: false,
    }];
    const diagnostics = bridge.sourceDiagnostics;
    bridge.sourceDiagnostics = async () => [
      ...(await diagnostics()).map((row) => ({ ...row, status: row.name === "codex" ? "detected" as const : "missing" as const })),
      { source: "cursor", name: "cursor", display_name: "Cursor", status: "configured", files: 0, detail: "Credentials configured", setup: "ccstats login cursor" },
    ];
    const overviews = bridge.usageOverviews;
    bridge.usageOverviews = async (names) => {
      window.__CCSTATS_TEST_CALLS__!.push("usageOverviews");
      return overviews(names);
    };
    const save = bridge.saveMachineSnapshot;
    bridge.saveMachineSnapshot = async (name, snapshots) => {
      window.__CCSTATS_TEST_CALLS__!.push("saveMachineSnapshot");
      return save(name, snapshots);
    };
  });
}

export async function corruptCursorCredentials(page: Page) {
  await page.evaluate(() => {
    const bridge = window.__CCSTATS_TEST_BRIDGE__!;
    const diagnostics = bridge.sourceDiagnostics;
    bridge.sourceDiagnostics = async () => (await diagnostics()).map((row) => row.name === "cursor"
      ? { ...row, status: "error", detail: "Failed to parse credentials file: invalid TOML" }
      : row);
    window.__CCSTATS_TEST_CALLS__!.length = 0;
  });
}

export const cursorCredentialError = "Cursor: Failed to parse credentials file: invalid TOML";
