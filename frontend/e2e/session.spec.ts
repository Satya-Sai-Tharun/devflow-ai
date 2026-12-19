import { createUser, expect, signIn, test } from "./fixtures";

test("sign in returns to where you were, and sign out ends the session", async ({ page }) => {
  const name = createUser();
  await page.goto("/settings/");
  await page.goto("/sign-in/?next=%2Fsettings%2F");
  await page.getByLabel("Username").fill(name);
  await page.getByLabel("Password").fill("not the password at all");
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByText("Username or password is wrong.")).toBeVisible();

  await signIn(page, name);
  await expect(page).toHaveURL(/\/settings\/$/);
  await page.getByRole("main").getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/sign-in\/$/);
  expect((await page.request.get("/api/v1/tasks")).status()).toBe(401);
});

test("a next that leaves the site is ignored", async ({ page }) => {
  await page.goto("/sign-in/?next=%2F%2Fevil.example");
  await signIn(page, createUser());
  await expect(page).toHaveURL("http://127.0.0.1:8765/");
});

test("the theme choice survives a reload and a task link keeps its query", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/sign-in/");
  await signIn(page, createUser());
  await page.getByRole("link", { name: "Settings" }).click();
  await page.getByRole("radio", { name: "dark" }).check();
  await expect(page.locator("html.dark")).toHaveCount(1);
  await page.reload();
  await expect(page.getByRole("radio", { name: "dark" })).toBeChecked();
  await page.goto("/task?id=x");
  await expect(page).toHaveURL(/\/task\/\?id=x$/);
});

test("a sign-out that never reached the server says so and stays", async ({ page }) => {
  await page.goto("/sign-in/?next=%2Fsettings%2F");
  await signIn(page, createUser());
  await page.route("**/api/v1/session", (route) => route.abort());
  await page.getByRole("main").getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByText("You are still signed in.")).toBeVisible();
  await expect(page).toHaveURL(/\/settings\/$/);
});

test("signing in while offline says so", async ({ page, context }) => {
  await page.goto("/sign-in/");
  await context.setOffline(true);
  await signIn(page, "nobody");
  await expect(page.getByText("You're offline.")).toBeVisible();
});
