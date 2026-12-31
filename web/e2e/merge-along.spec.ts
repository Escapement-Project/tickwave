// What is on the recordings of a merge goes along into it, with nothing asked, what isn't saved of the
// first too: their notes, decoders, overlays, persistence views and roles, each where its recording
// lies by then. Taken out again, the other leaves the first as it was.

import { test, expect, type Locator, type Page, type Route } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { addFrom, fromPageMenu, openTimes } from "./menus.ts";
import { addNote, asks, channel, label, noteButton, put } from "./note.ts";
import { details, noted, openList, rows } from "./shelf.ts";

const FIXTURES = new URL("../fixtures/", import.meta.url).pathname;
const DATA = new URL("../../testdata/", import.meta.url).pathname;
const ENERGY = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326";

type View = HTMLElement & { settled(): Promise<void>; show(id: string): Promise<void>; selection: { start: number; end: number }; decoders: { id: string; hidden?: boolean }[]; hiddenDecoders?: readonly string[] };
const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());

/** `files`, fixtures by name or files of a test's own, opened; and all that the page asks from then on, answered `yes`. */
async function opened(page: Page, files: readonly (string | { name: string; text: string })[], yes = true): Promise<{ view: Locator; asked: string[] }> {
  const asked: string[] = [];
  page.on("dialog", (d) => {
    asked.push(d.message());
    void (yes ? d.accept() : d.dismiss());
  });
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(files.map((f) => (typeof f === "string" ? { name: f, mimeType: "", buffer: readFileSync(join(FIXTURES, f)) } : { name: f.name, mimeType: "", buffer: Buffer.from(f.text) })));
  await settled(viewOf(page));
  return { view: viewOf(page), asked };
}

/** Another added to what is shown, whose rows then stand under its own head. */
async function add(page: Page, file: string): Promise<void> {
  await page.locator("#add-files").setInputFiles(join(FIXTURES, file));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
}

const align = async (page: Page, of: string, by: string) => {
  const field = page.getByLabel(`Align ${of} by`);
  await field.fill(by);
  await field.press("Tab");
};

/** Save pressed, and the hand-written file and all the notes of what it writes. */
async function save(page: Page): Promise<{ hand: string; notes: string[] }> {
  const [d] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  const path = (await d.path())!;
  const read = (...what: string[]) => execFileSync(process.execPath, ["scripts/bundled.ts", path, ...what], { encoding: "utf8" });
  const name = d.suggestedFilename().replace(/tickwave$/, "annotations.toml");
  return { hand: read(name), notes: JSON.parse(read("--notes")) as string[] };
}

/** The table of `kind` in `hand` that has the line `has`, without its heading. */
const table = (hand: string, kind: string, has: string) => hand.split(/\n(?=\[)/).find((t) => t.startsWith(`[[${kind}]]\n`) && t.includes(has))?.replace(/^.*\n/, "").trim();

/** A note at 378.2 ms that isn't saved. */
async function noteUnsaved(view: Locator): Promise<void> {
  await view.evaluate((v) => void ((v as View).selection = { start: 378_200_000, end: 378_201_000 }));
  await addNote(view, "Not saved yet");
}

const SWD = ["identify-swd.tickwave", "persistence.annotations.toml"];

test("Save and Send wait while a capture is being added, and what isn't saved goes along", async ({ page }) => {
  const { view, asked } = await opened(page, SWD);
  await noteUnsaved(view);
  let saved = 0;
  page.on("download", () => saved++);
  let arrived!: (r: Route) => void;
  const held = new Promise<Route>((done) => (arrived = done));
  // The first worker reads what the capture holds; Save would end it.
  await page.route("**/tickwave-convert-worker.js", (r) => arrived(r), { times: 1 });
  await page.locator("#add-files").setInputFiles(join(DATA, "import/marker.vcd"));
  const script = await held;
  for (const waits of [page.locator("#save"), page.locator("#send")]) {
    await expect(waits).toHaveAttribute("aria-disabled", "true");
    await waits.click({ force: true });
  }
  await expect(page.locator("#sending")).toBeHidden();
  await script.continue();
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  expect(saved).toBe(0);
  expect((await save(page)).hand).toContain('"Not saved yet"');
  await expect(page.locator("#send")).not.toHaveAttribute("aria-disabled");
  expect(asked).toEqual([]);
});

test("notes, decoders and persistence views go along, one not saved too, and lie where their recording is aligned", async ({ page }) => {
  const { view, asked } = await opened(page, SWD);
  await noteUnsaved(view);
  await add(page, "energy.tickwave");
  await expect(page.locator("#merge-note")).toHaveText("What comes along: 3 notes, 1 decoder and 6 persistence views on identify-swd.tickwave; 5 notes on energy.tickwave. The decoder and persistence views show once you've saved.");
  await align(page, "identify-swd.tickwave", "1 ms");
  const { hand } = await save(page);
  await expect(page.locator("#found")).toHaveText("What came along: 3 notes, 1 decoder and 6 persistence views on identify-swd.tickwave; 5 notes on energy.tickwave.");
  expect(table(hand, "annotation", 'label = "Not saved yet"')).toMatch(/\nstart = "379\.20* ms"\nend = "379\.2010* ms"\n/);
  expect(table(hand, "annotation", 'id = "span"')).toMatch(/\nstart = "378\.050* ms"\nend = "378\.120* ms"\n/);
  // A name for a decoded item cites it by its wire's own clock, which the merge leaves as it is.
  expect(table(hand, "annotation", 'id = "read"')).toContain('ref = "swd/transfer/377095057"');
  expect(table(hand, "decode", 'id = "swd"')).toContain('inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }');
  expect(hand.match(/^\[\[persistence\]\]$/gm)).toHaveLength(6);
  expect(table(hand, "persistence", 'id = "times"')).toMatch(/\nspan = "378\.050* ?ms\.\.378\.120* ?ms"\n/);
  // They show again, and nothing is left to save.
  await expect(view).not.toHaveAttribute("shaping");
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await view.evaluate((v) => (v as View).show("read"));
  await expect(details(view)).toContainText("Read DP 0x00: OK, 0x6BA02477");
  expect(asked).toEqual([]);
});

/** The notes listed, each with its time. */
async function listed(view: Locator): Promise<string[]> {
  await openList(view, "notes");
  return rows(view).allInnerTexts();
}

test("the notes of both recordings are drawn where Save writes them, by the names it gives them, as one is aligned, stretched, moved and has a channel left out", async ({ page }) => {
  const sidecar = (file: string, id: string, ...notes: string[]) => ({ name: file, text: [`format = "tickwave-annotations/1"\nrecording_id = "${id}"`, ...notes].join("\n\n[[annotation]]\n") });
  const { view } = await opened(page, [
    "identify-swd.tickwave",
    sidecar("identify-swd.annotations.toml", "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697", 'id = "whole"\nstart = "2 ms"'),
  ]);
  const its = sidecar(
    "energy.annotations.toml",
    ENERGY,
    'id = "whole"\nstart = "1 ms"\nend = "3 ms"',
    'id = "moved"\nstart = "1.5 ms"\nchannels = ["DIO0"]',
    'id = "apart"\nstart = "2 ms"\nchannels = ["DIO0", "range"]',
    'id = "with-one-left-out"\nstart = "2.5 ms"\nchannels = ["DIO0", "under_range"]',
  );
  await page.locator("#add-files").setInputFiles([
    { name: "energy.tickwave", mimeType: "", buffer: readFileSync(join(FIXTURES, "energy.tickwave")) },
    { name: its.name, mimeType: "", buffer: Buffer.from(its.text) },
  ]);
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  await expect(page.locator("#merge-note")).toHaveText("What comes along: 1 note on identify-swd.tickwave; 4 notes on energy.tickwave.");
  await expect(noted(view)).toHaveText("5");
  await align(page, "energy.tickwave", "10 ms");
  await view.evaluate((v) => void ((v as unknown as { clocks: unknown }).clocks = { "energy.tickwave": { stretch: { num: 21, den: 20 }, pins: [0] } }));
  await openTimes(page, "DIO0");
  await page.getByLabel("Move DIO0 by").fill("2.8 ms");
  await page.getByLabel("Move DIO0 by").press("Tab");
  await page.keyboard.press("Escape");
  await page.getByLabel("Take under_range").uncheck();
  const times = async () => (await listed(view)).map((row) => row.split(/\s/).slice(0, 3).join(" "));
  // 10 ms and 21/20 of its own time on; with DIO0, whose own move is 2.8 ms, where no channel taken stays.
  await expect.poll(times).toEqual(["2.000000 ms whole", "11.050000 ms energy-whole", "12.100000 ms apart", "14.375000 ms moved", "15.425000 ms with-one-left-out"]);
  const drawn = await listed(view);
  await save(page);
  await expect(view).not.toHaveAttribute("shaping");
  await expect(noted(view)).toHaveText("5");
  await expect.poll(() => listed(view)).toEqual(drawn);
});

test("a capture's go along as well, by its channels' new names, a note on a channel that's moved with it", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(FIXTURES, "../../testdata/import/demo-logic.vcd"));
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  const view = viewOf(page);
  const [clk] = await page.locator(".take-row[data-source]").evaluateAll((rows) => rows.map((r) => (r as HTMLElement).dataset.source!));
  await view.evaluate((v) => void ((v as View).selection = { start: 100, end: 200 }));
  await addNote(view, "On all");
  await noteButton(view).click();
  await label(view).fill("On one");
  await channel(view, clk).check();
  await put(view);
  const clock = await addFrom(view, "clock", /^Clock$/);
  await clock.locator("select").first().selectOption(clk);
  await clock.getByRole("button", { name: "Put it on", exact: true }).click();
  await expect.poll(() => view.evaluate((v) => (v as View).decoders.length)).toBe(1);
  await add(page, "middle-gap.tickwave");
  await page.getByLabel(`Name for ${clk}`).fill("CK");
  await openTimes(page, clk);
  const move = page.getByLabel(`Move ${clk} by`);
  await move.fill("5 us");
  await move.press("Tab");
  const { hand } = await save(page);
  expect(table(hand, "annotation", 'label = "On all"')).toMatch(/\nstart = "10 us"\nend = "20 us"\nlabel/);
  expect(table(hand, "annotation", 'label = "On one"')).toMatch(/\nstart = "15 us"\nend = "25 us"\nchannels = \["CK"\]\n/);
  expect(table(hand, "decode", 'decoder = "clock"')).toMatch(/\ninputs = { \w+ = "CK" }/);
  await expect(page.locator("#found")).toHaveText(/^What came along: 2 notes and 1 decoder on demo-logic[^;]*\.$/);
});

test("what reads a channel left out of the merge stays behind, and Save says so", async ({ page }) => {
  await opened(page, SWD);
  await add(page, "energy.tickwave");
  await page.getByLabel("Take SWCLK").uncheck();
  const { hand } = await save(page);
  await expect(page.locator("#found")).toContainText(/^What came along: 1 note on identify-swd.tickwave; 5 notes on energy.tickwave\. Input 1 \(identify-swd\): 1 decoder left out: .* 1 hand-written annotation left out: what they name doesn't come along\..* 5 persistence views left out: .* 1 persistence view left out: /);
  expect(hand).not.toMatch(/\[\[(decode|persistence)\]\]/);
  expect(table(hand, "annotation", 'id = "span"')).toBeDefined();
});

test("overlays and roles go along, and a channel left out leaves its overlay", async ({ page }) => {
  await opened(page, ["overlaid.bundle.tickwave"]);
  await add(page, "middle-gap.tickwave");
  await page.getByLabel("Take V3").uncheck();
  await page.getByLabel("Take I", { exact: true }).uncheck();
  const rails = (await save(page)).hand;
  expect(rails.match(/^\[\[overlay\]\]$/gm)).toHaveLength(1);
  expect(table(rails, "overlay", 'label = "Rails"')).toBe('label = "Rails"\nscale = "shared"\ntraces = [{ channel = "V5" }, { channel = "V1" }]');
  await expect(page.locator("#found")).toContainText("1 hand-written annotation left out: none of their channels is taken.");

  await opened(page, ["roles.bundle.tickwave"]);
  await add(page, "energy.tickwave");
  const { hand, notes } = await save(page);
  expect(table(hand, "role", 'name = "neither"')).toContain('name = "neither"\nlabel = "neither drives"\ncolour = ["#8a8a8a", "#5c5c5c"]\ndash = [2, 1]');
  expect(table(hand, "annotation", 'id = "read-request-turnaround"')).toContain('paint = "neither"');
  // The decoder's notes are the merge's own to bring, once.
  expect(new Set(notes).size).toBe(notes.length);
  expect(notes.some((n) => n.startsWith("swd/reset/376719436:"))).toBe(true);
});

/** identify-swd with two notes of an agent's, the odd one taken out. */
async function oneTakenOut(page: Page): Promise<{ view: Locator; asked: string[] }> {
  const id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
  const line = (id: string, start: number) => JSON.stringify({ id, start, end: start + 200, label: `At ${start}` });
  const { view, asked } = await opened(page, [
    "identify-swd.tickwave",
    { name: "identify-swd.annotations.toml", text: `format = "tickwave-annotations/1"\nrecording_id = "${id}"\ninclude = ["r.agent.jsonl"]\n` },
    { name: "r.agent.jsonl", text: `{"format":"tickwave-annotations/1","source":"agent","recording_id":"${id}"}\n${line("odd", 376_800_000)}\n${line("late", 376_900_000)}\n` },
  ]);
  await view.evaluate((v) => (v as View).show("agent/odd"));
  await details(view).getByRole("button", { name: "Remove the note" }).click();
  await details(view).getByRole("button", { name: "Remove it" }).click();
  await expect(noted(view)).toHaveText("1");
  return { view, asked };
}

test("an agent's note taken out stays out of the merge, and once that is saved, out of its recording", async ({ page }) => {
  const { view, asked } = await oneTakenOut(page);
  await add(page, "energy.tickwave");
  await page.getByRole("button", { name: "Remove energy.tickwave" }).click();
  await expect(noted(view)).toHaveText("1");
  await expect(page.locator("#save")).toBeVisible();
  await save(page);
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await add(page, "energy.tickwave");
  await page.getByRole("button", { name: "Remove energy.tickwave" }).click();
  await expect(noted(view)).toHaveText("1");
  await expect.poll(() => view.evaluate((v) => (v as View & { annotationsText: string | null }).annotationsText)).not.toBeNull();
  await expect(page.locator("#save")).toBeHidden();
  await add(page, "energy.tickwave");
  const agents = (await save(page)).notes.filter((n) => n.startsWith("agent/"));
  expect(agents).toEqual(["agent/late: At 376900000"]);
  expect(asked).toEqual([]);
});

test("the recording added taken out again leaves what was on the other as it was, still to save, and Discard goes back to its file", async ({ page }) => {
  const { view, asked } = await opened(page, SWD);
  await noteUnsaved(view);
  const its = view.locator('[part~="row-name"]').getByRole("button", { name: "SWD", exact: true });
  await its.click({ button: "right" });
  await view.getByRole("menu").getByRole("menuitem", { name: "Hide it" }).click();
  await expect(its).toHaveCount(0);
  await add(page, "energy.tickwave");
  await page.getByRole("button", { name: "Remove energy.tickwave" }).click();
  await expect(view).not.toHaveAttribute("shaping");
  await settled(view);
  await expect(noted(view)).toHaveText("3");
  expect(await view.evaluate((v) => (v as View).decoders.map((d) => d.id))).toEqual(["swd"]);
  await expect(its).toHaveCount(0);
  await expect(page.locator("#save")).toBeVisible();
  expect(asked).toEqual([]);
  await fromPageMenu(page, "stage", "Discard the changes");
  await expect(noted(view)).toHaveText("2");
  await expect(page.locator("#save")).toBeHidden();
});

for (const [what, files] of [
  ["with nothing beside it", SWD.slice(0, 1)],
  ["with a program's notes beside it", ["identify-swd.tickwave", "identify-swd.annotations.toml", "identify-swd.swd.jsonl"]],
] as const)
  test(`what was saved on a recording ${what} stays as another is added and taken out again`, async ({ page }) => {
    const { view, asked } = await opened(page, files);
    const its = Number(await noted(view).textContent());
    await noteUnsaved(view);
    await save(page);
    await expect(page.locator("#edit-state")).toHaveText("Saved");
    await add(page, "energy.tickwave");
    await page.getByRole("button", { name: "Remove energy.tickwave" }).click();
    await expect(view).not.toHaveAttribute("shaping");
    await expect(noted(view)).toHaveText(String(its + 1));
    // The editor has read it.
    await expect.poll(() => view.evaluate((v) => (v as View & { annotationsText: string | null }).annotationsText)).toContain("Not saved yet");
    await expect(page.locator("#save")).toBeHidden();
    await view.evaluate((v) => void ((v as View).selection = { start: 378_300_000, end: 378_301_000 }));
    await addNote(view, "Since");
    const { hand, notes } = await save(page);
    expect(hand.match(/^label = "(Not saved yet|Since)"$/gm)).toEqual(['label = "Not saved yet"', 'label = "Since"']);
    expect(notes).toHaveLength(its + 2);
    expect(asked).toEqual([]);
  });

test("a note taken out of a recording that had no other stays out of the merge, and out once that is taken apart", async ({ page }) => {
  const { view, asked } = await opened(page, ["leading-gap.tickwave"]);
  await addNote(view, "The only one");
  await save(page);
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await openList(view, "notes");
  await rows(view).first().click();
  await details(view).getByRole("button", { name: "Remove the note", exact: true }).click();
  await details(view).getByRole("button", { name: "Remove it", exact: true }).click();
  await expect(noted(view)).toHaveText("0");
  await add(page, "middle-gap.tickwave");
  await settled(view);
  await expect(noted(view)).toHaveCount(0);
  await page.getByRole("button", { name: "Remove middle-gap.tickwave" }).click();
  await expect(view).not.toHaveAttribute("shaping");
  await settled(view);
  await expect(page.locator("#save")).toBeVisible();
  await expect(noted(view)).toHaveText("0");
  expect((await save(page)).notes).toEqual([]);
  expect(asked).toEqual([]);
});

test("a note being written can't come along: the page asks for that alone, and goes back to it", async ({ page }) => {
  const { view, asked } = await opened(page, SWD, false);
  await view.evaluate((v) => void ((v as View).selection = { start: 378_200_000, end: 378_201_000 }));
  await noteButton(view).click();
  await label(view).fill("Half a");
  await page.locator("#add-files").setInputFiles(join(FIXTURES, "energy.tickwave"));
  await expect.poll(() => asked).toEqual(["The note you're writing isn't finished, so it can't come along. Add another recording and lose it?"]);
  await expect(label(view)).toHaveValue("Half a");
  await expect(asks(view)).toHaveCount(0);
  await expect(page.locator(".take-head")).toHaveCount(0);
});

test("what comes along and isn't saved is asked about before its recording is taken out, or another opened", async ({ page }) => {
  const { view, asked } = await opened(page, SWD, false);
  await noteUnsaved(view);
  await add(page, "energy.tickwave");
  await page.getByRole("button", { name: "Remove identify-swd.tickwave" }).click();
  await expect.poll(() => asked).toEqual(["The annotations have changes that aren't saved. Take identify-swd.tickwave out and lose them?"]);
  await expect(page.locator(".take-head")).toHaveCount(2);
  await page.locator("#files").setInputFiles(join(FIXTURES, "energy.tickwave"));
  await expect.poll(() => asked).toEqual([expect.any(String), "The annotations have changes that aren't saved. Open another recording and lose them?"]);
  await expect(page.locator(".take-head")).toHaveCount(2);
});
