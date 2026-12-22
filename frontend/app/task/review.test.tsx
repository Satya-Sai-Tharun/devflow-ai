// Reviewing what a task changed (docs/milestones/M5-desktop.md, task 5.6).
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { DiffView, MORE } from "../../components/diff-view";
import { useShell } from "../../lib/engine";
import type { ChangeSet, CheckRun } from "../../lib/engine-types";
import { changesTests, parseDiff } from "../../lib/diff";
import { fakeShell } from "../../lib/fake-shell";
import { ActionBar, askForMore, discardQuestion, needsWarning, refusal } from "./action-bar";
import { empty, next } from "./activity";
import { ChangesView, diffVersion, followUpOf } from "./changes";
import { Checks } from "./checks";

const diff = (header: string, body = "") => `diff --git a/a.txt b/a.txt\n${header}${body}`;
const edit = diff("--- a/a.txt\n+++ b/a.txt\n", "@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n");
const view = (text: string, truncated = false) => renderToStaticMarkup(<DiffView file={{ path: "a.txt", text, truncated }} />);

it("added_removed_renamed_and_binary_files_are_clear", () => {
  expect(view(diff("new file mode 100644\n--- /dev/null\n+++ b/a.txt\n", "@@ -0,0 +1 @@\n+x\n"))).toContain("Added");
  expect(view(diff("deleted file mode 100644\n--- a/a.txt\n+++ /dev/null\n", "@@ -1 +0,0 @@\n-x\n"))).toContain("Removed");
  expect(view(diff("similarity index 100%\nrename from old.txt\nrename to a.txt\n"))).toContain("Renamed from old.txt");
  expect(view(diff("Binary files a/a.txt and b/a.txt differ\n"))).toContain("binary file");
  // Told apart without colour: a sign on each line, and both line numbers.
  expect(parseDiff(edit).lines.slice(1)).toEqual([
    { sign: " ", old: 1, new: 1, text: "one" },
    { sign: "-", old: 2, new: null, text: "two" },
    { sign: "+", old: null, new: 2, text: "2" },
    { sign: " ", old: 3, new: 3, text: "three" },
  ]);
  expect(view(edit)).toContain(">+</span>");
  // A removed line that looks like a header is still a line.
  expect(parseDiff(diff("--- a/a\n+++ b/a\n", "@@ -1 +1 @@\n--- old comment\n+++ new\n")).lines[1].text).toBe("-- old comment");
});

it("large_files_and_long_lines_do_not_freeze_the_window", () => {
  const many = diff("--- a/a.txt\n+++ b/a.txt\n", `@@ -0,0 +1,100000 @@\n${"+y\n".repeat(100_000)}`);
  const html = view(many);
  expect(html.match(/>\+<\/span>/g)!.length).toBeLessThanOrEqual(MORE);
  expect(html).toContain("Show more");
  const long = view(diff("--- a/a.txt\n+++ b/a.txt\n", `@@ -0,0 +1 @@\n+${"z".repeat(1_000_000)}\n`));
  expect(long.length).toBeLessThan(20_000);
  expect(long).toContain("more characters");
  expect(view(edit, true)).toContain("too large to show all of it");
});

it("changed_tests_are_marked", () => {
  for (const path of ["tests/a.rs", "src/a.test.ts", "pkg/a_test.go", "test_a.py", "package.json", ".github/workflows/ci.yml", "vitest.config.ts"])
    expect(changesTests(path), path).toBe(true);
  for (const path of ["src/a.ts", "README.md", "src/latest.rs"]) expect(changesTests(path), path).toBe(false);
  const html = renderToStaticMarkup(<ChangesView files={["src/a.ts", "tests/a.rs"]} open="src/a.ts" file={undefined} onOpen={() => {}} />);
  expect(html.match(/Test changed/g)).toHaveLength(1);
});

const change = { status: "open", files_changed: 4, insertions: 1, deletions: 1 } as ChangeSet;
const bar = (over: Partial<ChangeSet>, warn = false, problem: { code: string; message: string } | null = null) =>
  renderToStaticMarkup(
    <ActionBar change={{ ...change, ...over }} project="my-app" branch="devflow/1" warn={warn} busy={false} problem={problem} onApply={() => {}} onKeep={() => {}} onDiscard={() => {}} />,
  );

it("apply_after_failed_checks_warns", () => {
  expect(needsWarning({ terminal_reason: "verification_failed" }, [])).toBe(true);
  expect(needsWarning({ terminal_reason: "completed_partial" }, [{ round: 1, status: "failed" }, { round: 2, status: "passed" }] as CheckRun[])).toBe(false);
  expect(needsWarning({ terminal_reason: null }, [{ round: 1, status: "timed_out" }] as CheckRun[])).toBe(true);
  expect(bar({}, true)).toContain("The checks did not pass.");
  expect(bar({})).not.toContain("The checks did not pass.");
});

it("a_refused_apply_names_the_files_and_offers_the_branch", () => {
  const html = bar({}, false, { code: "apply_dirty", message: "These files have your own changes: a.txt, b.txt" });
  expect(html).toContain("a.txt, b.txt");
  expect(html).toContain(">Keep as branch</button>");
  expect(refusal("apply_dirty")).toContain("Keep as branch");
  expect(refusal("internal")).toBe("");
});

it("discard_asks_and_names_what_is_lost", () => {
  expect(discardQuestion(4)).toBe("4 changed files will be deleted. This cannot be undone.");
  expect(discardQuestion(1)).toBe("1 changed file will be deleted. This cannot be undone.");
  // What was decided offers no second decision.
  expect(bar({ status: "applied" })).toContain("Applied to my-app. The edits are uncommitted.");
  expect(bar({ status: "branch_kept" })).toContain("devflow/1");
  for (const status of ["applied", "branch_kept", "discarded"] as const) expect(bar({ status })).not.toContain("Discard…");
});

it("ask_for_more_opens_the_new_task", async () => {
  const { shell, asked } = fakeShell({ follow_up: () => ({ id: "next" }) });
  useShell(shell);
  expect(await askForMore("t", "And the docs")).toBe("/task/?id=next");
  expect(asked).toEqual([["follow_up", { task_id: "t", prompt: "And the docs" }]]);
});

it("each_round_of_checks_is_shown_with_its_output", () => {
  const run = (round: number, status: string) => ({ id: `${round}`, round, name: "test", command: "npm test", status, exit_code: 1, output: "<b>boom</b>" });
  const html = renderToStaticMarkup(<Checks checks={[run(1, "failed"), run(2, "passed")]} />);
  expect(html).toContain("Round 2");
  expect(html).toContain("&lt;b&gt;boom");
});

it("the_diff_updates_while_the_agent_works", () => {
  const started = next(empty, { seq: 1, at: 1, actor: "agent", kind: "tool_started", data: { tool: "edit_file", description: "edit_file a.txt" } });
  const done = next(started, { seq: 2, at: 2, actor: "agent", kind: "tool_finished", data: { tool: "edit_file", description: "edit_file a.txt", status: "succeeded", duration_ms: 1 } });
  // A finished tool call may have changed files: the diff is read again.
  expect(diffVersion(done, undefined)).not.toBe(diffVersion(started, undefined));
  expect(diffVersion(done, "applied")).not.toBe(diffVersion(done, "open"));
});

it("the_old_task_points_to_its_follow_up", () => {
  const tasks = [{ id: "old", parent_id: null }, { id: "next", parent_id: "old" }];
  expect(followUpOf(tasks, "old")).toBe("next");
  expect(followUpOf(tasks, "next")).toBeUndefined();
});
