import { expect, test, type Page } from "@playwright/test";
import { coverage, ready, topic } from "./helpers";

type Alidian = { bench_fill(n: number): void; run(id: string, args: string): string };
const fill = (page: Page, n: number) => page.evaluate((count) => (window as unknown as { __alidian: Alidian }).__alidian.bench_fill(count), n);
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

test("Ctrl+K lists commands, typing narrows them, Enter runs one", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await fill(page, 50_000);
  const size = (await topic<{ point_px: number }>(page, "view")).point_px;

  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog", { name: "Commands" });
  await expect(dialog).toBeVisible();
  const search = page.getByRole("combobox", { name: "Search commands" });
  await expect(search).toBeFocused();
  const options = dialog.getByRole("option");
  const all = await options.count();
  expect(all).toBeGreaterThan(4);

  await search.fill("bigger");
  await expect(options).toHaveCount(1);
  await expect(options.first()).toContainText("Make points bigger");
  await expect(options.first()).toContainText("]");
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
  expect((await topic<{ point_px: number }>(page, "view")).point_px).toBe(size + 1);
  expect(errors).toEqual([]);
});

test("the command list moves with the arrow keys and closes on Escape or a click outside", async ({ page }) => {
  await ready(page);
  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog", { name: "Commands" });
  const options = dialog.getByRole("option");
  await expect(options.nth(0)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowDown");
  await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await expect(options.nth(0)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();

  await page.keyboard.press("Control+k");
  await expect(dialog).toBeVisible();
  await page.mouse.click(10, 10);
  await expect(dialog).toBeHidden();

  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Search commands" }).fill("no such command at all");
  await expect(dialog).toContainText("No command matches.");
});

test("a command can be run by clicking it", async ({ page }) => {
  await ready(page);
  await fill(page, 50_000);
  const before = await coverage(page);
  await page.keyboard.press("Control+k");
  await page.getByRole("option", { name: /Zoom out/ }).click();
  await expect(page.getByRole("dialog", { name: "Commands" })).toBeHidden();
  expect(await coverage(page)).toBeLessThan(before);
});

test("keys typed into the search box are text, not commands", async ({ page }) => {
  await ready(page);
  const size = (await topic<{ point_px: number }>(page, "view")).point_px;
  await page.keyboard.press("Control+k");
  await page.keyboard.type("]]f");
  await expect(page.getByRole("combobox", { name: "Search commands" })).toHaveValue("]]f");
  expect((await topic<{ point_px: number }>(page, "view")).point_px).toBe(size);
  await page.keyboard.press("Escape");
  await page.keyboard.press("]");
  expect((await topic<{ point_px: number }>(page, "view")).point_px).toBe(size + 1);
});

test("settings and changed keys are still there after a reload", async ({ page }) => {
  await ready(page);
  await page.keyboard.press("]");
  await page.keyboard.press("]");
  await run(page, "keys.bind", { id: "view.fit", chord: "Home" });
  const size = (await topic<{ point_px: number }>(page, "view")).point_px;
  expect(size).toBe(4);
  // Give the page a frame to save.
  await page.waitForFunction(() => (window.localStorage.getItem("alidian-settings") ?? "").includes("Home"));

  await ready(page, true);
  expect((await topic<{ point_px: number }>(page, "view")).point_px).toBe(4);
  const commands = await topic<Array<{ id: string; keys: string[] }>>(page, "commands");
  expect(commands.find((c) => c.id === "view.fit")?.keys).toEqual(["F", "Home"]);
});

test("damaged saved settings do not stop the app from starting", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => window.localStorage.setItem("alidian-settings", '{"point_px": "enormous", "keymap": 7'));
  await ready(page, true);
  expect((await topic<{ point_px: number }>(page, "view")).point_px).toBe(2);
});

test("a refused command explains itself on the status line", async ({ page }) => {
  await ready(page);
  await run(page, "keys.bind", { id: "view.fit", chord: "Ctrl+K" }).catch(() => {});
  await expect(page.getByTestId("message")).toContainText('"Ctrl+K" is already used by "Open the command list".');
});
