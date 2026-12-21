import { createUser, expect, signIn, test } from "./fixtures";

test.beforeEach(async ({ page }) => {
  await page.goto("/sign-in/");
  await signIn(page, createUser());
  await expect(page).toHaveURL(/8765\/$/);
});

const title = (page: import("@playwright/test").Page) => page.locator("main h1");

test("Alt+N opens New task and focus follows each navigation to the title", async ({ page }) => {
  await page.keyboard.press("Alt+n");
  await expect(page).toHaveURL(/\/new\/$/);
  await expect(title(page)).toBeFocused();
  await page.getByRole("link", { name: "Settings" }).click();
  await expect(title(page)).toHaveText("Settings");
  await expect(title(page)).toBeFocused();
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill("Summarise the readme");
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page).toHaveURL(/\/task\//);
  await expect(title(page)).toBeFocused();
});

test("Ctrl+B narrows the sidebar and back", async ({ page }) => {
  const nav = page.getByRole("navigation", { name: "Main" });
  const width = async () => (await nav.boundingBox())!.width;
  expect(await width()).toBe(240);
  await page.keyboard.press("Control+b");
  await expect.poll(width).toBe(72);
  await page.keyboard.press("Control+b");
  await expect.poll(width).toBe(240);
});

test("every screen fits a 320 px window and has one title", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill(`[approval] ${"unbroken".repeat(40)}`);
  await page.getByRole("button", { name: "Start task" }).click();
  await expect(page.getByRole("heading", { name: "Decision needed" })).toBeVisible();
  const task = page.url();
  for (const path of [task, "/", "/new/", "/files/", "/settings/"]) {
    await page.goto(path);
    await expect(title(page)).toHaveCount(1);
    await page.waitForLoadState("networkidle").catch(() => {});
    expect(await page.evaluate(() => document.documentElement.scrollWidth), path).toBeLessThanOrEqual(320);
  }
});

test("on a phone the decision stays on screen, above the navigation, with its scope", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 560 });
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill(`[approval] ${"Publish the package. ".repeat(30)}`);
  await page.getByRole("button", { name: "Start task" }).click();
  const approve = page.getByRole("button", { name: "Approve" });
  await expect(approve).toBeInViewport({ ratio: 1 });
  await expect(page.getByTestId("decision-scope")).toBeInViewport();
  const nav = (await page.getByRole("navigation", { name: "Main" }).boundingBox())!;
  const button = (await approve.boundingBox())!;
  expect(button.y + button.height).toBeLessThanOrEqual(nav.y);
  // The bar hides nothing: the last section can still be scrolled clear of it.
  await page.getByRole("button", { name: "Details" }).click();
  await expect(page.getByText("Attempt")).toBeInViewport();
});

test("shortcuts stay out of text fields, where Option+N and Ctrl+B mean something else", async ({ page }) => {
  await page.goto("/new/");
  const prompt = page.getByLabel("Describe the work");
  await prompt.focus();
  await page.keyboard.press("Alt+n");
  await page.keyboard.press("Control+b");
  await expect(page.getByRole("dialog")).toBeHidden();
  expect((await page.getByRole("navigation", { name: "Main" }).boundingBox())!.width).toBe(240);
});

test("on a phone Cancel task is in the bottom bar", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 560 });
  await page.route("**/api/v1/tasks/task_*", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), status: "running", result: null } });
  });
  await page.route("**/events*", (route) => route.abort());
  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill("A long one. ".repeat(60));
  await page.getByRole("button", { name: "Start task" }).click();
  const cancel = page.getByRole("button", { name: "Cancel task" });
  await expect(cancel).toBeInViewport({ ratio: 1 });
  const nav = (await page.getByRole("navigation", { name: "Main" }).boundingBox())!;
  const box = (await cancel.boundingBox())!;
  // Right above the navigation, so in the bar and not merely on screen.
  expect(nav.y - (box.y + box.height)).toBeLessThan(24);
});
