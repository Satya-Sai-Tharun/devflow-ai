import { execFileSync } from "node:child_process";
import { expect, test as base, type Page } from "@playwright/test";
import { database, password } from "./env";

const binary = `../backend/target/debug/devflow-api${process.platform === "win32" ? ".exe" : ""}`;

export function createUser(): string {
  const name = `e2e-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  execFileSync(binary, ["create-user", name], {
    input: `${password}\n`,
    env: { ...process.env, DEVFLOW_DATABASE_URL: database },
    stdio: ["pipe", "ignore", "ignore"],
  });
  return name;
}

export async function signIn(page: Page, name: string) {
  await page.getByLabel("Username").fill(name);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
}

/** Every page must run clean under the content security policy. */
export const test = base.extend<{ problems: string[] }>({
  problems: [
    async ({ page }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(error.message));
      page.on("console", (message) => {
        if (message.text().includes("Content Security Policy")) problems.push(message.text());
      });
      await use(problems);
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});
export { expect };
