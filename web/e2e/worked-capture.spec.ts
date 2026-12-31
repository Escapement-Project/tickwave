// Channels worked out from others while a capture is shaped on the Open page, where that meets the rest
// of it: one removed is a step of Undo and in nothing the page writes, one can't be saved without what it
// is worked out from, a unit typed later shows what Save makes of it, and a merge taken apart leaves one
// made on a finished recording still to save.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { about, entry, fromName } from "./corner.ts";
import { fromRow, openTimes, rowOrder } from "./menus.ts";
import { addNote } from "./note.ts";
import { details, noted, openList, rows } from "./shelf.ts";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const PULSES = 20;

let dir = "";
const at = (name: string) => join(dir, name);
const command = (...args: string[]) => execFileSync(...tickwaveCommand(...args), { cwd: REPO, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "worked-capture-"));
  // V has `PULSES` pulses of 3.3 V, a sample each µs.
  const samples = Array.from({ length: PULSES * 100 }, (_, i) => `${i},${i % 100 < 50 ? "0" : "3.3"},${i % 2 ? "1.5" : "1.6"}`);
  writeFileSync(at("scope.csv"), ["Time [us],V (V),REF (V)", ...samples].join("\n"));
  command("convert", "csv", at("scope.csv"), "-o", at("made.tickwave"));
  command("convert", "csv", at("scope.csv"), "--unit", "V=mV", "-o", at("milli.tickwave"));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const row = (page: Page, source: string) => page.locator(`.take-row[data-source="${source}"]`);
const undo = (page: Page) => page.keyboard.press("Control+z");
const redo = (page: Page) => page.keyboard.press("Control+Shift+Z");

async function open(page: Page, name: string): Promise<Locator> {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(at(name));
  await expect(viewOf(page)).toBeVisible({ timeout: 30_000 });
  await settled(viewOf(page));
  return viewOf(page);
}

/** The sheet at `+ Row` for a channel of the kind `make`. */
async function sheet(page: Page, make: string): Promise<Locator> {
  await fromRow(viewOf(page), "A channel worked out from others…");
  const form = page.locator("#derive");
  await form.getByRole("button", { name: make }).click();
  return form;
}

/** Adds from there what the sheet asks for, named `as`. */
async function put(page: Page, form: Locator, as: string): Promise<void> {
  await form.getByLabel("Name").fill(as);
  await form.getByRole("button", { name: "Add the row" }).click();
  await expect(form).toBeHidden({ timeout: 20_000 });
  await expect(row(page, as)).toBeVisible({ timeout: 20_000 });
  await settled(viewOf(page));
}

/** Adds a digital channel on `from`, at the levels offered. */
async function digital(page: Page, from: string, as: string): Promise<void> {
  const asked = await sheet(page, "Digital");
  await asked.getByRole("combobox", { name: "From" }).selectOption({ label: from });
  await asked.getByRole("button", { name: "Set its levels" }).click();
  const form = viewOf(page).getByRole("group", { name: `Digital from ${from}` });
  await expect(form.getByRole("status")).toHaveText(/^\d/);
  await form.getByLabel("Name").fill(as);
  await form.getByRole("button", { name: "Add the row" }).click();
  await expect(form).toHaveCount(0, { timeout: 20_000 });
  await settled(viewOf(page));
}

/** Adds the current that a sensor on V measures, 100 mV for each milliamp. */
async function current(page: Page, as: string): Promise<void> {
  const form = await sheet(page, "Current");
  await form.getByLabel("Sensor").selectOption({ label: "V" });
  await form.getByRole("button", { name: "By what its output stands for" }).click();
  await form.getByLabel("Its output").fill("100 mV");
  await form.getByLabel("is a reading of").fill("1 mA");
  await put(page, form, as);
}

async function remove(page: Page, channel: string): Promise<void> {
  await openTimes(page, channel);
  await page.locator("#channel").getByRole("button", { name: `Remove ${channel}` }).click();
  await expect(row(page, channel)).toHaveCount(0);
}

async function type(page: Page, field: string, what: string, then = "Enter"): Promise<void> {
  const f = page.getByLabel(field, { exact: true });
  await f.fill(what);
  await f.press(then);
}

/** Save pressed, and what the command line says of the channels it writes. */
async function saved(page: Page, name: string): Promise<string> {
  const [d] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  await d.saveAs(at(name));
  return command("info", at(name)).split("\n").filter((l) => / (analog|digital|derived), /.test(l)).join("\n");
}

/** What Undo says it takes back. */
async function back(page: Page): Promise<string | null> {
  await about(page);
  const e = entry(page, /^Undo/);
  const says = (await e.isDisabled()) ? null : await e.locator("span:not(.more)").first().textContent();
  await page.keyboard.press("Escape");
  return says;
}

test("one removed is said with an Undo that brings all of it back in its place, and Redo takes it off again", async ({ page }) => {
  const view = await open(page, "scope.csv");
  await digital(page, "V", "RX");
  const edges = row(page, "RX").locator(".says");
  await expect(edges).toHaveText(`${2 * PULSES - 1} edges`);
  await type(page, "Name for RX", "reset");
  await remove(page, "RX");
  const said = view.locator(".hint.shown");
  await expect(said).toHaveText("Removed: resetUndo");
  expect(await rowOrder(page)).toEqual(["V", "REF"]);
  // Another step after it, by whose rows it isn't there.
  await type(page, "Name for REF", "half");
  await view.locator(".plot").focus();
  await undo(page);
  await expect(page.getByLabel("Name for REF", { exact: true })).toHaveValue("");
  expect(await rowOrder(page)).toEqual(["V", "REF"]);
  expect(await back(page)).toBe("Undo: channel removed");
  await view.locator(".plot").focus();
  await undo(page);
  await expect.poll(() => rowOrder(page)).toEqual(["V", "RX", "REF"]);
  await expect(page.getByLabel("Name for RX", { exact: true })).toHaveValue("reset");
  await expect(edges).toHaveText(`${2 * PULSES - 1} edges`);
  await openTimes(page, "RX");
  await expect(page.locator("#channel")).toContainText(/from V: high from 2\.\d+\s?V, low from 1\.\d+\s?V/);
  await page.keyboard.press("Escape");
  expect(await back(page)).toBe("Undo: channel renamed");
  await view.locator(".plot").focus();
  await redo(page);
  await expect.poll(() => rowOrder(page)).toEqual(["V", "REF"]);
  await undo(page);
  await expect.poll(() => rowOrder(page)).toEqual(["V", "RX", "REF"]);
  expect(await saved(page, "back.tickwave")).toMatch(/^ {2}reset +digital, 39 edges, from V/m);
});

test("those removed are in no merge, nor in the capture left alone after it, nor in what Save writes", async ({ page }) => {
  test.setTimeout(120_000);
  const view = await open(page, "scope.csv");
  await current(page, "I");
  await digital(page, "V", "RX");
  await remove(page, "RX");
  await remove(page, "I");
  await page.locator("#add-files").setInputFiles(at("made.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  await settled(view);
  expect(await rowOrder(page)).toEqual(["V", "REF", "made/V", "made/REF"]);
  // A merge shows those worked out from others with no row of the page's.
  expect(await view.getAttribute("channels")).not.toMatch(/\b(RX|I)\b/);
  expect(await saved(page, "merge.tickwave")).not.toMatch(/^ {2}(RX|I) /m);
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await fromName(page, "Shape again");
  await page.getByRole("button", { name: "Remove made.tickwave" }).click();
  await expect(page.locator(".take-head")).toHaveCount(0);
  await expect.poll(() => rowOrder(page)).toEqual(["V", "REF"]);
  await settled(view);
  expect(await saved(page, "alone.tickwave")).not.toMatch(/^ {2}(RX|I) /m);
});

test("one whose trace is left out isn't saved, and Save says what to take", async ({ page }) => {
  await open(page, "scope.csv");
  await digital(page, "V", "RX");
  await type(page, "Name for V", "VBUS");
  await page.getByLabel("Take V", { exact: true }).uncheck();
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toContainText("RX is worked out from VBUS: take VBUS too.");
  await expect(page.locator("#running")).toBeHidden();
  await page.getByLabel("Take V", { exact: true }).check();
  expect(await saved(page, "taken.tickwave")).toMatch(/^ {2}RX +digital/m);
});

test("a unit typed later shows in a sensor's row and what is on it as Save writes them, and leaves a trace's own edges", async ({ page }) => {
  test.setTimeout(120_000);
  const view = await open(page, "scope.csv");
  await digital(page, "V", "RX");
  await current(page, "I");
  await digital(page, "I", "on");
  const says = (source: string) => row(page, source).locator(".says");
  await expect(says("RX")).toHaveText(`${2 * PULSES - 1} edges`);
  await expect(says("on")).toHaveText(`${2 * PULSES - 1} edges`);
  await type(page, "Unit for V", "mV");
  // 3.3 mV over 100 mV a milliamp stays under the levels.
  await expect(says("on")).toHaveText("still", { timeout: 20_000 });
  await expect(says("RX")).toHaveText(`${2 * PULSES - 1} edges`);
  await settled(view);
  // The reader is in the field that Enter went on to.
  await expect(row(page, "I").locator("input.name")).toBeFocused();
  const written = await saved(page, "unit.tickwave");
  expect(written).toMatch(/^ {2}on +digital, 0 edges/m);
  expect(written).toMatch(/^ {2}RX +digital, 39 edges, from V: high from 2\.\d+ mV/m);
});

test("a unit typed later is a step: Undo has the sensor's row as it was, and then what was done before", async ({ page }) => {
  test.setTimeout(120_000);
  const view = await open(page, "scope.csv");
  await current(page, "I");
  await digital(page, "I", "on");
  await digital(page, "I", "RX");
  const says = (source: string) => row(page, source).locator(".says");
  const pulses = `${2 * PULSES - 1} edges`;
  await expect(says("RX")).toHaveText(pulses);
  await addNote(view, "Before the unit");
  await openList(view, "notes");
  await rows(view).first().click();
  await details(view).getByRole("button", { name: "Remove the note", exact: true }).click();
  await details(view).getByRole("button", { name: "Remove it", exact: true }).click();
  await expect(noted(view)).toHaveText("0");
  await remove(page, "RX");
  await type(page, "Unit for V", "mV");
  await expect(says("on")).toHaveText("still", { timeout: 20_000 });
  const turn = async (press: (page: Page) => Promise<void>) => {
    await settled(view);
    await view.locator(".plot").focus();
    await press(page);
  };
  expect(await back(page)).toBe("Undo: unit changed");
  await turn(undo);
  await expect(says("on")).toHaveText(pulses, { timeout: 20_000 });
  await expect(page.getByLabel("Unit for V", { exact: true })).toHaveValue("V");
  await turn(undo);
  await expect(says("RX")).toHaveText(pulses);
  await turn(undo);
  await expect(noted(view)).toHaveText("1");
  await turn(undo);
  await expect(noted(view)).toHaveText("0");
  for (let k = 0; k < 4; k++) await turn(redo);
  await expect(says("on")).toHaveText("still", { timeout: 20_000 });
  await expect(noted(view)).toHaveText("0");
  await expect(row(page, "RX")).toHaveCount(0);
  await expect(page.locator("#problem")).toBeHidden();
  await settled(view);
  const written = await saved(page, "steps.tickwave");
  expect(written).toMatch(/^ {2}on +digital, 0 edges/m);
  expect(written).not.toMatch(/^ {2}RX /m);
});

test("a unit from another recording's setup, or typed in a merge since taken apart, is one typed later too", async ({ page }) => {
  test.setTimeout(120_000);
  const view = await open(page, "scope.csv");
  await current(page, "I");
  await digital(page, "I", "on");
  const says = row(page, "on").locator(".says");
  await expect(says).toHaveText(`${2 * PULSES - 1} edges`);
  await page.locator("#setup-files").setInputFiles(at("milli.tickwave"));
  await expect(page.getByLabel("Unit for V", { exact: true })).toHaveValue("mV");
  await expect(says).toHaveText("still", { timeout: 20_000 });
  await settled(view);
  await page.locator("#add-files").setInputFiles(at("made.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  await settled(view);
  await type(page, "Unit for V", "V");
  await page.getByRole("button", { name: "Remove made.tickwave" }).click();
  await expect(page.locator(".take-head")).toHaveCount(0);
  await expect(says).toHaveText(`${2 * PULSES - 1} edges`, { timeout: 20_000 });
  await settled(view);
  expect(await saved(page, "apart.tickwave")).toMatch(/^ {2}on +digital, 39 edges/m);
});

test("a unit that a difference can't take is refused as it is typed, and with the other's it goes on", async ({ page }) => {
  const view = await open(page, "scope.csv");
  const form = await sheet(page, "Difference");
  await form.getByRole("combobox").nth(0).selectOption({ label: "V" });
  await form.getByRole("combobox").nth(1).selectOption({ label: "REF" });
  await put(page, form, "D");
  await type(page, "Unit for V", "mV");
  await expect(page.locator("#problem")).toContainText('D: a difference is of two channels in one unit, and V is in "mV", REF in "V"');
  await expect(page.getByLabel("Unit for V", { exact: true })).toHaveValue("mV");
  await expect(row(page, "D").locator("input.name")).toBeFocused();
  await type(page, "Unit for REF", "mV", "Tab");
  await expect(row(page, "D").locator(".unit")).toHaveText("mV", { timeout: 20_000 });
  await expect(page.locator("#problem")).toBeHidden();
  await settled(view);
  expect(await saved(page, "difference.tickwave")).toMatch(/^ {2}D +derived, V − REF in mV$/m);
});

test("one made on a finished recording without notes is still to save once a merge is taken apart, and asked about", async ({ page }) => {
  const asked: string[] = [];
  page.on("dialog", (d) => {
    asked.push(d.message());
    void d.dismiss();
  });
  const view = await open(page, "made.tickwave");
  await digital(page, "V", "RX");
  await expect(page.locator("#save")).toBeVisible();
  await page.locator("#add-files").setInputFiles(at("scope.csv"));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  await page.getByRole("button", { name: "Remove made.tickwave" }).click();
  await expect.poll(() => asked).toEqual(["The channels have changes that aren't saved. Take made.tickwave out and lose them?"]);
  await expect(page.locator(".take-head")).toHaveCount(2);
  await page.getByRole("button", { name: "Remove scope.csv" }).click();
  await expect(view).not.toHaveAttribute("shaping");
  await settled(view);
  await expect(page.locator("#save")).toBeVisible();
  expect(await saved(page, "still.tickwave")).toMatch(/^ {2}RX +digital, 39 edges, from V/m);
  await expect(page.locator("#save")).toBeHidden();
});
