// Stops a release whose tag and files disagree about the version, or whose
// programs would hold the scripted model the tests use.
//   node tools/check-release.mjs [vX.Y.Z]
// Without a tag, the files are compared with the workspace's version.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";

const FILES = ["Cargo.toml", "frontend/src-tauri/Cargo.toml", "frontend/src-tauri/tauri.conf.json", "frontend/package.json"];

const versionOf = (name, text) =>
  name.endsWith(".json") ? JSON.parse(text).version : text.match(/^version\s*=\s*"([^"]+)"/m)?.[1];

export function problems(tag, files, features) {
  const wanted = tag.replace(/^v/, "");
  const found = Object.entries(files)
    .filter(([name, text]) => versionOf(name, text) !== wanted)
    .map(([name, text]) => `${name} says version ${versionOf(name, text)}, the tag says ${wanted}.`);
  if (features.includes('feature "fake-provider"')) found.push("The programs would be built with fake-provider.");
  return found;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const files = Object.fromEntries(FILES.map((name) => [name, readFileSync(root + name, "utf8")]));
  const tag = process.argv[2] ?? `v${versionOf("Cargo.toml", files["Cargo.toml"])}`;
  // What the released programs are built with: no development dependencies.
  const features = execFileSync(
    "cargo",
    ["tree", "--locked", "--target", "all", "-e", "normal,features", "-p", "devflow-cli", "-p", "devflow-desktop"],
    { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
  );
  const found = problems(tag, files, features);
  for (const problem of found) console.error(problem);
  if (found.length) process.exit(1);
  console.log(`Ready to build ${tag}.`);
}
