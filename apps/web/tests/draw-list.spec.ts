import { expect, test } from "@playwright/test";
import { hillsFromAbove, run, topic } from "./helpers";

/** A project of 60 boxes labelled Car and 3 lines with no label. */
function project(): string {
  const cars = Array.from({ length: 60 }, (_, i) => ({
    id: `car-${String(i).padStart(3, "0")}`,
    name: `Car ${i + 1}`,
    label: "car",
    attrs: { occluded: "None" },
    shape: { kind: "cuboid", center: [10 + i * 6, 10, 1], size: [4, 1.8, 1.5], yaw: 0 },
  }));
  const lines = Array.from({ length: 3 }, (_, i) => ({
    id: `line-${i}`,
    name: `Sketch ${i + 1}`,
    shape: { kind: "polyline", points: [[0, 20 + i, 0], [50, 20 + i, 0]] },
  }));
  return JSON.stringify({ alidian: "project", version: 1, objects: [...cars, ...lines] });
}

test("the list of drawn objects is grouped by label, opens, shows more and follows the selection", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  // The panels beside the view are there once a cloud is open.
  await hillsFromAbove(page);
  await page.getByTestId("project-input").setInputFiles({ name: "cars.alidian", mimeType: "application/json", buffer: Buffer.from(project()) });
  await expect.poll(async () => (await topic<{ objects: unknown[] }>(page, "draw")).objects.length).toBe(63);
  await run(page, "layout.show_draw");
  const panel = page.getByTestId("draw-panel");
  await expect(panel.getByRole("heading", { name: "Drawn (63)" })).toBeVisible();

  // A large drawing opens as a short list of kinds, each with its count.
  const folds = panel.getByTestId("fold");
  await expect(folds).toHaveCount(2);
  const cars = panel.getByRole("button", { name: "Car, 60", exact: true });
  const rows = panel.getByRole("button", { name: /^Select Car \d+$/ });
  await expect(cars).toHaveAttribute("aria-expanded", "false");
  await expect(panel.getByRole("button", { name: "No label, 3", exact: true })).toHaveAttribute("aria-expanded", "false");
  await expect(rows).toHaveCount(0);

  // Opened, a group lists fifty and offers the rest.
  await cars.click();
  await expect(cars).toHaveAttribute("aria-expanded", "true");
  await expect(rows).toHaveCount(50);
  await panel.screenshot({ path: test.info().outputPath("draw-list.png") });
  await panel.getByText("Show 10 more", { exact: true }).click();
  await expect(rows).toHaveCount(60);
  await expect(panel.getByText(/^Show \d+ more$/)).toHaveCount(0);

  // Closed, it sends nothing.
  await cars.click();
  await expect(cars).toHaveAttribute("aria-expanded", "false");
  await expect(rows).toHaveCount(0);

  // An object selected elsewhere opens its group and is pressed in, even past the fifty.
  await run(page, "draw.select", { id: "car-059" });
  const held = panel.getByRole("button", { name: "Car, 60, 1 selected", exact: true });
  await expect(held).toHaveAttribute("aria-expanded", "true");
  await expect(rows).toHaveCount(51);
  await expect(panel.getByRole("button", { name: "Select Car 60", exact: true })).toHaveAttribute("aria-pressed", "true");
  expect(errors).toEqual([]);
});
