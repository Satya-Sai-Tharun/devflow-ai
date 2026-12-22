import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { problems } from "./check-release.mjs";

const files = (over = {}) => ({
  "Cargo.toml": '[workspace.package]\nversion = "1.2.3"\n',
  "frontend/src-tauri/Cargo.toml": '[package]\nversion = "1.2.3"\n',
  "frontend/src-tauri/tauri.conf.json": '{"version":"1.2.3"}',
  "frontend/package.json": '{"version":"1.2.3"}',
  ...over,
});
const clean = 'devflow-engine feature "default"';

test("the same version everywhere and no scripted model is ready", () => {
  assert.deepEqual(problems("v1.2.3", files(), clean), []);
});

test("a file with another version than the tag stops the release", () => {
  for (const [name, text] of Object.entries(files())) {
    const found = problems("v1.2.3", files({ [name]: text.replace("1.2.3", "1.2.4") }), clean);
    assert.equal(found.length, 1, name);
    assert.match(found[0], /1\.2\.4/);
  }
});

test("the scripted model in the programs stops the release", () => {
  const tree = `${clean}\ndevflow-engine feature "fake-provider"`;
  assert.match(problems("v1.2.3", files(), tree)[0], /fake-provider/);
});

test("the repository is ready for its own version", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  execFileSync(process.execPath, ["tools/check-release.mjs"], { cwd: root, stdio: "pipe" });
});

// The installer's PATH step, against a key of its own, never the real PATH.
test("the Windows PATH step adds and removes one folder and keeps the rest", { skip: process.platform !== "win32" }, () => {
  const key = `Software\\DevFlowPathTest${process.pid}`;
  const script = fileURLToPath(new URL("../frontend/src-tauri/windows/path.ps1", import.meta.url));
  const powershell = (...args) => execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", ...args], { encoding: "utf8" }).trim();
  const read = () =>
    powershell("-Command", `$k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('${key}'); "$($k.GetValueKind('Path'))|$($k.GetValue('Path','','DoNotExpandEnvironmentNames'))"`);
  const long = Array.from({ length: 60 }, (_, i) => `C:\\some\\long\\folder\\number${i}`).join(";");
  const before = `%USERPROFILE%\\bin;${long}`;
  powershell("-Command", `$k=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('${key}'); $k.SetValue('Path','${before}','ExpandString')`);
  try {
    const run = (...more) => powershell("-File", script, "-Dir", "C:\\Apps\\DevFlow AI", "-Key", key, ...more);
    run();
    run();
    assert.equal(read(), `ExpandString|${before};C:\\Apps\\DevFlow AI`);
    run("-Remove");
    assert.equal(read(), `ExpandString|${before}`);
  } finally {
    powershell("-Command", `[Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree('${key}')`);
  }
});
