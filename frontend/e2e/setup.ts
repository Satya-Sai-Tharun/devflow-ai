import { spawn, spawnSync } from "node:child_process";
import { database } from "./env";

/** Runs the Python worker for the whole run, so tasks really move. */
export default function setup() {
  const windows = process.platform === "win32";
  const worker = spawn("uv", ["run", "--locked", "python", "-m", "devflow_agent.worker"], {
    cwd: "../agent",
    env: { ...process.env, DEVFLOW_DATABASE_URL: database },
    stdio: ["ignore", "ignore", "inherit"],
    detached: !windows,
  });
  return () => {
    // `uv run` starts the interpreter as a child, so the whole tree has to go.
    if (windows) spawnSync("taskkill", ["/pid", String(worker.pid), "/t", "/f"]);
    else {
      try {
        process.kill(-worker.pid!, "SIGTERM");
      } catch {
        // The worker had already stopped.
      }
    }
  };
}
