import { createUser, expect, signIn, test } from "./fixtures";

test.beforeEach(async ({ page }) => {
  await page.goto("/sign-in/?next=%2Fsettings%2F");
  await signIn(page, createUser());
  await expect(page.getByRole("heading", { name: "Access tokens" })).toBeVisible();
});

test("a token is shown once, works until revoked, and is kept nowhere", async ({ page, request }) => {
  await expect(page.getByText("No tokens. Create one to use the CLI.")).toBeVisible();
  await page.getByRole("button", { name: "Create token" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("laptop");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();

  await expect(dialog.getByText("Copy it now. You won't see it again.")).toBeVisible();
  const secret = await dialog.getByTestId("secret").innerText();
  expect(secret).toMatch(/^dfp_[0-9a-f]{64}$/);
  const use = () => request.get("/api/v1/tasks", { headers: { authorization: `Bearer ${secret}` } });
  expect((await use()).status()).toBe(200);

  // Leaving without copying asks first, however Escape is pressed.
  await page.keyboard.press("Escape");
  await expect(dialog.getByText("You have not copied the token.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Close without copying" }).click();
  await expect(dialog).toBeHidden();

  expect(await page.content()).not.toContain(secret);
  expect(page.url()).not.toContain(secret);
  expect(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain(secret);

  const row = page.getByRole("listitem").filter({ hasText: "laptop" });
  await row.getByRole("button", { name: "Revoke" }).click();
  await expect(dialog).toContainText("laptop");
  await dialog.getByRole("button", { name: "Revoke token" }).click();
  await expect(row).toContainText("Revoked");
  await expect(row.getByRole("button")).toHaveCount(0);
  expect((await use()).status()).toBe(401);
});

test("after copying, the dialog closes without a question", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.getByRole("button", { name: "Create token" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("ci");
  await dialog.getByLabel("Write").check();
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await dialog.getByRole("button", { name: "Copy" }).click();
  await expect(dialog.getByRole("button", { name: "Copied" })).toBeVisible();
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("listitem").filter({ hasText: "ci" })).toContainText("Write");
});

test("copying works where the clipboard API is missing, and focus survives a revoke", async ({ page }) => {
  // Plain HTTP on a host other than localhost has no navigator.clipboard.
  await page.evaluate(() => Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true }));
  await page.getByRole("button", { name: "Create token" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("plain");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await dialog.getByRole("button", { name: "Copy" }).click();
  await expect(dialog.getByRole("button", { name: "Copied" })).toBeVisible();
  await dialog.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: "Revoke" }).click();
  await dialog.getByRole("button", { name: "Revoke token" }).click();
  await expect(page.getByRole("heading", { name: "Access tokens" })).toBeFocused();
});
