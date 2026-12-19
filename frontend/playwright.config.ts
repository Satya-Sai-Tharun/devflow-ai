import { defineConfig } from "@playwright/test";

// Runs against the exported files served by the API, as in production. No database is needed.
export default defineConfig({
  testDir: "./e2e",
  use: { baseURL: "http://127.0.0.1:8765" },
  webServer: {
    command: "cargo run --quiet --locked --manifest-path ../backend/Cargo.toml",
    url: "http://127.0.0.1:8765/healthz",
    timeout: 600_000,
    reuseExistingServer: false,
    env: {
      DEVFLOW_DATABASE_URL: "postgres://unused:unused@127.0.0.1:1/unused",
      DEVFLOW_API_PORT: "8765",
      DEVFLOW_WEB_DIR: "out",
    },
  },
});
