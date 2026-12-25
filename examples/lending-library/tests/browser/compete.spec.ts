import { test, expect } from "perk-test";

test("A stale page cannot borrow the last copy", async ({ page, browser }) => {
  await page.goto("/");
  const other = await browser.newPage();
  try {
    await other.goto(page.url());
    await page.getByText("Read as Alice").click();
    await other.getByText("Read as Bob").click();
    const stale = other.getByText("Borrow The Tide Atlas");
    await expect(stale).toBeVisible();
    await page.getByText("Borrow The Tide Atlas").click();
    await expect(page.getByText("On loan to you")).toBeVisible();
    await stale.click();
    await expect(other.getByText("Already borrowed")).toBeVisible();
    await expect(other.getByText("Return The Tide Atlas")).toHaveCount(0);
    await expect(other.getByText("Borrow Orchard Songs")).toBeVisible();
    await page.getByText("Return The Tide Atlas").click();
    await expect(page.getByText("Borrow The Tide Atlas")).toBeVisible();
    await other.getByText("Check availability").click();
    await expect(stale).toBeVisible();
  } finally {
    await other.close();
  }
});
