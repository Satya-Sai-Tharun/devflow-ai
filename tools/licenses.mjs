// Lists what DevFlow is built from, and fails on a licence that does not go with
// Apache-2.0. `node tools/licenses.mjs` writes THIRD_PARTY_LICENSES; with
// `--check` it only compares.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const FITS = new Set([
  "MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib",
  "0BSD", "Unlicense", "CC0-1.0", "BSL-1.0", "Unicode-3.0", "CDLA-Permissive-2.0",
  // Copyleft of its own files only, which are used as they are.
  "MPL-2.0",
  // A font and a data set, with their notices.
  "OFL-1.1", "CC-BY-4.0",
]);

/** Parts of the build that are not in any file DevFlow hands out. */
const NOT_SHIPPED = [/^sharp$/, /^@img\//];

/** Whether an SPDX expression can be met with the licences above. */
export function allowed(expression) {
  const words = (expression ?? "").replaceAll("/", " OR ").match(/\(|\)|[^\s()]+/g) ?? [];
  let at = 0;
  const one = () => {
    if (words[at] === "(") {
      at += 1;
      const inner = either();
      if (words[at++] !== ")") throw new Error("unclosed");
      return inner;
    }
    let name = words[at++];
    if (name === undefined || ["AND", "OR", ")"].includes(name)) throw new Error("no name");
    if (words[at] === "WITH") {
      name += ` WITH ${words[at + 1]}`;
      at += 2;
    }
    return FITS.has(name);
  };
  const both = () => {
    let fits = one();
    while (words[at] === "AND") {
      at += 1;
      fits = one() && fits;
    }
    return fits;
  };
  const either = () => {
    let fits = both();
    while (words[at] === "OR") {
      at += 1;
      fits = both() || fits;
    }
    return fits;
  };
  try {
    const fits = either();
    return at === words.length && fits;
  } catch {
    return false;
  }
}

function crates(root) {
  const text = execFileSync("cargo", ["metadata", "--format-version", "1", "--locked"], {
    cwd: root,
    maxBuffer: 64 * 1024 * 1024,
    stdio: ["ignore", "pipe", "ignore"],
  });
  // Without `source` it is one of ours.
  return JSON.parse(text).packages.filter((p) => p.source).map((p) => ["Rust", p.name, p.version, p.license]);
}

function packages(root) {
  const lock = JSON.parse(readFileSync(join(root, "frontend/package-lock.json"), "utf8"));
  return Object.entries(lock.packages)
    .filter(([path, p]) => path && !p.dev)
    .map(([path, p]) => ["npm", path.split("node_modules/").pop(), p.version, p.license])
    .filter(([, name]) => !NOT_SHIPPED.some((pattern) => pattern.test(name)));
}

function main() {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const all = [...crates(root), ...packages(root)];
  const refused = all.filter(([, , , license]) => !allowed(license));
  if (refused.length) {
    for (const [kind, name, version, license] of refused) console.error(`not allowed: ${kind} ${name} ${version}: ${license}`);
    process.exit(1);
  }
  const lines = [...new Set(all.map(([kind, name, version, license]) => `${kind}\t${name}\t${version}\t${license}`))].sort();
  const list =
    "What DevFlow is built from, and under which licence each part is offered.\n" +
    "Made by `node tools/licenses.mjs`; do not edit. Kind, name, version, licence.\n\n" +
    `${lines.join("\n")}\n`;
  const file = join(root, "THIRD_PARTY_LICENSES");
  if (!process.argv.includes("--check")) {
    writeFileSync(file, list);
  } else if (readFileSync(file, "utf8").replaceAll("\r\n", "\n") !== list) {
    console.error("THIRD_PARTY_LICENSES is out of date. Run: node tools/licenses.mjs");
    process.exit(1);
  }
  console.log(`${lines.length} parts, all allowed.`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) main();
