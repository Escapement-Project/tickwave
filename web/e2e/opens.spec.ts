// How a recording opens, saved with it from the Open page: the window, the rows' order and what is
// hidden, in its sidecar's [view] table. testdata/view/carry.json has the rule, for web/test.

import { test, expect, type Download, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { about, entry, fromName, saveAlone, sendFile } from "./corner.ts";
import { rowSheet } from "./menus.ts";
import { addNote } from "./note.ts";
import { rowNames } from "./rows.ts";

const PAGE = "/dist/site/open.html";
const ENERGY = "fixtures/energy.tickwave";
const IDENTIFY = "fixtures/identify-swd.tickwave";
/** A `[view]` table of its second millisecond. */
const MS = ['start = "1.000000 ms"', 'end = "2.000000 ms"'];
const OPENS = "Save how it opens";
/** energy.tickwave's rows, and its clock. */
const ROWS = ["V", "I", "range", "under_range", "DIO0", "P"];
const HZ = 96_000_000;
const ENERGY_ID = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326";

// A worker can come back to this file for more of its tests, each time with both hooks run.
let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "opens-"));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const shown = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const zoom = (view: Locator, start: number, end: number) => view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start, end]);
const grip = (view: Locator, name: string) => view.getByRole("button", { name: `Move ${name}`, exact: true });
const hide = async (view: Locator, name: string) => (await rowSheet(view, name)).getByRole("button", { name: "Hide it" }).click();

async function open(page: Page, file: string): Promise<Locator> {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(file);
  const view = viewOf(page);
  await settled(view);
  return view;
}

/** What `act` downloads: its name, and where it is kept. */
async function saved(page: Page, name: string, act: () => Promise<unknown>): Promise<{ called: string; path: string }> {
  const [d] = await Promise.all([page.waitForEvent("download"), act()]);
  const path = join(dir, name);
  await d.saveAs(path);
  return { called: d.suggestedFilename(), path };
}

/** The `[view]` table of a sidecar's text, each line; none where it has no table. */
const viewIn = (toml: string) => (toml.split("[view]\n")[1]?.split(/\n\n|\n\[/)[0].split("\n") ?? []).map((l) => l.trim()).filter(Boolean);
/** That of the sidecar the recording at `path` bundles. */
function storedIn(path: string): string[] {
  const files = JSON.parse(execFileSync(process.execPath, ["scripts/bundled.ts", path], { encoding: "utf8" })) as string[];
  const hand = files.find((f) => f.endsWith(".toml"));
  return hand === undefined ? [] : viewIn(execFileSync(process.execPath, ["scripts/bundled.ts", path, hand], { encoding: "utf8" }));
}

/** The times a `[view]` table's `line` gives, in ticks. */
const ticksOf = (line: string) => Math.round((parseFloat(/"([\d.]+) ms"/.exec(line)![1]) / 1e3) * HZ);

test("a window, a row's place and a hidden channel are something to save, though nothing is unsaved: the recording opens so then, and as captured again once all are back", async ({ page }) => {
  let view = await open(page, ENERGY);
  await about(page);
  await expect(entry(page, OPENS)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await zoom(view, 480_000.25, 960_000.25);
  await grip(view, "V").press("ArrowDown");
  await hide(view, "range");
  const rows = ["I", "V", "under_range", "DIO0", "P"];
  await expect.poll(() => rowNames(view)).toEqual(rows);
  // Nothing marks it as unsaved, and nothing is asked on leaving it.
  await expect(page.locator("#save")).toBeHidden();
  await expect(page.locator("#name")).not.toHaveClass(/unsaved/);
  await about(page);
  await expect(entry(page, OPENS)).toHaveAttribute("title", "The window, the rows' order and what is hidden, in energy.tickwave");
  const first = await saved(page, "first.tickwave", () => entry(page, OPENS).click());
  expect(first.called).toBe("energy.tickwave");
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Saved in energy.tickwave. It opens on the window shown, with 1 channel hidden.");
  const table = storedIn(first.path);
  expect(table[0]).toBe(`channels = ${JSON.stringify(rows).replaceAll(",", ", ")}`);
  expect(table.slice(1).map(ticksOf)).toEqual([480_000, 960_000]);

  // It stays as it stands, and there's nothing left to save.
  await about(page);
  await expect(entry(page, OPENS)).toHaveCount(0);
  await expect(entry(page, "Reset the view to how it was saved")).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  expect([await rowNames(view), await shown(view)]).toEqual([rows, { start: 480_000.25, end: 960_000.25 }]);

  view = await open(page, first.path);
  expect([await rowNames(view), await shown(view)]).toEqual([rows, { start: 480_000, end: 960_000 }]);
  await about(page);
  await expect(entry(page, OPENS)).toHaveCount(0);
  await page.keyboard.press("Escape");
  // Back as captured: the hidden one comes last, and moves up.
  await view.locator('[part~="add-row"]').click();
  await view.locator(".decoder-dialog").getByRole("option", { name: /^range/ }).click();
  await grip(view, "I").press("ArrowDown");
  for (let k = 0; k < 3; k++) await grip(view, "range").press("ArrowUp");
  await zoom(view, 0, 0.03 * HZ);
  await expect.poll(() => rowNames(view)).toEqual(ROWS);
  const whole = await saved(page, "whole.tickwave", () => fromName(page, OPENS));
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Saved in first.tickwave. It opens on all of it.");
  expect(storedIn(whole.path)).toEqual([]);
  await about(page);
  await expect(entry(page, "Reset the view to how it was saved")).toHaveAttribute("aria-disabled", "true");
});

test("a decoder on all there is opens with the recording, folded is a way to have the view, and Reset opens it", async ({ page }) => {
  const view = await open(page, "fixtures/decoding.record.tickwave");
  const fold = view.getByRole("button", { name: "The rows of SWD" });
  const reset = entry(page, "Reset the view to how it was saved");
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await about(page);
  await expect(reset).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  await about(page);
  await reset.click();
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await fromName(page, "Go back to how I had the view");
  await expect(fold).toHaveAttribute("aria-expanded", "false");
});

test("the order alone is stored with every channel, and Save says so; Copy for a page has it too", async ({ page }) => {
  await page.addInitScript(() => {
    const texts: string[] = ((window as unknown as { copied: string[] }).copied = []);
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void texts.push(t) } });
  });
  const view = await open(page, ENERGY);
  await grip(view, "P").press("ArrowUp");
  const rows = ["V", "I", "range", "under_range", "P", "DIO0"];
  await expect.poll(() => rowNames(view)).toEqual(rows);
  await page.locator("#send").click();
  await page.locator("#send-more").getByRole("button", { name: "Copy for a page" }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { copied: string[] }).copied)).toEqual([expect.stringContaining(`channels="${rows.join(" ")}"`)]);
  const one = await saved(page, "order.tickwave", () => fromName(page, OPENS));
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Saved in energy.tickwave. It opens with the rows in this order.");
  expect(storedIn(one.path)).toEqual([`channels = ${JSON.stringify(rows).replaceAll(",", ", ")}`]);
  expect(await rowNames(view)).toEqual(rows);
});

test("Save writes a note and how the recording opens in one", async ({ page }) => {
  const view = await open(page, ENERGY);
  await view.locator('[part~="plot"]').press("Enter");
  await addNote(view, "Mine");
  await zoom(view, 480_000, 960_000);
  await about(page);
  // Save has it, so the name doesn't offer it by itself.
  await expect(entry(page, OPENS)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.locator("#save")).toHaveAttribute("title", "Save the notes, the decoders, the persistence views and how it opens in energy.tickwave");
  const both = await saved(page, "both.tickwave", () => page.locator("#save").click());
  expect(storedIn(both.path).map(ticksOf)).toEqual([480_000, 960_000]);
  await expect(page.locator("#save")).toBeHidden();
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Saved in energy.tickwave. It opens on the window shown.");
  await about(page);
  await expect(entry(page, OPENS)).toHaveCount(0);
});

/** A sidecar for energy.tickwave with a line that no edit of how it opens touches. */
const SIDECAR = `# Written by hand, and kept so.
format = "tickwave-annotations/1"
recording_id = "${ENERGY_ID}"

[[annotation]]
id = "one"
start = "1 ms"  # where it began
label = "One"
`;

test("served by tickwave open, how it opens goes beside the recording, the file otherwise as it was; a copy sent has it, and changes nothing here", async ({ page }) => {
  const puts: string[] = [];
  await page.route("**/energy.annotations.toml", async (route) => {
    const r = route.request();
    if (r.method() === "PUT") puts.push(r.postData() ?? "");
    return route.fulfill({ body: r.method() === "PUT" ? "" : (puts.at(-1) ?? SIDECAR), headers: { ETag: `"${puts.length}"`, "Content-Type": "application/toml" } });
  });
  const at = "../../fixtures/energy.annotations.toml";
  await page.goto(`${PAGE}?src=../../${ENERGY}&annotations=${at}&save=${at}&local`);
  const view = viewOf(page);
  await settled(view);
  await grip(view, "P").press("ArrowUp");
  // A copy sent opens so, and the file beside the recording is still to be told.
  const sent = await saved(page, "sent.tickwave", () => sendFile(page));
  expect(storedIn(sent.path)).toEqual(['channels = ["V", "I", "range", "under_range", "P", "DIO0"]']);
  await expect(page.locator("#save")).toBeHidden();
  await about(page);
  await expect(entry(page, OPENS)).toHaveAttribute("title", "The window, the rows' order and what is hidden, to energy.annotations.toml, beside the recording");
  await entry(page, OPENS).click();
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Saved energy.annotations.toml. It opens with the rows in this order.");
  expect(puts).toHaveLength(1);
  expect(viewIn(puts[0])).toEqual(['channels = ["V", "I", "range", "under_range", "P", "DIO0"]']);
  const was = SIDECAR.split("\n");
  expect(was.filter((l) => !puts[0].split("\n").includes(l))).toEqual([]);
  expect(puts[0].split("\n").filter((l) => !was.includes(l))).toEqual(["[view]", 'channels = ["V", "I", "range", "under_range", "P", "DIO0"]']);
  await expect(page.locator("#save")).toBeHidden();
  await page.reload();
  await settled(view);
  await expect.poll(() => rowNames(view)).toEqual(["V", "I", "range", "under_range", "P", "DIO0"]);
});

test("a note written while how it opens is being saved stays, and is still to save", async ({ page }) => {
  const puts: string[] = [];
  let release!: () => void;
  const held = new Promise<void>((r) => (release = r));
  await page.route("**/energy.annotations.toml", async (route) => {
    const r = route.request();
    if (r.method() !== "PUT") return route.fulfill({ body: SIDECAR, headers: { ETag: '"0"', "Content-Type": "application/toml" } });
    puts.push(r.postData() ?? "");
    if (puts.length === 1) await held;
    return route.fulfill({ body: "", headers: { ETag: `"${puts.length}"` } });
  });
  const at = "../../fixtures/energy.annotations.toml";
  await page.goto(`${PAGE}?src=../../${ENERGY}&annotations=${at}&save=${at}&local`);
  const view = viewOf(page);
  await settled(view);
  await zoom(view, 480_000, 960_000);
  await fromName(page, OPENS);
  await expect.poll(() => puts.length).toBe(1);
  await view.locator('[part~="plot"]').press("Enter");
  await addNote(view, "Meanwhile");
  release();
  await expect(page.locator("#save")).toBeVisible();
  await expect(page.locator("#edit-state")).toHaveText("");
  await page.locator("#save").click();
  await expect.poll(() => puts.length).toBe(2);
  expect(puts[0]).not.toContain("Meanwhile");
  expect(puts[1]).toContain('label = "Meanwhile"');
  expect(viewIn(puts[1]).map(ticksOf)).toEqual([480_000, 960_000]);
  await expect(page.locator("#save")).toBeHidden();
});

test("a recording by its address with no sidecar: how it opens is a file to put beside it, and goes with a copy sent after", async ({ page }) => {
  await page.goto(`${PAGE}?src=../../${IDENTIFY}`);
  const view = viewOf(page);
  await settled(view);
  await zoom(view, 1_000_000, 2_000_000);
  // Panned alone, a copy sent is the file as it came.
  const plain = await saved(page, "plain.tickwave", () => sendFile(page));
  expect(readFileSync(plain.path).equals(readFileSync(IDENTIFY))).toBe(true);
  await about(page);
  await expect(entry(page, OPENS)).toHaveAttribute("title", "The window, the rows' order and what is hidden, as identify-swd.annotations.toml");
  const own = await saved(page, "identify-swd.annotations.toml", () => entry(page, OPENS).click());
  expect(own.called).toBe("identify-swd.annotations.toml");
  expect(viewIn(readFileSync(own.path, "utf8"))).toEqual(MS);
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Downloaded identify-swd.annotations.toml. It opens on the window shown.");
  // The link has the window in it, and nothing the reader wrote is left out of that.
  await page.locator("#send").click();
  await expect(page.locator("#link-says")).toHaveText("");
  await page.keyboard.press("Escape");
  const sent = await saved(page, "sent-after.tickwave", () => sendFile(page));
  expect(storedIn(sent.path)).toEqual(MS);
});

test("a sidecar saved from a recording that has its notes inside comes with the files it includes, and stands beside it", async ({ page }) => {
  const inside = "fixtures/identify-swd.bundle.tickwave";
  const recording = join(dir, "renamed.tickwave");
  copyFileSync(inside, recording);
  /** What `act` downloads, checked beside the recording at `of`: the sidecar's text. */
  const all = async (of: string, act: () => Promise<unknown>): Promise<string> => {
    const got: Download[] = [];
    const hear = (d: Download) => got.push(d);
    page.on("download", hear);
    await act();
    await expect.poll(() => got.length).toBe(2);
    page.off("download", hear);
    for (const d of got) await d.saveAs(join(dir, d.suggestedFilename()));
    const [hand, included] = got.map((d) => d.suggestedFilename());
    expect(included).toBe("identify-swd.swd.jsonl");
    // It fails where they don't go together.
    execFileSync("../target/release/tickwave", ["annotations", "check", of, "--sidecar", join(dir, hand)], { stdio: "pipe" });
    await expect(page.locator("#edit-state")).toHaveAttribute("title", `Downloaded ${hand}, ${included}`);
    return readFileSync(join(dir, hand), "utf8");
  };

  await addNote(await open(page, recording), "Mine");
  expect(await all(recording, () => saveAlone(page))).toContain('label = "Mine"');

  await page.goto(`${PAGE}?src=../../${inside}`);
  await settled(viewOf(page));
  await addNote(viewOf(page), "By a link");
  expect(await all(inside, () => page.locator("#save").click())).toContain('label = "By a link"');
});

test("a recording by its address with notes has one entry for a sidecar's file, which holds how it opens", async ({ page }) => {
  await page.goto(`${PAGE}?src=../../${IDENTIFY}&annotations=../../fixtures/identify-swd.annotations.toml`);
  const view = viewOf(page);
  await settled(view);
  await zoom(view, 1_000_000, 2_000_000);
  await about(page);
  await expect(entry(page, /^Save (how|the)/)).toHaveText(["Save the notes and decoders on their own…"]);
  await page.keyboard.press("Escape");
  const own = await saved(page, "own.toml", () => saveAlone(page));
  expect(viewIn(readFileSync(own.path, "utf8"))).toEqual(MS);
});
