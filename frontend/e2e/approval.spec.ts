import { createUser, expect, signIn, test } from "./fixtures";

test.beforeEach(async ({ page }) => {
  await page.goto("/sign-in/");
  await signIn(page, createUser());
  await expect(page).toHaveURL(/8765\/$/);
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill("[approval] Publish the package");
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page.getByRole("heading", { name: "Decision needed" })).toBeVisible();
});

const header = (page: import("@playwright/test").Page) => page.getByTestId("task-header");

test("the gate shows its facts apart from the agent's words, and approving resumes the task", async ({ page }) => {
  const panel = page.getByRole("region", { name: "Decision needed" });
  for (const fact of ["Scope", "Expires", "Requested", "Gate", "appr_"]) await expect(panel).toContainText(fact);
  await expect(panel).toContainText("Written by the agent, not verified");
  await panel.getByRole("button", { name: "Approve" }).click();
  await expect(header(page)).toContainText("Completed");
  await expect(page.getByText(/^Approved by you at /)).toBeVisible();
});

test("rejecting fails the task, and retrying makes a new linked one", async ({ page }) => {
  const first = page.url();
  await page.getByLabel("Reason (optional)").fill("Not today");
  await page.getByRole("button", { name: "Reject" }).click();
  await expect(header(page)).toContainText("Failed");
  await expect(page.getByText("Failed: Approval was rejected")).toBeVisible();
  await page.getByRole("button", { name: "Retry as new task" }).click();
  await expect(page).not.toHaveURL(first);
  await expect(page.getByText("Retry of")).toBeVisible();
});

test("a gate decided elsewhere is not decided twice", async ({ page, context }) => {
  const other = await context.newPage();
  await other.goto(page.url());
  // Keep this tab stale until it sends its own decision: hold back the stream, and answer its
  // refetches (a dropped stream reads the task again) with the task as it is now.
  const task = `/api/v1/tasks/${new URL(page.url()).searchParams.get("id")}`;
  const before = await (await page.request.get(task)).text();
  let stale = true;
  page.on("request", (request) => {
    if (request.method() === "POST") stale = false;
  });
  await page.route("**/events*", (route) => route.abort());
  await page.route(`**${task}`, (route) =>
    stale ? route.fulfill({ contentType: "application/json", body: before }) : route.continue(),
  );
  await page.reload();
  await expect(page.getByRole("button", { name: "Approve" })).toBeVisible();
  await other.getByRole("button", { name: "Reject" }).click();
  await expect(header(other)).toContainText("Failed");
  await page.getByRole("button", { name: "Approve" }).click();
  await expect(header(page)).toContainText("Failed");
});

test("cancelling a task with an open gate leaves focus on the page, not nowhere", async ({ page }) => {
  await page.getByRole("button", { name: "Cancel task" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel task" }).click();
  await expect(header(page)).toContainText("Cancelled");
  await expect(page.locator("main h1")).toBeFocused();
});

test("losing the network says Offline at once, and it comes back", async ({ page, context }) => {
  await expect(header(page)).toContainText("Live");
  await context.setOffline(true);
  await expect(header(page).getByRole("alert")).toContainText("Offline. Showing the state from");
  await context.setOffline(false);
  await expect(header(page)).toContainText("Live");
});
