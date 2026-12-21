import { createUser, expect, signIn, test } from "./fixtures";

test.beforeEach(async ({ page }) => {
  await page.goto("/sign-in/");
  await signIn(page, createUser());
  await expect(page).toHaveURL(/8765\/$/);
});

async function start(page: import("@playwright/test").Page, prompt: string) {
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill(prompt);
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page).toHaveURL(/\/task\/\?id=/);
}

const header = (page: import("@playwright/test").Page) => page.getByTestId("task-header");

test("a task moves to completed on screen and shows its result and history", async ({ page }) => {
  await start(page, "Summarise the changelog\u202E now");
  await expect(header(page)).toContainText("Completed");
  await expect(header(page)).toContainText("Completed, not checked");
  await expect(page.getByText("Written by the agent, not verified")).toBeVisible();
  await expect(page.getByTestId("prompt")).toHaveText("Summarise the changelog now");
  await page.getByText("Timeline").click();
  await expect(page.getByRole("list", { name: "Timeline" }).getByRole("listitem")).toContainText(["Queued", "Running", "Completed"]);
  await expect(page.getByRole("button", { name: "Cancel task" })).toHaveCount(0);
});

test("a waiting task can be cancelled, after asking", async ({ page }) => {
  await start(page, "[approval] Rewrite the history");
  await expect(header(page)).toContainText("Needs approval");
  await page.getByRole("button", { name: "Cancel task" }).click();
  const dialog = page.getByRole("dialog", { name: "Cancel this task?" });
  await dialog.getByRole("button", { name: "Keep running" }).click();
  await expect(header(page)).toContainText("Needs approval");
  await page.getByRole("button", { name: "Cancel task" }).click();
  await dialog.getByRole("button", { name: "Cancel task" }).click();
  await expect(header(page)).toContainText("Cancelled");
});

test("a task that does not exist says so", async ({ page }) => {
  await page.goto("/task/?id=task_00000000000000000000000000000000");
  await expect(page.getByText("Task not found.")).toBeVisible();
  await page.goto("/task/?id=../../session");
  await expect(page.getByText("Task not found.")).toBeVisible();
});

test("a check is submitted with the task and shown with it", async ({ page }) => {
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill("Say anything");
  await page.getByLabel("Check (optional)").fill("assert answer");
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page).toHaveURL(/\/task\/\?id=/);
  await page.getByRole("button", { name: "Check" }).click();
  await expect(page.getByTestId("check")).toHaveText("assert answer");
  // No runner in this environment, so nothing ran and nothing is claimed.
  await expect(header(page)).toContainText("Completed, not checked");
});
