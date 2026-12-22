import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, fakeEngine, test } from "./fake";

const findings = async (page: Page) =>
  (await new AxeBuilder({ page }).analyze()).violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);

const views = [
  // The window at its size, and at 200 % zoom, which halves the room.
  { name: "at_its_size", viewport: { width: 1100, height: 760 } },
  { name: "at_200_percent", viewport: { width: 550, height: 380 } },
];

for (const colorScheme of ["light", "dark"] as const) {
  for (const view of views) {
    test.describe(`${colorScheme} ${view.name}`, () => {
      test.use({ colorScheme, viewport: view.viewport, contextOptions: { reducedMotion: "reduce" } });

      test("no_finding_on_the_first_start", async ({ page }) => {
        await fakeEngine(page);
        await page.goto("/welcome/");
        await expect(page.getByRole("button", { name: "Test" })).toBeVisible();
        expect(await findings(page)).toEqual([]);
      });

      for (const [name, path, shown] of [
        ["the_task_list", "/", "Add --json to export"],
        ["a_task_that_asks", "/task/?id=t", "DevFlow wants to run a command"],
        ["the_project_settings", "/project/?id=p", "my-app"],
        ["the_settings", "/settings/", "Appearance"],
      ]) {
        test(`no_finding_on_${name}`, async ({ page }) => {
          await fakeEngine(page, true);
          await page.goto(path);
          await expect(page.getByRole("main").getByText(shown).first()).toBeVisible();
          expect(await findings(page)).toEqual([]);
          // Nothing is cut off sideways.
          expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
        });
      }

      test("no_finding_on_a_finished_change", async ({ page }) => {
        await fakeEngine(page, true);
        await page.goto("/task/?id=t");
        await page.getByRole("button", { name: "Allow once" }).click();
        await page.getByRole("button", { name: "I understand, allow" }).click();
        await page.getByRole("tab", { name: /changes/ }).click();
        await expect(page.getByText("print(json(rows))")).toBeVisible();
        expect(await findings(page)).toEqual([]);
      });
    });
  }
}
