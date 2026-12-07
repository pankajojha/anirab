import { defineConfig } from "vitest/config";

// Renderer tests (task 10.2) run against the TypeScript sources in jsdom.
export default defineConfig({
  test: {
    environment: "jsdom",
    include: ["test/**/*.test.ts"],
    passWithNoTests: true,
  },
});
