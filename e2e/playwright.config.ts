import { defineConfig, devices } from "@playwright/test";

// Serves the SSG output from crates/site/dist. Tests are written in tasks 16.1-16.2.
export default defineConfig({
  testDir: "./tests",
  use: { baseURL: process.env.BASE_URL ?? "http://localhost:4173" },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
    { name: "mobile", use: { ...devices["Pixel 7"] } },
  ],
  webServer: process.env.BASE_URL
    ? undefined
    : {
        command: "npx --yes http-server ../crates/site/dist -p 4173 -s",
        port: 4173,
        reuseExistingServer: true,
      },
});
