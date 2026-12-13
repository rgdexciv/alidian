import { defineConfig } from "@playwright/test";

// The tests drive a real browser with WebGL2. Edge ships with Windows, so no
// browser download is needed there; set PW_CHANNEL=chrome (or chromium) elsewhere.
// Headless Edge draws with a software renderer: fine for correctness, useless
// for timing. Frame-time checks live in tests/gpu-bench.mjs, which runs headed.
export default defineConfig({
  testDir: "./tests",
  testMatch: /.*\.spec\.ts/,
  timeout: 120_000,
  expect: { timeout: 15_000 },
  workers: 1,
  reporter: [["list"]],
  use: {
    baseURL: "http://localhost:5190",
    channel: process.env.PW_CHANNEL ?? "msedge",
    viewport: { width: 1440, height: 900 },
    trace: "retain-on-failure",
    launchOptions: { args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] },
  },
  webServer: {
    command: "npm run dev",
    url: "http://localhost:5190",
    reuseExistingServer: true,
    timeout: 180_000,
  },
});
