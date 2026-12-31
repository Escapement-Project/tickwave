// Several analog channels in one row, as a reader puts them there on the Open page: by the grip, by a row's
// sheet and its menu, each with its own line and scale, and taken apart again. The tables that come of it
// are testdata/view/one-row.json's, which web/test and the present crate run; here the recording is
// overlaid.tickwave, without its sidecar: V5, V3 and V1 in volts, I in amps, P in watts, and EN, digital.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";
import { sending } from "./corner.ts";
import { rowSheet } from "./menus.ts";
import { addNote } from "./note.ts";
import { rowMiddle, rowNames } from "./rows.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const ALL = ["V5", "V3", "V1", "I", "EN", "P"];
type Viewer = { settled(): Promise<void>; readonly annotationsText: string | null };

let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "one-row-"));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).settled());
/** The sidecar's `[[overlay]]` tables, as the page has them. */
const overlays = (view: Locator) => view.evaluate((v) => ((v as unknown as Viewer).annotationsText ?? "").split(/\n(?=\[)/).filter((t) => t.startsWith("[[overlay]]")).map((t) => t.trim().split("\n").slice(1).join(" ")));

async function open(page: Page, file = join(REPO, "web/fixtures/overlaid.tickwave")): Promise<Locator> {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(file);
  const view = page.locator("#stage tickwave-view");
  await settled(view);
  return view;
}

/** A right click on the plot `y` down it, whose menu has `n` entries about sharing a row. */
async function offers(page: Page, view: Locator, y: number, n: number): Promise<void> {
  const plot = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(plot.x + 700, plot.y + y, { button: "right" });
  await expect(view.getByRole("menu")).toBeVisible();
  await expect(view.getByRole("menuitem", { name: /one row|of its own/ })).toHaveCount(n);
}

/** What the plot says of a change, with its Undo. */
const said = (view: Locator) => view.locator(".hint.shown");

/** Takes what `label` names from the sheet of row `row`. */
async function take(view: Locator, row: string, label: string): Promise<void> {
  await (await rowSheet(view, row)).getByRole("button", { name: label, exact: true }).click();
}

/** Takes hold of row `name`'s grip and moves it to `share` of the way down row `onto`. */
async function drag(page: Page, view: Locator, name: string, onto: string, share: number): Promise<void> {
  // Once it stands still.
  await view.getByRole("button", { name: `Move ${name}`, exact: true }).hover();
  const plot = (await view.locator(".plot").boundingBox())!;
  const size = Number(await view.getByRole("separator", { name: `Height of ${onto}`, exact: true }).getAttribute("aria-valuenow"));
  const y = plot.y + (await rowMiddle(view, onto)) + (share - 0.5) * size;
  await page.mouse.down();
  await page.mouse.move(plot.x + 11, y, { steps: 8 });
}

test("a row let go over the middle of another analog one shares it, which the plot says and takes back; nearer an edge it goes between", async ({ page }) => {
  const view = await open(page);
  const joining = view.locator(".joining");
  await drag(page, view, "I", "V1", 0.5);
  await expect(joining).toBeVisible();
  // Back over its own place it joins none.
  await page.keyboard.press("Escape");
  await expect(joining).toHaveCount(0);
  await page.mouse.up();
  expect(await rowNames(view)).toEqual(ALL);

  await drag(page, view, "I", "V1", 0.5);
  await page.mouse.up();
  await expect(said(view)).toContainText("I is in one row with V1");
  await expect.poll(() => rowNames(view)).toEqual(["V5", "V3", "V1 / I", "EN", "P"]);
  expect(await overlays(view)).toEqual(['scale = "own" traces = [{ channel = "V1" }, { channel = "I" }]']);
  await expect(page.locator("#save")).toBeVisible();
  await view.getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => rowNames(view)).toEqual(ALL);
  expect(await overlays(view)).toEqual([]);
  await expect(page.locator("#save")).toBeHidden();

  await drag(page, view, "I", "V1", 0.1);
  await expect(joining).toHaveCount(0);
  await page.mouse.up();
  await expect.poll(() => rowNames(view)).toEqual(["V5", "V3", "I", "V1", "EN", "P"]);
  expect(await overlays(view)).toEqual([]);
});

test("a digital row takes none, nor is one taken", async ({ page }) => {
  const view = await open(page);
  await drag(page, view, "P", "EN", 0.5);
  await expect(view.locator(".joining")).toHaveCount(0);
  await page.mouse.up();
  await drag(page, view, "EN", "V1", 0.5);
  await expect(view.locator(".joining")).toHaveCount(0);
  await page.mouse.up();
  expect(await overlays(view)).toEqual([]);
  await expect((await rowSheet(view, "EN")).getByRole("button", { name: /one row/ })).toHaveCount(0);
});

test("any number share a row: each has its name on a line of its own and a × that gives it its row back, and Save writes them", async ({ page }) => {
  const view = await open(page);
  await take(view, "V3", "Put it in one row with V5");
  await expect.poll(() => rowNames(view)).toEqual(["V5 / V3", "V1", "I", "EN", "P"]);
  await take(view, "V1", "Put it in one row with V5 / V3");
  await expect.poll(() => rowNames(view)).toEqual(["V5 / V3 / V1", "I", "EN", "P"]);
  expect(await overlays(view)).toEqual(['scale = "shared" traces = [{ channel = "V5" }, { channel = "V3" }, { channel = "V1" }]']);
  const names = view.locator(".trace-name");
  expect(await names.evaluateAll((all) => all.map((b) => b.ariaLabel))).toEqual(["V5", "V3", "V1"]);
  const tops = await names.evaluateAll((all) => all.map((b) => b.getBoundingClientRect().top));
  expect(new Set(tops.map(Math.round)).size).toBe(3);
  // The first is the row: it can't be taken out of it.
  await expect(view.locator(".trace-out")).toHaveCount(2);

  const [download] = await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
  const saved = join(dir, "shared.tickwave");
  await download.saveAs(saved);
  execFileSync(...tickwaveCommand("verify", saved), { cwd: REPO, stdio: "ignore" });
  expect(await rowNames(await open(page, saved))).toEqual(["V5 / V3 / V1", "I", "EN", "P"]);

  await view.getByRole("button", { name: "Give V3 a row of its own" }).click();
  await expect(said(view)).toContainText("V3 has a row of its own");
  await expect.poll(() => rowNames(view)).toEqual(["V5 / V1", "V3", "I", "EN", "P"]);
  await view.getByRole("button", { name: "Give V1 a row of its own" }).click();
  await expect.poll(() => rowNames(view)).toEqual(ALL);
  expect(await overlays(view)).toEqual([]);
});

test("of more than two with a scale each, the name pressed has its scale at the row's right, and the first keeps its own beside the row", async ({ page }) => {
  const view = await open(page);
  await take(view, "I", "Put it in one row with V1");
  await expect.poll(() => rowNames(view)).toContain("V1 / I");
  // Of two, the second's is always there, and its name opens the sheet as any other does.
  await expect(view.locator(".trace-name[aria-pressed]")).toHaveCount(0);
  await take(view, "P", "Put it in one row with V1 / I");
  await expect.poll(() => rowNames(view)).toContain("V1 / I / P");
  const name = (n: string) => view.locator(`.trace-name[aria-label=${n}]`);
  await expect(name("V1")).not.toHaveAttribute("aria-pressed");
  await expect(name("I")).toHaveAttribute("aria-pressed", "true");
  await expect(name("P")).toHaveAttribute("aria-pressed", "false");
  await page.mouse.move(5, 5);
  const [row] = await view.locator(".trace-name").evaluateAll((all) => [all[0].getBoundingClientRect().top]);
  /** What the canvas has at the right of the row, where the scale stands. */
  const right = () => view.evaluate((v, top) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
    const [s, at] = [c.width / c.clientWidth, top - c.getBoundingClientRect().top];
    const { data } = c.getContext("2d")!.getImageData(c.width - 90 * s, Math.max(0, (at - 60) * s), 90 * s, 160 * s);
    return data.reduce((h, x) => (Math.imul(h, 31) + x) | 0, 0);
  }, row);
  await settled(view);
  const was = await right();
  await name("P").click();
  await expect(name("P")).toHaveAttribute("aria-pressed", "true");
  await expect(name("I")).toHaveAttribute("aria-pressed", "false");
  await settled(view);
  await page.mouse.move(5, 5);
  await expect.poll(right).not.toBe(was);
});

test("a row moved takes those that share it along, and one that comes out again stands after it", async ({ page }) => {
  const view = await open(page);
  await take(view, "V3", "Put it in one row with V5");
  await expect.poll(() => rowNames(view)).toEqual(["V5 / V3", "V1", "I", "EN", "P"]);
  for (let k = 0; k < 2; k++) await view.getByRole("button", { name: "Move V5 / V3", exact: true }).press("ArrowDown");
  await expect.poll(() => rowNames(view)).toEqual(["V1", "I", "V5 / V3", "EN", "P"]);
  await view.getByRole("button", { name: "Give V3 a row of its own" }).click();
  await expect.poll(() => rowNames(view)).toEqual(["V1", "I", "V5", "V3", "EN", "P"]);
});

test("its height stays with a row as another is taken apart", async ({ page }) => {
  const view = await open(page);
  await take(view, "V3", "Put it in one row with V5");
  await expect.poll(() => rowNames(view)).toContain("V5 / V3");
  await take(view, "P", "Put it in one row with I");
  await expect.poll(() => rowNames(view)).toEqual(["V5 / V3", "V1", "I / P", "EN"]);
  const height = view.getByRole("separator", { name: "Height of I / P", exact: true });
  await height.press("Home");
  await expect(height).toHaveAttribute("aria-valuenow", "44");
  await view.getByRole("button", { name: "Give V3 a row of its own" }).click();
  await expect.poll(() => rowNames(view)).toEqual(["V5", "V3", "V1", "I / P", "EN"]);
  await expect(height).toHaveAttribute("aria-valuenow", "44");
});

test("what was changed since goes back first, and then the row, with the line that said so gone", async ({ page }) => {
  const view = await open(page);
  await take(view, "V3", "Put it in one row with V5");
  await expect.poll(() => rowNames(view)).toContain("V5 / V3");
  await addNote(view, "The load comes on");
  await expect(said(view)).toHaveCount(0);
  const file = () => view.evaluate((v) => (v as unknown as Viewer).annotationsText);
  expect(await file()).toContain("The load comes on");
  await page.keyboard.press("Control+z");
  await expect.poll(file).not.toContain("The load comes on");
  expect(await rowNames(view)).toContain("V5 / V3");
  await page.keyboard.press("Control+z");
  await expect.poll(() => rowNames(view)).toEqual(ALL);
});

test("by its address, the link says that joined rows don't go along", async ({ page }) => {
  await page.goto("/dist/site/open.html?src=../../fixtures/overlaid.tickwave");
  const view = page.locator("#stage tickwave-view");
  await settled(view);
  await take(view, "V3", "Put it in one row with V5");
  await expect.poll(() => rowNames(view)).toContain("V5 / V3");
  await sending(page);
  await expect(page.locator("#link-says")).toHaveText("Your joined rows don't go along");
});

test("a view in a page's text has the lines and the scales, and nothing to join or to take out", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&src=fixtures/overlaid.bundle.tickwave");
  const view = page.locator("#v");
  await settled(view);
  await expect(view.locator(".trace-name, .trace-out")).toHaveCount(0);
  // Its rails have a label of their own, over their names.
  expect((await rowNames(view))[0]).toBe("Rails");
});

test("a merge that isn't saved has no rows to share", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(REPO, "web/fixtures/overlaid.tickwave"));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(join(REPO, "web/fixtures/energy.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2);
  const view = page.locator("tickwave-view");
  await settled(view);
  const [row, plot] = [await page.locator('.take-row[data-source="V3"]').boundingBox(), await view.locator(".plot").boundingBox()];
  await offers(page, view, row!.y + row!.height / 2 - plot!.y, 0);
});

test("a right click on a row offers what its sheet does", async ({ page }) => {
  const view = await open(page);
  await offers(page, view, await rowMiddle(view, "V3"), 2);
  await view.getByRole("menuitem", { name: "Put it in one row with V1" }).click();
  await expect.poll(() => rowNames(view)).toEqual(["V5", "V1 / V3", "I", "EN", "P"]);
  await offers(page, view, await rowMiddle(view, "V1 / V3"), 3);
  await view.getByRole("menuitem", { name: "Give V3 a row of its own" }).click();
  await expect.poll(() => rowNames(view)).toEqual(ALL);
});

test.describe("a phone", () => {
  test.use({ viewport: { width: 390, height: 760 }, hasTouch: true });

  test("the names stand in the line over the row, and its sheet takes one out", async ({ page }) => {
    const view = await open(page);
    await take(view, "V3", "Put it in one row with V5");
    await expect.poll(() => rowNames(view)).toContain("V5 / V3");
    await take(view, "V5 / V3", "Give V3 a row of its own");
    await expect.poll(() => rowNames(view)).toEqual(ALL);
  });
});
