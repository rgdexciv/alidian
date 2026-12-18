import { expect, test, type Page } from "@playwright/test";
import { csvSlope, lasHills } from "./files";
import { picture, pixel, ready, stats, topic } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

async function still(page: Page) {
  await expect
    .poll(
      async () => {
        const a = await stats(page);
        await page.waitForTimeout(200);
        const b = await stats(page);
        return a.total > 0 && a.points > 0 && a.points === b.points && a.loaded === b.loaded;
      },
      { timeout: 60_000 },
    )
    .toBe(true);
}

async function open(page: Page, name: string, buffer: Buffer) {
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name, mimeType: "application/octet-stream", buffer });
  await still(page);
}

interface Look {
  mode: string;
  ramp: string;
  ramps: Array<{ name: string; builtin: boolean }>;
  range: { min: number; max: number; auto: boolean; unit: string };
  edl: number;
  adaptive: boolean;
  theme: string;
}

test("each way of colouring gives a different picture", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await open(page, "hills.las", lasHills(60_000));
  const panel = page.getByTestId("look-panel");
  await expect(panel.getByRole("radio", { name: "True colour" })).toHaveAttribute("aria-checked", "true");
  const seen = new Set([await picture(page)]);
  for (const name of ["Intensity", "Height", "Class", "Distance", "One colour"]) {
    await panel.getByRole("radio", { name }).click();
    await expect(panel.getByRole("radio", { name })).toHaveAttribute("aria-checked", "true");
    seen.add(await picture(page));
  }
  expect(seen.size).toBe(6);
  expect(errors).toEqual([]);
});

test("a way of colouring the cloud cannot show is switched off", async ({ page }) => {
  await open(page, "slope.csv", csvSlope(4_000));
  const panel = page.getByTestId("look-panel");
  await expect(panel.getByRole("radio", { name: "True colour" })).toBeDisabled();
  await expect(panel.getByRole("radio", { name: "Class" })).toBeDisabled();
  await expect(panel.getByRole("radio", { name: "Intensity" })).toHaveAttribute("aria-checked", "true");
  await expect(panel.getByRole("radio", { name: "Height" })).toBeEnabled();
});

test("the ramp and its range change the picture, and Auto gives the range back", async ({ page }) => {
  await open(page, "hills.las", lasHills(60_000));
  const panel = page.getByTestId("look-panel");
  await panel.getByRole("radio", { name: "Height" }).click();
  const first = await picture(page);
  await panel.getByLabel("Colour ramp", { exact: true }).selectOption("Heat");
  expect((await topic<Look>(page, "look")).ramp).toBe("Heat");
  const heat = await picture(page);
  expect(heat).not.toBe(first);

  const auto = (await topic<Look>(page, "look")).range;
  expect(auto.auto).toBe(true);
  expect(auto.unit).toBe("m");
  expect(auto.max).toBeGreaterThan(auto.min);
  await panel.getByLabel("Range to").fill("0");
  await panel.getByLabel("Range to").press("Enter");
  const narrowed = await topic<Look>(page, "look");
  expect(narrowed.range).toMatchObject({ max: 0, auto: false });
  expect(await picture(page)).not.toBe(heat);
  await panel.getByRole("button", { name: "Auto" }).click();
  expect((await topic<Look>(page, "look")).range.auto).toBe(true);
  expect(await picture(page)).toBe(heat);
});

test("depth shading, point size and gap filling change the picture", async ({ page }) => {
  await open(page, "hills.las", lasHills(60_000));
  const panel = page.getByTestId("look-panel");
  const shaded = await picture(page);
  await panel.getByLabel("Depth shading").fill("0");
  expect((await topic<Look>(page, "look")).edl).toBe(0);
  const flat = await picture(page);
  expect(flat).not.toBe(shaded);

  await panel.getByLabel("Point size").fill("6");
  expect((await topic<{ point_px: number }>(page, "view")).point_px).toBe(6);
  expect(await picture(page)).not.toBe(flat);

  await panel.getByRole("switch", { name: "Fill the gaps between points" }).click();
  expect((await topic<Look>(page, "look")).adaptive).toBe(false);
  await page.keyboard.press("e");
  expect((await topic<Look>(page, "look")).edl).toBeGreaterThan(0);
});

test("the light theme changes the page and the view, and is remembered", async ({ page }) => {
  await open(page, "hills.las", lasHills(20_000));
  expect(await pixel(page, 0.02, 0.5)).toEqual([11, 13, 16]);
  await page.getByTestId("look-panel").getByRole("radio", { name: "light" }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  expect(await pixel(page, 0.02, 0.5)).toEqual([236, 238, 241]);
  await page.waitForFunction(() => (window.localStorage.getItem("alidian-settings") ?? "").includes('"light"'));
  await ready(page, true);
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  expect(await pixel(page, 0.02, 0.5)).toEqual([236, 238, 241]);
});

test("a ramp of one's own can be made, used, kept and deleted", async ({ page }) => {
  await open(page, "hills.las", lasHills(30_000));
  const panel = page.getByTestId("look-panel");
  await panel.getByRole("radio", { name: "Height" }).click();
  const before = await picture(page);
  // Edit a copy of the ramp in use: name it, recolour its first stop, save.
  await panel.getByRole("button", { name: "Edit the colour ramp" }).click();
  const editor = panel.getByTestId("ramp-editor");
  await expect(editor.getByLabel("Ramp name")).toHaveValue("Spectrum copy");
  await editor.getByLabel("Ramp name").fill("Site");
  await editor.getByLabel("Ramp name").press("Enter");
  await editor.getByLabel("Colour of stop 1").fill("#ff0000");
  // The cloud shows the ramp while it is being edited.
  await expect.poll(() => picture(page)).not.toBe(before);
  await editor.getByRole("button", { name: "Save ramp" }).click();
  await expect(panel.getByTestId("ramp-editor")).toHaveCount(0);
  const look = await topic<Look>(page, "look");
  expect(look.ramp).toBe("Site");
  expect(look.ramps.find((r) => r.name === "Site")?.builtin).toBe(false);
  await expect(panel.getByLabel("Colour ramp", { exact: true })).toHaveValue("Site");
  expect(await picture(page)).not.toBe(before);

  // A built-in name is refused, with the reason on the status line.
  await run(page, "ramp.save", { name: "Heat", stops: [[0, [1, 1, 1]]] }).catch(() => {});
  await expect(page.getByTestId("message")).toContainText("built-in ramp");

  await page.waitForFunction(() => (window.localStorage.getItem("alidian-settings") ?? "").includes("Site"));
  await ready(page, true);
  expect((await topic<Look>(page, "look")).ramps.some((r) => r.name === "Site")).toBe(true);
  await run(page, "ramp.delete", { name: "Site" });
  expect((await topic<Look>(page, "look")).ramps.some((r) => r.name === "Site")).toBe(false);
});
