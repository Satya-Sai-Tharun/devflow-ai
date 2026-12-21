import { createUser, expect, signIn, test } from "./fixtures";

test("a text file is uploaded, listed and deleted; a binary one is refused", async ({ page }) => {
  await page.goto("/sign-in/");
  await signIn(page, createUser());
  await page.getByRole("link", { name: "Files" }).click();
  await expect(page.getByText("No files yet.")).toBeVisible();

  const choose = page.getByLabel("Add files");
  await choose.setInputFiles({ name: "notes.md", mimeType: "text/markdown", buffer: Buffer.from("the plan is plum\n") });
  await page.getByRole("button", { name: "Upload" }).click();
  await expect(page.getByRole("listitem").filter({ hasText: "notes.md" })).toContainText("17 B");

  await choose.setInputFiles({ name: "image.bin", mimeType: "application/octet-stream", buffer: Buffer.from([0xff, 0xfe, 0]) });
  await page.getByRole("button", { name: "Upload" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "not UTF-8" })).toBeVisible();

  await page.getByRole("button", { name: "Delete notes.md" }).click();
  await page.getByRole("dialog", { name: "Delete file" }).getByRole("button", { name: "Delete" }).click();
  await expect(page.getByText("No files yet.")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Files" })).toBeFocused();
});
