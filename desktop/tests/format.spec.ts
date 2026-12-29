import { expect, test } from "@playwright/test";
import { formatCost } from "../src/format";

test("preserves monetary units smaller than a hundredth", () => {
  expect(formatCost(0.004, "KWD")).toMatch(/0\.004$/);
  expect(formatCost(2.3456, "BHD")).toMatch(/2\.346$/);
  expect(formatCost(0.0001, "CLF")).toMatch(/0\.0001$/);
});

test("retains two-place reporting and unavailable states", () => {
  expect(formatCost(1, "USD")).toBe("$1.00");
  expect(formatCost(1.236, "USD")).toBe("$1.24");
  expect(formatCost(0.12, "JPY")).toMatch(/0\.12$/);
  expect(formatCost(null, "KWD")).toBe("Unknown");
  expect(formatCost(1, "?")).toBe("Invalid currency");
});
