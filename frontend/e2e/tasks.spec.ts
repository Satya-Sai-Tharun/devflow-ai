import { createUser, expect, signIn, test } from "./fixtures";

async function start(page: import("@playwright/test").Page, prompt: string) {
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill(prompt);
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page).toHaveURL(/\/task\/\?id=task_[0-9a-f]{32}$/);
}

test.beforeEach(async ({ page }) => {
  await page.goto("/sign-in/");
  await signIn(page, createUser());
  await expect(page).toHaveURL(/8765\/$/);
});

test("a new user sees an empty list, and a submitted task appears in it", async ({ page }) => {
  await expect(page.getByText("No tasks yet.")).toBeVisible();
  await start(page, "Fix the flaky login test");
  await page.getByRole("link", { name: "Tasks" }).first().click();
  const row = page.getByRole("link", { name: /Fix the flaky login test/ });
  await expect(row).toBeVisible();
  // The worker finishes it, and the list catches up on refresh.
  await expect(async () => {
    await page.getByRole("button", { name: "Refresh" }).click();
    await expect(row).toContainText("Completed", { timeout: 1000 });
  }).toPass();
});

test("a task waiting for approval is called out", async ({ page }) => {
  await start(page, "[approval] Change the release script");
  await page.goto("/");
  await expect(async () => {
    await page.getByRole("button", { name: "Refresh" }).click();
    await expect(page.getByText("1 task on this page needs your approval")).toBeVisible({ timeout: 1000 });
  }).toPass();
});

test("start stays off for an empty or oversized prompt", async ({ page }) => {
  await page.goto("/new/");
  const startTask = page.getByRole("button", { name: "Start task" });
  await expect(startTask).toBeDisabled();
  await page.getByLabel("Describe the work").fill("x".repeat(10_001));
  await expect(page.getByText("Shorten the prompt by 1 character")).toBeVisible();
  await expect(startTask).toBeDisabled();
});

test("leaving with unsent text asks first", async ({ page }) => {
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill("Half written");
  await page.getByRole("link", { name: "Settings" }).click();
  await expect(page.getByRole("dialog", { name: "Discard this prompt?" })).toBeVisible();
  await page.getByRole("button", { name: "Keep writing" }).click();
  await expect(page.getByLabel("Describe the work")).toHaveValue("Half written");
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.getByRole("button", { name: "Discard" }).click();
  await expect(page).toHaveURL(/8765\/$/);
});

test("the submission limit says how long to wait", async ({ page }) => {
  for (let n = 1; n <= 5; n++) await start(page, `Task ${n}`);
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill("One too many");
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page.getByText(/Try again in \d+ s\./)).toBeVisible();
  await expect(page.getByRole("button", { name: "Start task" })).toBeDisabled();
});

test("a session that ended does not cost the prompt", async ({ page, context }) => {
  const name = createUser();
  await page.goto("/sign-in/?next=%2Fnew%2F");
  await signIn(page, name);
  const prompt = page.getByLabel("Describe the work");
  await prompt.fill("Written before the session ended");
  await context.clearCookies();
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page.getByText("Your session ended.")).toBeVisible();
  await expect(prompt).toHaveValue("Written before the session ended");

  const opening = context.waitForEvent("page");
  await page.getByRole("link", { name: "Sign in in a new tab" }).click();
  const other = await opening;
  await signIn(other, name);
  await expect(other).toHaveURL(/8765\/$/);
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page.getByTestId("prompt")).toHaveText("Written before the session ended");
});

test("leaving by Back keeps the draft, and discarding really drops it", async ({ page }) => {
  await page.getByRole("link", { name: "New task" }).first().click();
  const prompt = page.getByLabel("Describe the work");
  await prompt.fill("Half written");
  await page.goBack();
  await expect(page).toHaveURL(/8765\/$/);
  await page.goForward();
  await expect(prompt).toHaveValue("Half written");
  await page.getByRole("navigation").getByRole("link", { name: "New task" }).click();
  await page.getByRole("button", { name: "Discard" }).click();
  await expect(prompt).toHaveValue("");
});
