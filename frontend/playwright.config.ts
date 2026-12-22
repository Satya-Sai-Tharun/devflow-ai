import { defineConfig } from "@playwright/test";

// The exported window with a fake engine in the page. The engine itself is tested in Rust.
export default defineConfig({
  testDir: "./e2e",
  use: { baseURL: "http://127.0.0.1:8765" },
  webServer: {
    command: "npm run build && node e2e/serve.mjs",
    url: "http://127.0.0.1:8765",
    timeout: 300_000,
    reuseExistingServer: false,
  },
});
