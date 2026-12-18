import { expect, test, type Locator, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { ready, stats, topic } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

type Tree = { kind: "split"; dir: string; ratio: number; a: Tree; b: Tree } | { kind: "tabs"; panels: string[]; active: number } | { kind: "view" };
interface Layout {
  dock: { root: Tree };
  open: string[];
}

/** The stacks of tabs, in layout order. */
function stacks(node: Tree): string[][] {
  if (node.kind === "split") return [...stacks(node.a), ...stacks(node.b)];
  return node.kind === "tabs" ? [node.panels] : [];
}

async function open(page: Page) {
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(20_000) });
  await expect.poll(async () => (await stats(page)).points, { timeout: 60_000 }).toBeGreaterThan(0);
}

async function centre(locator: Locator): Promise<[number, number]> {
  const box = (await locator.boundingBox())!;
  return [box.x + box.width / 2, box.y + box.height / 2];
}

/** Press on a tab, drag it in steps and let go at (x, y). */
async function dragTab(page: Page, panel: string, x: number, y: number) {
  const [x0, y0] = await centre(page.getByTestId(`tab-${panel}`));
  await page.mouse.move(x0, y0);
  await page.mouse.down();
  await page.mouse.move(x0 + 20, y0 + 20, { steps: 4 });
  await page.mouse.move(x, y, { steps: 8 });
  await page.mouse.up();
}

test("the panels sit around the view, and the view fills its place exactly", async ({ page }) => {
  // Nothing is open: the view has the window to itself.
  await ready(page);
  await expect(page.getByTestId("dock")).toHaveCount(0);
  const empty = (await page.getByTestId("stage").boundingBox())!;
  expect(empty.width).toBeGreaterThan(1400);

  await open(page);
  await expect(page.getByTestId("dock")).toBeVisible();
  for (const panel of ["tools", "files", "look", "measure", "clip"]) await expect(page.getByTestId(`${panel}-panel`)).toBeVisible();
  const slot = (await page.locator('[data-leaf="view"]').boundingBox())!;
  await expect
    .poll(async () => {
      const stage = (await page.getByTestId("stage").boundingBox())!;
      return Math.abs(stage.x - slot.x - 1) + Math.abs(stage.width - slot.width + 2);
    })
    .toBeLessThan(2);
  // The drawing buffer follows the new size.
  const canvas = await page.getByTestId("stage").evaluate((c: HTMLCanvasElement) => [c.width, c.clientWidth]);
  expect(Math.abs(canvas[0] - canvas[1])).toBeLessThanOrEqual(1);
});

test("dragging a divider resizes the panels beside it, and the view follows", async ({ page }) => {
  await open(page);
  const before = (await page.getByTestId("stage").boundingBox())!;
  const tools = (await page.getByTestId("tools-panel").boundingBox())!;
  // The divider between the left column and the rest (the column has its own, lying flat, before it).
  const divider = page.locator('[data-testid="divider"][aria-orientation="vertical"]').first();
  const [x, y] = await centre(divider);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 150, y, { steps: 10 });
  await page.mouse.up();
  await expect.poll(async () => (await page.getByTestId("tools-panel").boundingBox())!.width - tools.width).toBeGreaterThan(140);
  // The rest of the window keeps its own shares: the view takes four fifths of the change.
  await expect.poll(async () => before.width - (await page.getByTestId("stage").boundingBox())!.width).toBeGreaterThan(100);
  const ratio = (await topic<Layout>(page, "layout")).dock.root;
  expect(ratio.kind === "split" && ratio.ratio).toBeGreaterThan(0.2);

  // The keyboard moves a divider too, two hundredths a press.
  await divider.focus();
  const was = ratio.kind === "split" ? ratio.ratio : 0;
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowLeft");
  const now = (await topic<Layout>(page, "layout")).dock.root;
  expect(now.kind === "split" && now.ratio).toBeCloseTo(was - 0.04, 5);
});

test("a tab dropped on a panel's middle joins its tabs; dropped on the view's edge it docks beside the view", async ({ page }) => {
  await open(page);
  // Clip onto the middle of Look (Labels shares its stack): one stack, Clip in front.
  await dragTab(page, "clip", ...(await centre(page.getByTestId("look-panel"))));
  await expect.poll(async () => stacks((await topic<Layout>(page, "layout")).dock.root)).toContainEqual(["look", "labels", "photo", "results", "clip"]);
  await expect(page.getByTestId("clip-panel")).toBeVisible();
  await expect(page.getByTestId("look-panel")).toHaveCount(0);
  await page.getByTestId("tab-look").click();
  await expect(page.getByTestId("look-panel")).toBeVisible();

  // Measure onto the bottom edge of the view: a stack of its own under it.
  const view = (await page.locator('[data-leaf="view"]').boundingBox())!;
  await dragTab(page, "measure", view.x + view.width / 2, view.y + view.height - 12);
  await expect
    .poll(async () => {
      const layout = await topic<Layout>(page, "layout");
      return stacks(layout.dock.root).some((s) => s.length === 1 && s[0] === "measure");
    })
    .toBe(true);
  // The view follows its new place on the next frame.
  const gap = async () => {
    const measure = (await page.getByTestId("measure-panel").boundingBox())!;
    const stage = (await page.getByTestId("stage").boundingBox())!;
    return { below: measure.y - (stage.y + stage.height), left: Math.abs(measure.x - stage.x) };
  };
  await expect.poll(async () => (await gap()).below).toBeGreaterThan(-2);
  expect((await gap()).left).toBeLessThan(16);
});

test("a closed panel comes back from the + menu, and the layout is remembered", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Close the Look panel" }).click();
  await expect(page.getByTestId("look-panel")).toHaveCount(0);
  expect((await topic<Layout>(page, "layout")).open).not.toContain("look");

  await page.getByTestId("files-panel").locator("xpath=..").getByRole("button", { name: "Open a closed panel here" }).click();
  await page.getByRole("menuitem", { name: "Look" }).click();
  await expect(page.getByTestId("look-panel")).toBeVisible();
  const layout = await topic<Layout>(page, "layout");
  expect(stacks(layout.dock.root)).toContainEqual(["files", "frames", "survey", "tasks", "metrics", "keys", "settings", "look"]);

  await page.waitForFunction(() => (window.localStorage.getItem("alidian-settings") ?? "").includes('"settings","look"'));
  await ready(page, true);
  expect((await topic<Layout>(page, "layout")).dock).toEqual(layout.dock);
});

test("a command takes the next key pressed, from the Keys panel", async ({ page }) => {
  await open(page);
  await page.getByTestId("tab-keys").click();
  const keys = page.getByTestId("keys-panel");
  await keys.getByLabel("Find a command").fill("angle");
  await expect(keys.getByRole("button", { name: "Give “Measure an angle” a key" })).toBeVisible();
  await expect(keys.getByRole("button", { name: /Give “Measure a distance”/ })).toHaveCount(0);
  await keys.getByRole("button", { name: "Give “Measure an angle” a key" }).click();
  await expect(keys.getByTestId("keys-hint")).toBeVisible();
  await page.keyboard.press("q");
  await expect(keys.getByRole("button", { name: "Take Q from “Measure an angle”" })).toBeVisible();
  await expect(page.getByTestId("message")).toContainText("Q now runs");

  // The new key works at once, and is kept.
  await page.getByTestId("stage").hover();
  await page.keyboard.press("q");
  expect((await topic<{ tool: string }>(page, "measure")).tool).toBe("measure.angle");
  await page.waitForFunction(() => (window.localStorage.getItem("alidian-settings") ?? "").includes("measure.angle"));
  await ready(page, true);
  const commands = await topic<Array<{ id: string; keys: string[] }>>(page, "commands");
  expect(commands.find((c) => c.id === "measure.angle")?.keys).toEqual(["Q"]);
});

test("the toolbar picks up tools, shows the one in hand, and names its keys", async ({ page }) => {
  await open(page);
  const bar = page.getByTestId("toolbar");
  await expect(bar).toBeVisible();
  const distance = bar.getByRole("button", { name: "Measure a distance" });
  await expect(distance).toHaveAttribute("title", /D$/);
  await expect(bar.getByRole("button", { name: "Put the tool down" })).toHaveAttribute("aria-pressed", "true");
  await distance.click();
  await expect(distance).toHaveAttribute("aria-pressed", "true");
  expect((await topic<{ tool: string }>(page, "measure")).tool).toBe("measure.distance");
  await page.keyboard.press("Escape");
  await expect(distance).toHaveAttribute("aria-pressed", "false");
  // Every tool has a glyph drawn.
  const paths = await bar.locator("path").evaluateAll((list) => list.map((p) => (p as SVGPathElement).getTotalLength()));
  expect(paths.length).toBeGreaterThanOrEqual(15);
  expect(paths.every((length) => length > 10)).toBe(true);
});

test("tabs keep their whole names: where they do not all fit the strip scrolls by its arrows and keeps the tab in front in sight", async ({ page }) => {
  await open(page);
  const arrows = (tab: string) => page.locator("section", { has: page.getByTestId(`tab-${tab}`) }).getByRole("button", { name: /^Show the tabs to the (left|right)$/ });
  // A stack whose tabs fit has no arrows; one with more tabs than it holds has both.
  await expect(page.getByTestId("tab-measure")).toBeVisible();
  await expect(arrows("files")).toHaveCount(2);
  await expect(arrows("measure")).toHaveCount(0);

  // Every panel as a tab of one stack: more titles than its width holds.
  const layout = await topic<Layout>(page, "layout");
  const all = stacks(layout.dock.root);
  const home = all.find((s) => s.includes("look"))!;
  const moved = all.flat().filter((p) => !home.includes(p));
  for (const panel of moved) await run(page, "layout.move", { panel, target: "look", side: "tab" });
  const strip = page.getByRole("tablist").filter({ has: page.getByTestId("tab-look") });
  const tabs = strip.getByRole("tab");
  // Every panel has landed in the one stack (none is left in a stack of its own, with arrows of its own).
  await expect.poll(() => tabs.count()).toBe(all.flat().length);
  const [left, right] = [page.getByRole("button", { name: "Show the tabs to the left" }), page.getByRole("button", { name: "Show the tabs to the right" })];
  await expect(left).toBeVisible();
  await expect(right).toBeVisible();
  // No title is cut short or runs onto a second line.
  const cut = await tabs.evaluateAll((els) => els.filter((el) => el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1).map((el) => el.textContent));
  expect(cut).toEqual([]);

  // The panel moved last is in front, at the far end: its tab is in sight and there is no further to go.
  const last = page.getByTestId(`tab-${moved[moved.length - 1]}`);
  await expect(last).toHaveAttribute("aria-selected", "true");
  await expect(last).toBeInViewport({ ratio: 1 });
  await expect(right).toHaveAttribute("aria-disabled", "true");
  await expect(page.getByTestId("tab-look")).not.toBeInViewport();
  await strip.screenshot({ path: test.info().outputPath("tabs.png") });

  // The left arrow goes back through them to the first. Each step is read
  // once the strip has stopped scrolling (a smooth scroll can outlast a fixed wait).
  const settled = async () => {
    let last = -1;
    for (let i = 0; i < 40; i++) {
      const now = await strip.evaluate((el) => el.scrollLeft);
      if (now === last) return;
      last = now;
      await page.waitForTimeout(100);
    }
  };
  for (let i = 0; i < 12 && (await left.getAttribute("aria-disabled")) !== "true"; i++) {
    await left.click();
    await settled();
  }
  await expect(page.getByTestId("tab-look")).toBeInViewport({ ratio: 1 });
  await expect(left).toHaveAttribute("aria-disabled", "true");
  await expect(right).toHaveAttribute("aria-disabled", "false");
  await expect(last).not.toBeInViewport();

  // A panel brought to the front from elsewhere brings its tab into sight.
  await page.getByTestId("tab-look").click();
  await expect(page.getByTestId("tab-look")).toHaveAttribute("aria-selected", "true");
  await run(page, "layout.activate", { panel: moved[moved.length - 1] });
  await expect(last).toBeInViewport({ ratio: 1 });
  // With a panel closed, the button that opens it again has its place at the end, beside the arrows.
  await run(page, "layout.close", { panel: "look" });
  await expect(page.getByRole("button", { name: "Open a closed panel here" })).toBeInViewport({ ratio: 1 });
  await expect(right).toBeInViewport({ ratio: 1 });
});
