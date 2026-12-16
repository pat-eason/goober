import { defineConfig } from "@playwright/test";

// The times only end a test that has failed. Nothing here measures speed.
export default defineConfig({
  testDir: "e2e",
  testMatch: "*.spec.ts",
  globalSetup: "./e2e/setup.ts",
  outputDir: "dist/e2e-results",
  snapshotPathTemplate: "{testDir}/{arg}{ext}",
  fullyParallel: true,
  // Each test has an app and an engine of its own, and CI has few processors.
  workers: process.env.CI ? 1 : 3,
  forbidOnly: !!process.env.CI,
  timeout: 180_000,
  expect: { timeout: 60_000 },
  reporter: "list",
});
