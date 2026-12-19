import { expect, test } from "@playwright/test";

test("the served app hydrates under its policy and switches theme", async ({ page }) => {
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    if (message.text().includes("Content Security Policy")) problems.push(message.text());
  });
  const dark = page.locator("html.dark");

  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/settings/");
  await expect(dark).toHaveCount(0);
  // Without hydration the radio would not stay controlled or reach the theme script.
  await page.getByRole("radio", { name: "dark" }).check();
  await expect(dark).toHaveCount(1);
  await expect(page.getByRole("radio", { name: "dark" })).toBeChecked();

  await page.reload();
  await expect(dark).toHaveCount(1);
  await expect(page.getByRole("radio", { name: "dark" })).toBeChecked();

  await page.goto("/task?id=x");
  await expect(page).toHaveURL(/\/task\/\?id=x$/);
  await expect(page.getByRole("heading", { name: "Task" })).toBeVisible();
  expect(problems).toEqual([]);
});
