import { defineConfig } from "@playwright/test";
import { database } from "./e2e/env";

// The exported files served by the API, with PostgreSQL and the real worker, as in production.
// The database is written to: point DEVFLOW_E2E_DATABASE_URL at a throwaway one.
export default defineConfig({
  testDir: "./e2e",
  globalSetup: "./e2e/setup.ts",
  workers: 1,
  // The first task of a run also waits for the worker to start.
  expect: { timeout: 15_000 },
  use: { baseURL: "http://127.0.0.1:8765" },
  webServer: {
    command:
      "cargo run --quiet --locked --manifest-path ../backend/Cargo.toml -- migrate && " +
      "cargo run --quiet --locked --manifest-path ../backend/Cargo.toml",
    url: "http://127.0.0.1:8765/healthz",
    timeout: 600_000,
    reuseExistingServer: false,
    env: {
      DEVFLOW_DATABASE_URL: database,
      DEVFLOW_API_PORT: "8765",
      DEVFLOW_WEB_DIR: "out",
      // Each test has its own user, so one test can reach the limit without touching another.
      DEVFLOW_SUBMIT_LIMIT_PER_MINUTE: "5",
    },
  },
});
