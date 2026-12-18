import { expect, test } from "@playwright/test";
import { lasPoints } from "./files";
import { ready, run, stats, topic } from "./helpers";

interface Analysis {
  results: Array<{ id: number; title: string; message: string; failed: boolean }>;
}

type Alidian = { project_json(): string };

/** Ground every 0.25 m over 20 m by 20 m, and a 1 m crate (its top and sides) at `crate`. */
function site(crate: [number, number]): Buffer {
  const p: Array<[number, number, number]> = [];
  for (let i = 0; i < 80; i++) for (let j = 0; j < 80; j++) p.push([i * 0.25 + 0.1, j * 0.25 + 0.1, 0]);
  const [x, y] = crate;
  for (let i = 0; i <= 10; i++)
    for (let j = 0; j <= 10; j++) {
      const [u, v] = [i * 0.1, j * 0.1];
      p.push([x + u, y + v, 1], [x + u, y, v], [x + u, y + 1, v], [x, y + u, v], [x + 1, y + u, v]);
    }
  return lasPoints(p, p.map(() => 1));
}

test("two scans show what was added and removed", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "week1.las", mimeType: "application/octet-stream", buffer: site([5, 5]) });
  await expect.poll(async () => (await stats(page)).total, { timeout: 60_000 }).toBeGreaterThan(6000);
  await page.getByTestId("file-input").setInputFiles({ name: "week2.las", mimeType: "application/octet-stream", buffer: site([15, 15]) });
  await expect.poll(async () => (await stats(page)).total, { timeout: 60_000 }).toBeGreaterThan(12000);
  await run(page, "layout.show_survey");
  await page.getByRole("radio", { name: "Tracking" }).click();
  await page.getByTitle("Work on week2.las").click();
  await page.getByRole("button", { name: "What week2.las added and removed since the earlier scan" }).click();
  const change = async () => (await topic<Analysis>(page, "analysis")).results.find((r) => r.title === "Change detection");
  await expect.poll(async () => (await change())?.message ?? "", { timeout: 60_000 }).toMatch(/^week2\.las against week1\.las, within 0\.1 m:/);
  const message = (await change())?.message ?? "";
  expect(message).toContain("added in 1 cluster");
  expect(message).toContain("removed in 1 cluster");
  const labels = JSON.parse(await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.project_json())).objects.map((o: { label?: string }) => o.label);
  expect(labels).toContain("added");
  expect(labels).toContain("removed");
  // The report opens in a window of its own, with both scans and the change in it.
  const [report] = await Promise.all([page.waitForEvent("popup"), page.getByRole("button", { name: "Make the report" }).click()]);
  await expect(report).toHaveTitle("Alidian report");
  await expect(report.locator("body")).toContainText("week1.las");
  await expect(report.locator("body")).toContainText("Change detection");
  // The page's own day, not the UTC one.
  const today = await page.evaluate(() => {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  });
  await expect(report.locator(".date")).toHaveText(today);
  // A blocked window: the report is saved as a file instead.
  await page.evaluate(() => {
    window.open = () => null;
  });
  const [file] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Make the report" }).click()]);
  expect(file.suggestedFilename()).toBe("alidian-report.html");
  expect(errors).toEqual([]);
});
