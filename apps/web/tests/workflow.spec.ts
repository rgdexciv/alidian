import { readFile } from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";
import { hillsFromAbove, run, topic } from "./helpers";

interface Work {
  open: string | null;
  tasks: Array<{ id: string; name: string; state: string }>;
}
interface Drawn {
  objects: Array<{ id: string; task: string | null }>;
}

/** A line drawn with the line tool, left of the view's middle (the first of two areas). */
async function drawLeft(page: Page, cx: number, cy: number) {
  await page.keyboard.press("l");
  await page.mouse.click(cx - 220, cy - 20);
  await page.mouse.click(cx - 120, cy + 30);
  await page.keyboard.press("Enter");
}

test("a lead sends a task and merges it back", async ({ page, browser }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  await run(page, "who.set", { name: "Ana", role: "lead" });
  await run(page, "task.split_area", { columns: 2, rows: 1 });
  const tasks = (await topic<Work>(page, "work")).tasks;
  await run(page, "task.open", { id: tasks[0].id });
  await page.getByTestId("tab-tasks").click();
  const panel = page.getByTestId("tasks-panel");
  const [sent] = await Promise.all([page.waitForEvent("download"), panel.getByRole("button", { name: "Send as a package" }).click()]);
  expect(sent.suggestedFilename()).toBe("Area 1 of 2.datum");
  const packageText = await readFile((await sent.path())!);

  // The annotator, in a browser of their own.
  const elsewhere = await browser.newContext({ baseURL: "http://localhost:5190", viewport: { width: 1440, height: 900 } });
  const ken = await elsewhere.newPage();
  ken.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(ken);
  await ken.getByTestId("project-input").setInputFiles({ name: "Area 1 of 2.datum", mimeType: "application/json", buffer: packageText });
  await expect.poll(async () => (await topic<Work>(ken, "work")).open).toBe(tasks[0].id);
  await run(ken, "who.set", { name: "Ken", role: "annotator" });
  await drawLeft(ken, cx, cy);
  const drawn = (await topic<Drawn>(ken, "draw")).objects;
  expect(drawn).toHaveLength(1);
  expect(drawn[0].task).toBe(tasks[0].id);
  await ken.getByTestId("tab-files").click();
  const [back] = await Promise.all([ken.waitForEvent("download"), ken.getByTestId("files-panel").getByRole("button", { name: "Save project" }).click()]);
  const returned = await readFile((await back.path())!);
  await elsewhere.close();

  // The Lead merges what came back.
  await page.getByTestId("packages-input").setInputFiles({ name: "Area 1 of 2.datum", mimeType: "application/json", buffer: returned });
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).objects.map((o) => o.id)).toEqual([drawn[0].id]);
  await expect(page.getByTestId("message")).toContainText("Merged Area 1 of 2");
  expect(errors).toEqual([]);
});
