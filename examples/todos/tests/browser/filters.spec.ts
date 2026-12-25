import { test, expect } from "perk-test";

test.use({ javaScriptEnabled: false });
test("Filters and session isolation without page scripts", async ({ page, browser }) => {
  await page.goto("/");
  for (const text of ["Pack lunch", "Take keys"]) {
    await page.getByLabel("New task").fill(text);
    await page.getByRole("button", { name: "Add" }).click();
  }
  await page.getByRole("button", { name: "Mark done: Pack lunch" }).click();
  for (const [filter, shown, hidden] of [
    ["Open", "Take keys", "Pack lunch"],
    ["Done", "Pack lunch", "Take keys"],
  ]) {
    await page.getByRole("link", { name: filter, exact: true }).click();
    await expect(page.getByText(shown, { exact: true })).toBeVisible();
    await expect(page.getByText(hidden, { exact: true })).toHaveCount(0);
  }
  const other = await browser.newPage({ javaScriptEnabled: false });
  try {
    await other.goto(page.url());
    await expect(other.getByText("Nothing completed yet.")).toBeVisible();
    await other.getByRole("link", { name: "All", exact: true }).click();
    await expect(other.getByText("Nothing on the list yet.")).toBeVisible();
  } finally {
    await other.close();
  }
});
