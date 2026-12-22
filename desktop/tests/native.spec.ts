import { expect, test } from "@playwright/test";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const WEB_ELEMENT_ID = "element-6066-11e4-a52e-4f735466cecf";

type WebDriverElement = { [WEB_ELEMENT_ID]: string };

async function webdriverRequest<T>(port: number, path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`http://127.0.0.1:${port}${path}`, {
    ...init,
    headers: { "content-type": "application/json", ...init?.headers },
  });
  const payload = (await response.json()) as { value: T | { error?: string; message?: string } };
  if (!response.ok || (typeof payload.value === "object" && payload.value !== null && "error" in payload.value)) {
    throw new Error(`WebDriver ${init?.method ?? "GET"} ${path} failed: ${JSON.stringify(payload.value)}`);
  }
  return payload.value as T;
}

async function startWebdriverSession(port: number): Promise<string> {
  const deadline = Date.now() + 120_000;
  let lastError: unknown;
  while (Date.now() < deadline) {
    try {
      const value = await webdriverRequest<{ sessionId: string }>(port, "/session", {
        method: "POST",
        body: JSON.stringify({ capabilities: { alwaysMatch: { browserName: "tauri" } } }),
      });
      return value.sessionId;
    } catch (error) {
      lastError = error;
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
  }
  throw new Error(`embedded WebDriver did not become ready: ${String(lastError)}`);
}

async function findElement(port: number, sessionId: string, selector: string): Promise<string> {
  const element = await webdriverRequest<WebDriverElement>(port, `/session/${sessionId}/element`, {
    method: "POST",
    body: JSON.stringify({ using: "css selector", value: selector }),
  });
  return element[WEB_ELEMENT_ID];
}

async function waitForElement(
  port: number,
  sessionId: string,
  selector: string,
  timeout = 120_000,
): Promise<string> {
  const deadline = Date.now() + timeout;
  let lastError: unknown;
  while (Date.now() < deadline) {
    try {
      return await findElement(port, sessionId, selector);
    } catch (error) {
      lastError = error;
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
  }
  throw new Error(`element ${selector} did not appear: ${String(lastError)}`);
}

async function reserveAvailablePort(): Promise<number> {
  const server = createServer();
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const address = server.address();
  if (!address || typeof address === "string") {
    server.close();
    throw new Error("failed to reserve a TCP port for the embedded WebDriver");
  }
  await new Promise<void>((resolve, reject) => {
    server.close((error) => (error ? reject(error) : resolve()));
  });
  return address.port;
}

test("native Tauri app crosses IPC into the real Rust SDK", async () => {
  test.setTimeout(180_000);
  const port = await reserveAvailablePort();
  const isolatedHome = await mkdtemp(join(tmpdir(), "ccstats-native-e2e-"));
  const configDir = join(isolatedHome, ".config", "ccstats");
  await mkdir(configDir, { recursive: true });
  await writeFile(join(configDir, "config.toml"), "offline = true\n", "utf8");
  const binary = fileURLToPath(
    new URL(`../src-tauri/target/debug/ccstats-desktop${process.platform === "win32" ? ".exe" : ""}`, import.meta.url),
  );
  const nativeProcess = spawn(binary, [], {
    cwd: isolatedHome,
    env: {
      SystemRoot: process.env.SystemRoot,
      WINDIR: process.env.WINDIR,
      TEMP: isolatedHome,
      TMP: isolatedHome,
      HOME: isolatedHome,
      XDG_CONFIG_HOME: join(isolatedHome, ".config"),
      XDG_DATA_HOME: join(isolatedHome, ".local", "share"),
      XDG_CACHE_HOME: join(isolatedHome, ".cache"),
      LANG: process.env.LANG,
      LC_ALL: process.env.LC_ALL,
      PATH: process.env.PATH,
      TMPDIR: process.env.TMPDIR,
      TAURI_WEBDRIVER_PORT: String(port),
    },
    stdio: ["ignore", "ignore", "pipe"],
  });
  let nativeStderr = "";
  nativeProcess.stderr.on("data", (chunk: Buffer) => {
    nativeStderr = `${nativeStderr}${chunk.toString()}`.slice(-4_000);
  });
  let sessionId: string | null = null;

  try {
    sessionId = await startWebdriverSession(port);
    await expect
      .poll(() => webdriverRequest<string>(port, `/session/${sessionId}/title`), {
        timeout: 120_000,
      })
      .toBe("ccstats · Local ledger");
    const heading = await waitForElement(port, sessionId, "h1");
    expect(["Source diagnostics", "Usage overview"]).toContain(
      await webdriverRequest<string>(port, `/session/${sessionId}/element/${heading}/text`),
    );

    const sourceSelect = await waitForElement(port, sessionId, "#source-select:enabled");
    await expect
      .poll(
        async () =>
          (
            await webdriverRequest<WebDriverElement[]>(
              port,
              `/session/${sessionId}/element/${sourceSelect}/elements`,
              {
                method: "POST",
                body: JSON.stringify({ using: "css selector", value: "option" }),
              },
            )
          ).length,
        { timeout: 120_000, message: "all Rust-registered sources did not cross the Tauri IPC boundary" },
      )
      .toBe(30);

    await webdriverRequest<null>(port, `/session/${sessionId}/execute/sync`, {
      method: "POST",
      body: JSON.stringify({
        script:
          "const select = arguments[0]; select.value = 'dsh'; select.dispatchEvent(new Event('change', { bubbles: true }));",
        args: [{ [WEB_ELEMENT_ID]: sourceSelect }],
      }),
    });
    await expect
      .poll(
        () =>
          webdriverRequest<string>(
            port,
            `/session/${sessionId}/element/${sourceSelect}/property/value`,
          ),
        { timeout: 120_000 },
      )
      .toBe("dsh");
    const overviewButton = await waitForElement(port, sessionId, "button[aria-label='Overview']:enabled");
    await webdriverRequest<null>(
      port,
      `/session/${sessionId}/element/${overviewButton}/click`,
      { method: "POST", body: "{}" },
    );
    const reportSource = await waitForElement(port, sessionId, ".report-meta strong");
    expect(
      await webdriverRequest<string>(
        port,
        `/session/${sessionId}/element/${reportSource}/text`,
      ),
      `DSH overview did not load through the native command: ${nativeStderr}`,
    ).toBe("DeepSeek Harness");

    const trustButton = await waitForElement(port, sessionId, "button[aria-label='Cost evidence']:enabled");
    await webdriverRequest<null>(
      port,
      `/session/${sessionId}/element/${trustButton}/click`,
      { method: "POST", body: "{}" },
    );
    const trustTitle = await waitForElement(port, sessionId, "#trust-title");
    expect(
      await webdriverRequest<string>(
        port,
        `/session/${sessionId}/element/${trustTitle}/text`,
      ),
      `cost provenance did not cross IPC: ${nativeStderr}`,
    ).toBe("Cost evidence");

    const activityButton = await waitForElement(port, sessionId, "button[aria-label='Turns & tools']:enabled");
    await webdriverRequest<null>(
      port,
      `/session/${sessionId}/element/${activityButton}/click`,
      { method: "POST", body: "{}" },
    );
    const activityTitle = await waitForElement(port, sessionId, "#activity-title");
    expect(
      await webdriverRequest<string>(
        port,
        `/session/${sessionId}/element/${activityTitle}/text`,
      ),
      `turn and tool command did not cross IPC: ${nativeStderr}`,
    ).toBe("Turn and tool evidence");
    const activityTurnCount = await waitForElement(port, sessionId, "[data-testid='activity-turn-count']");
    expect(
      await webdriverRequest<string>(
        port,
        `/session/${sessionId}/element/${activityTurnCount}/text`,
      ),
    ).toBe("0");

    const machinesButton = await waitForElement(port, sessionId, "button[aria-label='Machines']:enabled");
    await webdriverRequest<null>(
      port,
      `/session/${sessionId}/element/${machinesButton}/click`,
      { method: "POST", body: "{}" },
    );
    const machineTitle = await waitForElement(port, sessionId, "#machines-title");
    expect(
      await webdriverRequest<string>(
        port,
        `/session/${sessionId}/element/${machineTitle}/text`,
      ),
      `machine SQLite command did not cross IPC: ${nativeStderr}`,
    ).toBe("Machine rollup");
    expect(await findElement(port, sessionId, ".empty-state")).toBeTruthy();
  } finally {
    if (sessionId) {
      await webdriverRequest<null>(port, `/session/${sessionId}`, { method: "DELETE" }).catch(
        (error: unknown) => {
          nativeStderr = `${nativeStderr}\nWebDriver cleanup failed: ${String(error)}`;
        },
      );
    }
    if (nativeProcess.exitCode === null) {
      const exitPromise = once(nativeProcess, "exit");
      nativeProcess.kill("SIGTERM");
      const exited = await Promise.race([
        exitPromise.then(() => true),
        new Promise<false>((resolve) => setTimeout(() => resolve(false), 5_000)),
      ]);
      if (!exited) {
        nativeProcess.kill("SIGKILL");
        await exitPromise;
      }
      await rm(isolatedHome, { recursive: true, force: true });
      if (!exited) throw new Error("native app required SIGKILL during cleanup");
    } else {
      await rm(isolatedHome, { recursive: true, force: true });
    }
  }
});
