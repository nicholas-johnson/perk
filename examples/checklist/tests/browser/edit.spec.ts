import { test, expect } from "perk-test";

test("A stale rename cannot silently replace a teammate's work", async ({ page, browser }) => {
  await page.goto("/");
  await page.getByText("Red team").click();
  await page.getByLabel("New task").fill("Milk");
  await page.getByRole("button", { name: "Add" }).click();
  await expect(page.getByRole("heading", { name: "Milk" })).toBeVisible();
  const other = await browser.newPage();
  try {
    await other.goto(page.url());
    await other.getByText("Blue team").click();
    await expect(other.getByText("Milk")).toHaveCount(0);
    await other.getByText("Leave team").click();
    await other.getByText("Red team").click();
    await other.getByLabel("Rename task").fill("Oat milk");
    await page.getByLabel("Rename task").fill("Soy milk");
    await page.getByText("Save", { exact: true }).click();
    await expect(page.getByRole("heading", { name: "Soy milk" })).toBeVisible();
    await other.getByText("Save", { exact: true }).click();
    await expect(other.getByRole("alert")).toContainText("changed elsewhere");
    await expect(other.getByLabel("Rename task")).toHaveValue("Soy milk");
    await other.getByRole("button", { name: "Done" }).click();
    await expect(other.getByText("Reopen")).toBeVisible();
    await page.getByRole("button", { name: "Star" }).click();
    await expect(page.getByText("Unstar")).toBeVisible();
    await expect(page.getByText("Reopen")).toBeVisible();
  } finally {
    await other.close();
  }
});
