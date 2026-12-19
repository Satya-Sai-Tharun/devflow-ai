import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { ConnectionNote } from "../app/task/connection";

test("offline is announced at once, reconnecting not at all", () => {
  const note = (state: "offline" | "reconnecting") => renderToStaticMarkup(<ConnectionNote state={state} onReconnect={() => {}} />);
  expect(note("offline")).toContain('role="alert"');
  expect(note("reconnecting")).not.toContain("role=");
});
