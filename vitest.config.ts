import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";

// Written by `npm run vendor`, which the tests need.
const folders = readFileSync(new URL("public/vendor/folders.json", import.meta.url), "utf8");

export default defineConfig({
  define: { __VENDOR_FOLDERS__: folders },
  resolve: {
    alias: { "~": new URL("./src", import.meta.url).pathname },
  },
  test: {
    include: ["tests/unit/**/*.test.ts"],
    setupFiles: ["tests/unit/setup.ts"],
    environment: "node",
    testTimeout: 30_000,
  },
});
