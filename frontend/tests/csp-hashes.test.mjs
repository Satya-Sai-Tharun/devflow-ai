import { expect, test } from "vitest";
import { inlineScriptHashes } from "../scripts/csp-hashes.mjs";

test("hashes inline scripts only", () => {
  const html = '<script src="/a.js"></script><script>alert(1)</script><script></script>';
  expect(inlineScriptHashes(html)).toEqual(["sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI="]);
});
