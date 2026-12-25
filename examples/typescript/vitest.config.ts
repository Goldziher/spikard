import { defineConfig } from "vitest/config";

const START_MS = 30_000;

export default defineConfig({
  test: {
    include: ["*/app.test.ts"],
    testTimeout: 2 * START_MS,
    hookTimeout: START_MS,
  },
});
