import { createUser, expect, signIn, test } from "./fixtures";

test.beforeEach(async ({ page }) => {
  await page.goto("/sign-in/");
  await signIn(page, createUser());
  await expect(page).toHaveURL(/8765\/$/);
});

test("a dialog holds focus and the page, and gives both back", async ({ page }) => {
  await page.goto("/settings/");
  const opener = page.getByRole("button", { name: "Create token" });
  await opener.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Create token" });
  await expect(dialog.getByLabel("Name")).toBeFocused();
  await expect(page.locator("html")).toHaveCSS("overflow", "hidden");
  for (let i = 0; i < 8; i++) {
    await page.keyboard.press("Tab");
    expect(await dialog.evaluate((node) => node.contains(document.activeElement))).toBe(true);
  }
  await page.mouse.click(5, 5);
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(opener).toBeFocused();
  await expect(page.locator("html")).toHaveCSS("overflow", "visible");
});

test("choices and sections work from the keyboard", async ({ page }) => {
  await page.goto("/settings/");
  await page.getByRole("radio", { name: "light" }).check();
  // Radix checks the radio that an arrow moves to only while the key is still down, as a real key is.
  await page.keyboard.press("ArrowDown", { delay: 50 });
  await expect(page.getByRole("radio", { name: "dark" })).toBeChecked();

  await page.goto("/new/");
  await page.getByLabel("Describe the work").fill("Summarise the readme");
  await page.getByRole("button", { name: "Start task" }).click();
  const details = page.getByRole("button", { name: "Details" });
  await expect(details).toHaveAttribute("aria-expanded", "false");
  await details.focus();
  await page.keyboard.press("Enter");
  await expect(details).toHaveAttribute("aria-expanded", "true");
});

test("reduced motion stops the loading pulse", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.route("**/api/v1/tasks?*", () => {});
  await page.goto("/");
  await expect(page.locator('[data-slot="skeleton"]').first()).toHaveCSS("animation-name", "none");
});
