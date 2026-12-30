// Channels worked out from others in a recording that is saved, on the Open page: one added or taken
// out makes another recording, which takes its place with the view as it stood, for Save to write.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fromName } from "./corner.ts";
import { notesBeside } from "./lists.ts";
import { addingRow, fromPageMenu, fromRow, rowSheet } from "./menus.ts";
import { addNote, channel, label, noteButton, press, put, spread } from "./note.ts";
import { rowNames } from "./rows.ts";
import { noted } from "./shelf.ts";
import { tickwaveCommand } from "../test/cli.ts";

const PAGE = "/dist/site/open.html";
const REPO = new URL("../..", import.meta.url).pathname;
const RAILS = ["fixtures/overlaid.tickwave", "fixtures/overlaid.annotations.toml"];
const ENERGY = "fixtures/energy.tickwave";
const ADDING = "A channel worked out from others…";
const TAKE_OUT = "Take it out";

let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "worked-"));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const form = (page: Page) => page.locator("#derive");
const save = (page: Page) => page.locator("#save");
const stands = (view: Locator) => view.evaluate((v) => {
  const { window, cursors } = v as unknown as { window: unknown; cursors: unknown };
  return { window, cursors };
});

async function open(page: Page, files: string | string[]): Promise<Locator> {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(files);
  await settled(viewOf(page));
  return viewOf(page);
}

/** The view shows `rows`, of the recording that took the other's place. */
async function shows(view: Locator, rows: string[]): Promise<void> {
  await expect.poll(() => rowNames(view), { timeout: 20_000 }).toEqual(rows);
  await settled(view);
}

/** The form at `+ Row` filled for `make` of `from`, and the row added. */
async function add(page: Page, make: "Power" | "Difference", from: [string, string], as: string): Promise<void> {
  await fromRow(viewOf(page), ADDING);
  const f = form(page);
  await f.getByRole("button", { name: make }).click();
  for (const [i, channel] of from.entries()) await f.getByRole("combobox").nth(i).selectOption({ label: channel });
  await f.getByLabel("Name").fill(as);
  await f.getByRole("button", { name: "Add the row" }).click();
  await expect(f).toBeHidden({ timeout: 20_000 });
  await expect.poll(() => rowNames(viewOf(page))).toContain(as);
  await settled(viewOf(page));
}

/** What the command line makes of what Save downloads. */
async function saved(page: Page, name: string): Promise<{ called: string; path: string; tickwave: (...args: string[]) => string }> {
  const [d] = await Promise.all([page.waitForEvent("download"), save(page).click()]);
  const path = join(dir, name);
  await d.saveAs(path);
  return { called: d.suggestedFilename(), path, tickwave: (...args) => execFileSync(...tickwaveCommand(...args, path), { cwd: REPO, encoding: "utf8" }) };
}

/** The notes of the recording at `path`, which it is read back with. */
const notesIn = (path: string) => JSON.parse(execFileSync(process.execPath, ["scripts/bundled.ts", path, "--notes"], { encoding: "utf8" })) as string[];

test("one added to a recording shows under what it's worked out from, all else as it stood, and Save writes it", async ({ page, browserName }) => {
  const view = await open(page, ENERGY);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(480_000, 960_000));
  await view.evaluate((v) => Object.assign(v, { selection: { start: 500_000, end: 600_000 } }));
  await (await rowSheet(view, "range")).getByRole("button", { name: "Hide it" }).click();
  await addNote(view, "here");
  const before = await stands(view);

  await fromRow(view, ADDING);
  const f = form(page);
  await f.getByRole("button", { name: "Power" }).click();
  await expect(f.getByLabel("Voltage").locator("option")).toHaveText(["V"]);
  await expect(f.getByRole("combobox", { name: "Current" }).locator("option")).toHaveText(["I"]);
  // P is a power already, so the name offered is another.
  await expect(f.getByLabel("Name")).toHaveValue("P 2");
  // What it comes to is drawn before it's added, in the figures it has and no more.
  await expect(f.locator(".out:not(.stale) .reach span").first()).toHaveText(/^[\d.]{4,5}\u00a0[mµ]?W$/, { timeout: 20_000 });
  await f.getByLabel("Name").fill("P");
  await f.getByRole("button", { name: "Add the row" }).click();
  await expect(f.getByRole("alert")).toHaveText("P: there are two channels by this name", { timeout: 20_000 });
  await f.getByLabel("Name").fill("Drawn");
  await f.getByRole("button", { name: "Add the row" }).click();
  await expect(f).toBeHidden({ timeout: 20_000 });

  await shows(view, ["V", "Drawn", "I", "under_range", "DIO0", "P"]);
  expect(await stands(view)).toEqual(before);
  await notesBeside(page);
  await expect(page.locator("#notes")).toContainText("here");
  const { called, path, tickwave } = await saved(page, `drawn-${browserName}.tickwave`);
  expect(called).toBe("energy.tickwave");
  expect(tickwave("info")).toMatch(/^ {2}Drawn +derived, V × I in W$/m);
  tickwave("verify");
  // Beside its generator's five.
  expect(notesIn(path)).toEqual([expect.stringContaining(": here"), ...[1, 2, 3, 4, 5].map((n) => expect.stringContaining(`: Marker ${n}`) as unknown)]);
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await expect(save(page)).toBeHidden();
});

test("one added to a recording whose file lists its rows has its row, and Save lists it", async ({ page, browserName }) => {
  const view = await open(page, ENERGY);
  await (await rowSheet(view, "range")).getByRole("button", { name: "Hide it" }).click();
  await addNote(view, "here");
  await saved(page, `listed-${browserName}.tickwave`);
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await add(page, "Power", ["V", "I"], "Drawn");
  await shows(view, ["V", "Drawn", "I", "under_range", "DIO0", "P"]);
  const { path } = await saved(page, `drawn-listed-${browserName}.tickwave`);
  const [hand] = (JSON.parse(execFileSync(process.execPath, ["scripts/bundled.ts", path], { encoding: "utf8" })) as string[]).filter((n) => n.endsWith(".toml"));
  expect(execFileSync(process.execPath, ["scripts/bundled.ts", path, hand], { encoding: "utf8" })).toContain('channels = ["V", "Drawn", "I", "under_range", "DIO0", "P"]');
});

test("one taken out comes back with Discard, and is out of the file once saved", async ({ page, browserName }) => {
  const view = await open(page, ENERGY);
  // One that is recorded can't go.
  await expect((await rowSheet(view, "V")).getByRole("button", { name: TAKE_OUT })).toHaveCount(0);
  await page.keyboard.press("Escape");
  const all = await rowNames(view);
  const out = async () => {
    await (await rowSheet(view, "P")).getByRole("button", { name: TAKE_OUT }).click();
    await shows(view, all.filter((n) => n !== "P"));
    await expect(save(page)).toBeVisible();
  };
  await out();
  page.once("dialog", (d) => {
    expect(d.message()).toBe("The channels have changes that aren't saved. Discard the changes and lose them?");
    void d.accept();
  });
  await fromPageMenu(page, "stage", "Discard the changes");
  await shows(view, all);
  await expect(save(page)).toBeHidden();
  await out();
  const { tickwave } = await saved(page, `without-${browserName}.tickwave`);
  expect(tickwave("info")).not.toMatch(/^ {2}P /m);
});

test("one in the order of the rows that Save kept can go", async ({ page, browserName }) => {
  await open(page, ENERGY);
  await add(page, "Power", ["V", "I"], "Drawn");
  const { path } = await saved(page, `kept-${browserName}.tickwave`);
  const view = await open(page, path);
  const all = await rowNames(view);
  await (await rowSheet(view, "Drawn")).getByRole("button", { name: TAKE_OUT }).click();
  await shows(view, all.filter((n) => n !== "Drawn"));
  await expect(page.locator("#problem")).toBeHidden();
});

test("one that the notes name stays, and why is said", async ({ page }) => {
  const view = await open(page, ENERGY);
  const all = await rowNames(view);
  await noteButton(view).click();
  await spread(view);
  await label(view).fill("The most it takes");
  await press(view, "more").click();
  await channel(view, "P").check();
  await put(view);
  await (await rowSheet(view, "P")).getByRole("button", { name: TAKE_OUT }).click();
  await expect(page.locator("#problem")).toContainText("P can't be taken out: the recording's notes still name P: ", { timeout: 20_000 });
  expect(await rowNames(view)).toEqual(all);
});

test("its sidecar's file goes into the recording that one is added to", async ({ page, browserName }) => {
  const view = await open(page, RAILS);
  const all = await rowNames(view);
  await add(page, "Difference", ["V5", "V3"], "Drop");
  expect((await rowNames(view)).filter((n) => n !== "Drop")).toEqual(all);
  const { path, tickwave } = await saved(page, `drop-${browserName}.tickwave`);
  expect(tickwave("info")).toMatch(/^ {2}Drop +derived, V5 − V3 in V$/m);
  expect(notesIn(path)).toEqual(["load-on: The load is on"]);
});

test("a recording by its address is the reader's own once one is added, and its address's again with Discard", async ({ page }) => {
  await page.goto(`${PAGE}?src=../../${ENERGY}`);
  const view = viewOf(page);
  await settled(view);
  const all = await rowNames(view);
  await add(page, "Power", ["V", "I"], "Drawn");
  expect(new URL(page.url()).search).toBe("");
  page.once("dialog", (d) => void d.accept());
  await fromPageMenu(page, "stage", "Discard the changes");
  await shows(view, all);
  expect(new URL(page.url()).searchParams.get("src")).toBe(`../../${ENERGY}`);
});

test("another isn't opened over one that no file has yet without asking", async ({ page }) => {
  await open(page, ENERGY);
  await add(page, "Power", ["V", "I"], "Drawn");
  let asked = "";
  page.once("dialog", (d) => {
    asked = d.message();
    void d.dismiss();
  });
  await fromName(page, "Open another…");
  await page.locator("#files").setInputFiles("fixtures/phased.tickwave");
  await expect.poll(() => asked).toBe("The channels have changes that aren't saved. Open another recording and lose them?");
});

test("a recording without a voltage or a current offers nothing to work out", async ({ page }) => {
  const rows = await addingRow(await open(page, "fixtures/identify-swd.tickwave"));
  await expect(rows.getByRole("button", { name: "Add a recording to this one…" })).toBeVisible();
  await expect(rows.getByRole("button", { name: ADDING })).toHaveCount(0);
});

test("typing finds the ways under + Row's list too, and Enter takes one where nothing in the list matches", async ({ page }) => {
  // Heard from the start: a chooser that opens as the listening begins is missed.
  page.on("filechooser", () => {});
  const view = await open(page, RAILS);
  const rows = await addingRow(view);
  const find = rows.locator("input.find");
  const ways = rows.locator(".entries button");
  await expect(rows.getByRole("option").first()).toBeVisible();
  const all = await ways.allTextContents();
  const none = rows.getByText("Nothing matches");

  await find.fill("zzqq");
  await expect(none).toBeVisible();
  await expect(rows.locator(".entries .lit")).toHaveCount(0);
  expect(await ways.allTextContents()).toEqual(all);

  // Both a decoder's and the module's: the decoder leads.
  await find.fill("de");
  await expect(rows.getByRole("option").first()).toHaveClass(/lit/);
  await expect(rows.locator(".entries .lit")).toHaveCount(0);

  await find.fill("module");
  await expect(rows.locator(".entries .lit")).toHaveText("A decoder from a module…");
  await expect(none).toHaveCount(0);
  expect(await ways.allTextContents()).toEqual(all);
  await Promise.all([page.waitForEvent("filechooser"), page.keyboard.press("Enter")]);

  // Pressed before the filter has answered.
  await find.fill("worked");
  await page.keyboard.press("Enter");
  await expect(form(page)).toBeVisible();
  await expect(rows).toBeHidden();
});

test("under tickwave open, a recording with a channel worked out is downloaded once and saved", async ({ page }) => {
  await page.goto(`${PAGE}?src=../../${ENERGY}&save=../../fixtures/energy.annotations.toml&local`);
  const view = viewOf(page);
  await settled(view);
  await add(page, "Power", ["V", "I"], "Drawn");
  await settled(view);
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await addNote(view, "Mine");
  const [saved] = await Promise.all([page.waitForEvent("download"), save(page).click()]);
  expect(saved.suggestedFilename()).toBe("energy.tickwave");
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await expect(save(page)).toBeHidden();
});

for (const by of ["a file", "its address"])
  test(`Discard after a channel is worked out on a recording by ${by} leaves the note saved before`, async ({ page }) => {
    page.on("dialog", (d) => void d.accept());
    if (by === "a file") await open(page, ENERGY);
    else await page.goto(`${PAGE}?src=../../${ENERGY}`);
    const view = viewOf(page);
    await settled(view);
    const its = Number(await noted(view).textContent());
    await view.locator(".plot").focus();
    await page.keyboard.press("Enter");
    await addNote(view, "Mine");
    await Promise.all([page.waitForEvent("download"), save(page).click()]);
    await expect(save(page)).toBeHidden();
    await add(page, "Power", ["V", "I"], "Drawn");
    await fromPageMenu(page, "stage", "Discard the changes");
    await expect.poll(() => rowNames(view)).not.toContain("Drawn");
    await expect(noted(view)).toHaveText(String(its + 1));
  });
