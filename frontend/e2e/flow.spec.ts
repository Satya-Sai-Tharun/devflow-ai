// Whole flows (docs/milestones/M5-desktop.md, task 5.8).
import { expect, fakeEngine, test } from "./fake";

test("first_start_to_applied_change", async ({ page }) => {
  await fakeEngine(page);
  await page.goto("/");
  await expect(page).toHaveURL(/welcome/);
  await page.getByLabel(/^API key/).fill("not-a-real-key");
  await page.getByRole("button", { name: "Test" }).click();
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByRole("button", { name: "Choose a folder" }).click();
  await page.getByRole("button", { name: "Add project" }).click();

  await page.getByLabel("What should change?").fill("Add a --json flag to export.");
  await page.getByRole("button", { name: "Start" }).click();

  await expect(page.getByRole("heading", { name: "DevFlow wants to run a command" })).toBeFocused();
  await page.getByRole("button", { name: "Allow once" }).click();
  await page.getByRole("button", { name: "I understand, allow" }).click();

  await page.getByRole("tab", { name: /changes/ }).click();
  await expect(page.getByText("print(json(rows))")).toBeVisible();
  await page.getByRole("button", { name: "Apply to my folder" }).click();
  await expect(page.getByText("Applied to my-app. The edits are uncommitted.")).toBeVisible();
});

test("status_changes_are_announced_once", async ({ page }) => {
  await fakeEngine(page, true);
  await page.goto("/task/?id=t");
  const live = page.locator('[aria-live="polite"]');
  await expect(live).toHaveText("Needs you");
  await live.evaluate((node) => {
    const said: string[] = [];
    Object.assign(window, { said });
    new MutationObserver(() => said.push(node.textContent ?? "")).observe(node, { subtree: true, childList: true, characterData: true });
  });

  await page.getByRole("button", { name: "Allow once" }).click();
  await page.getByRole("button", { name: "I understand, allow" }).click();
  await expect(live).toHaveText("Checks passed");
  // Activity lines arrive meanwhile, and none of them is announced.
  await expect(page.getByText("npm test").first()).toBeVisible();
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => (window as unknown as { said: string[] }).said)).toEqual(["Checks passed"]);
});
