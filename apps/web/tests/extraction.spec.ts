import { expect, test } from "@playwright/test";
import { lasStreet } from "./files";
import { ready, run, stats, topic } from "./helpers";

interface Analysis {
  results: Array<{ id: number; title: string; message: string; failed: boolean }>;
}

type Alidian = { project_json(): string; project_restore(text: string): boolean };

test("a pole and a tree become labelled boxes", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "street.las", mimeType: "application/octet-stream", buffer: lasStreet() });
  await expect.poll(async () => (await stats(page)).total, { timeout: 60_000 }).toBeGreaterThan(4000);
  const project = JSON.parse(await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.project_json()));
  project.objects = [{ id: "zone", name: "Main St", shape: { kind: "polygon", points: [[0, 0, 0], [40, 0, 0], [40, 20, 0], [0, 20, 0]] } }];
  await page.evaluate((text) => (window as unknown as { __alidian: Alidian }).__alidian.project_restore(text), JSON.stringify(project));
  await run(page, "draw.select", { id: "zone" });
  await run(page, "layout.show_survey");
  await page.getByRole("radio", { name: "Extraction" }).click();
  await page.getByRole("button", { name: "Find poles, signs and trees in Main St" }).click();
  const inventory = async () => (await topic<Analysis>(page, "analysis")).results.find((r) => r.title === "Inventory");
  await expect.poll(async () => (await inventory())?.message ?? "", { timeout: 60_000 }).toMatch(/^Main St: 1 pole, 0 signs, 1 tree/);
  const labels = JSON.parse(await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.project_json())).objects.map((o: { label?: string }) => o.label);
  expect(labels).toContain("pole");
  expect(labels).toContain("tree");
  expect(errors).toEqual([]);
});
