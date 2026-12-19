import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { ApprovalPanel } from "./approval-panel";

const gate = {
  approval_id: "appr_1",
  requested_at: new Date().toISOString(),
  expires_at: new Date(Date.now() + 3_600_000).toISOString(),
  scope: "sandbox:write_file",
  summary: "write_file a.py (8 bytes)",
  detail: "a.py\n\n<b>print(1)</b>",
};

test("shows the whole content to be allowed, as plain text", () => {
  const html = renderToStaticMarkup(<ApprovalPanel gate={gate} busy={false} onDecide={() => {}} onExpired={() => {}} />);
  expect(html).toContain("&lt;b&gt;print(1)&lt;/b&gt;");
  expect(html).not.toContain("<b>");
});
