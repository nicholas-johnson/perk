import { test, expect } from "perk-test";

test("Greeting updates locally", async ({ page, perk }) => {
  await page.goto("/");
  await perk.expectServerRendered("#greeting", "Hello, world.");
  await perk.expectNoRenderMismatch("#greeting");
  await perk.startTracking();
  await page.getByLabel("What should I call you?").fill("Nick");
  await expect(page.getByRole("heading", {level: 1})).toHaveText("Hello, Nick.");
  await perk.expectNoRequests();
  await perk.expectNoPageReload();
  await perk.expectNoErrors();
});
