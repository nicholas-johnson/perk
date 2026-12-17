import { test, expect } from "perk-test";

test("An unsuccessful save preserves the draft", async ({ page, perk }) => {
  await perk.loginAs("alice");
  await page.goto("/account/profile");
  await perk.mockAction("/account/profile", { status: 503 });
  const input = page.getByRole("textbox", { name: "Display name" });
  await input.fill("Alice Smith");
  const reply = page.waitForResponse(response =>
    response.request().method() === "POST" && response.url().endsWith("/account/profile"));
  await page.getByRole("button", { name: "Save", exact: true }).click();
  expect((await reply).status()).toBe(503);
  await expect(input).toHaveValue("Alice Smith");
});
