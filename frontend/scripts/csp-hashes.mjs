// A static export cannot use nonces, so the API allows each inline script by its hash.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export function inlineScriptHashes(html) {
  return [...html.matchAll(/<script(?![^>]*\ssrc=)[^>]*>([\s\S]*?)<\/script>/g)]
    .filter(([, body]) => body !== "")
    .map(([, body]) => `sha256-${createHash("sha256").update(body).digest("base64")}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const out = process.argv[2];
  const lines = new Set();
  for (const file of readdirSync(out, { recursive: true })) {
    if (!file.endsWith(".html")) continue;
    const page = file.replaceAll("\\", "/");
    for (const hash of inlineScriptHashes(readFileSync(join(out, file), "utf8"))) lines.add(`${page} ${hash}`);
  }
  writeFileSync(join(out, "csp-hashes.txt"), [...lines].sort().join("\n") + "\n");
}
