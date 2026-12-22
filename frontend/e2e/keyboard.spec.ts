import { expect, fakeEngine, tabTo, test } from "./fake";

test("the_same_with_the_keyboard_only", async ({ page }) => {
  await fakeEngine(page);
  await page.goto("/");
  await expect(page).toHaveURL(/welcome/);
  const press = async (name: string | RegExp) => {
    await tabTo(page, page.getByRole("button", { name }));
    await page.keyboard.press("Enter");
  };

  await tabTo(page, page.getByLabel(/^API key/));
  await page.keyboard.type("not-a-real-key");
  await press("Test");
  await press("Continue");
  await press("Choose a folder");
  await press("Add project");

  await expect(page.getByLabel("What should change?")).toBeVisible();
  await page.keyboard.press("Control+n");
  await expect(page.getByLabel("What should change?")).toBeFocused();
  await page.keyboard.type("Add a --json flag to export.");
  await page.keyboard.press("Control+Enter");

  await expect(page.getByRole("heading", { name: "DevFlow wants to run a command" })).toBeFocused();
  await press("Allow once");
  await press("I understand, allow");
  await expect(page.getByRole("button", { name: "Apply to my folder" })).toBeVisible();
  await page.keyboard.press("Control+2");
  await expect(page.getByText("print(json(rows))")).toBeVisible();
  await press("Apply to my folder");
  await expect(page.getByText("Applied to my-app. The edits are uncommitted.")).toBeVisible();
});
