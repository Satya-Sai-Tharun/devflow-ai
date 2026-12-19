// The API serves these `.gz` files as they are, so it compresses nothing while running.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

const out = process.argv[2];
for (const file of readdirSync(out, { recursive: true })) {
  if (!/\.(html|js|css|txt|svg)$/.test(file) || file === "csp-hashes.txt") continue;
  const path = join(out, file);
  writeFileSync(`${path}.gz`, gzipSync(readFileSync(path), { level: 9 }));
}
