import { expect, test } from "@playwright/test";
import { hillsFromAbove, run, topic } from "./helpers";

interface Drawn {
  objects: Array<{ id: string; name: string; label: string | null; attrs: Record<string, unknown> }>;
  selected: string[];
}

test("a label picked in the Labels panel names the next box, and its form fills in", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);
  await page.getByTestId("tab-labels").click();
  await page.getByTestId("labels-panel").getByRole("radio", { name: "Car" }).click();
  await page.keyboard.press("b");
  await page.mouse.click(cx - 80, cy - 40);
  await page.mouse.click(cx + 40, cy - 40);
  await page.mouse.click(cx + 40, cy + 10);
  const drawn = await topic<Drawn>(page, "draw");
  expect(drawn.objects[0]).toMatchObject({ name: "Car 1", label: "car", attrs: { occluded: "None", parked: false } });

  await page.getByTestId("tab-attributes").click();
  const form = page.getByTestId("attributes-panel");
  await form.getByLabel("Occluded *").selectOption("Partly");
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).objects[0].attrs.occluded).toBe("Partly");
  expect(errors).toEqual([]);
});

test("a missing attribute shows in Validation and a click selects the object", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);
  await run(page, "label.pick", { id: "car" });
  await page.keyboard.press("b");
  await page.mouse.click(cx - 80, cy - 40);
  await page.mouse.click(cx + 40, cy - 40);
  await page.mouse.click(cx + 40, cy + 10);
  await run(page, "attr.set", { key: "occluded", value: null });
  await run(page, "draw.select_none");
  // The box drawn here is bigger than a car, so its size is found too.
  await expect(page.getByTestId("tab-validation")).toContainText(/Validation \(\d+\)/);
  await page.getByTestId("tab-validation").click();
  await page.getByTestId("validation-panel").getByRole("button", { name: "Car 1: Occluded is required." }).click();
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).selected).toHaveLength(1);
  expect(errors).toEqual([]);
});
