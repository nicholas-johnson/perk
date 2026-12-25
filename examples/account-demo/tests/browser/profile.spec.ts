import { test, expect } from "perk-test";

test("Validate the profile, load activity on demand and switch demo users", async ({ page, perk }) => {
  await perk.loginAs("alice");
  await page.goto("/account");
  const activity: string[] = [];
  page.on("request", req => {
    if (new URL(req.url()).searchParams.get("__only") === "activity") activity.push(req.url());
  });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const name = page.getByLabel("Display name");
  await button("Edit profile").click();
  await name.fill("a".repeat(61));
  await button("Save").click();
  await expect(page.getByRole("alert")).toContainText("Display name must be 1 to 60 characters.");
  await expect(page.getByText("Hello, Alice Liddell")).toBeVisible();
  if (await button("Edit profile").isVisible()) await button("Edit profile").click();
  await name.fill("Ada");
  await button("Save").click();
  await expect(page.getByText("Hello, Ada")).toBeVisible();
  expect(activity).toHaveLength(0);
  await button("Show recent activity").click();
  await expect(page.getByText("Downloaded March invoice")).toBeVisible();
  expect(activity).toHaveLength(1);
  await button("Sign out").click();
  await page.waitForURL("/");
  await page.goto("/account");
  await page.getByRole("combobox").selectOption("bob");
  await button("Sign in").click();
  await expect(page.getByText("Hello, Bob Marley")).toBeVisible();
  await button("Show recent activity").click();
  await expect(page.getByText("Invited a teammate")).toBeVisible();
  await expect(page.locator("body")).not.toContainText("Downloaded March invoice");
  await expect(page.locator("body")).not.toContainText("Hello, Ada");
});
