// The errors a reader expects, kept with the recording: its sidecar's [view] table says which, the
// Open page writes what the reader changes of them there, and a view opens with them.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { entry as inName, fromName, sending } from "./corner.ts";
import { fromPageMenu } from "./menus.ts";
import { details, entry, list, openList, rows } from "./shelf.ts";

const PAGE = "/dist/site/open.html";
const BUS = "fixtures/i2c.tickwave";
const ID = "blake3:382ffb1fb2cbe278e6169c28fa880de9e46cb2634ed107daba281ac35e905e7e";
const DECODER = '[[decode]]\nid = "bus"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n';
/** The bus has two errors, one of each. */
const [NOBODY, REFUSED] = ["No answer from 0x2C", "Byte refused"];
const [NONE, ONE, BOTH] = ["2 errors", "1 error, 1 more that you expect", "0 errors, 2 more that you expect"];
/** How the sidecar has the recording open, with comments that no change of what is expected touches. */
const OPENS = 'channels = ["SDA", "SCL"]\nstart = "0.1 ms"  # where the bus wakes\nend = "1 ms"\n';
const sidecar = (view: string, version = "1.4") =>
  `# Written by hand, and kept so.\nformat = "tickwave-annotations/${version}"\nrecording = "i2c.tickwave"\nrecording_id = "${ID}"\n\n${view && `[view]\n${view}\n`}# Mine.\n${DECODER}`;

// A worker can come back to this file for more of its tests, each time with both hooks run.
let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "expected-"));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const foot = (view: Locator) => entry(view, "errors").getAttribute("aria-label");
const says = (view: Locator, what: string) => expect.poll(() => foot(view), { timeout: 20_000 }).toBe(what);
const expects = (view: Locator, error: string) => list(view).getByRole("button", { name: `Expect these: ${error}` });
/** Whether there's something to save: Save stands there, and the dot by the name. */
const unsaved = (page: Page) => expect.poll(async () => [await page.locator("#save").isVisible(), /unsaved/.test((await page.locator("#name").getAttribute("class")) ?? "")], { timeout: 10_000 });
const [CHANGED, SAVED] = [[true, true], [false, false]];

/** The recording opened from this computer with the sidecar `text` beside it, its errors listed: `found`
 * of them. */
async function open(page: Page, text: string, found: string): Promise<Locator> {
  const file = join(dir, "i2c.annotations.toml");
  writeFileSync(file, text);
  return opened(page, [BUS, file], found);
}

async function opened(page: Page, files: string[], found: string): Promise<Locator> {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(files);
  return listed(page, found);
}

async function listed(page: Page, found: string): Promise<Locator> {
  const view = viewOf(page);
  await settled(view);
  await openList(view, "errors");
  await says(view, found);
  return view;
}

/** What `act` downloads, kept as `name`. */
async function saved(page: Page, name: string, act: () => Promise<unknown>): Promise<string> {
  const [d] = await Promise.all([page.waitForEvent("download"), act()]);
  await d.saveAs(join(dir, name));
  return join(dir, name);
}
/** The hand-written file of the sidecar that the recording at `path` bundles. */
function handOf(path: string): string {
  const files = JSON.parse(execFileSync(process.execPath, ["scripts/bundled.ts", path], { encoding: "utf8" })) as string[];
  return execFileSync(process.execPath, ["scripts/bundled.ts", path, files.find((f) => f.endsWith(".toml"))!], { encoding: "utf8" });
}
/** The lines of `text` that `than` hasn't. */
const more = (text: string, than: string) => text.split("\n").filter((l) => !than.split("\n").includes(l));

test("the errors that a sidecar says are expected, by their words or by their kind, are none as the recording opens, and nothing is there to save", async ({ page }) => {
  for (const [view, found] of [
    [`expected = ["${NOBODY}"]\n`, ONE],
    ['expected_kinds = ["bus/refused"]\n', ONE],
    [`expected = ["${NOBODY}", "Nothing says this"]\nexpected_kinds = ["bus/refused", "wire/parity"]\n`, BOTH],
  ]) {
    const at = await open(page, sidecar(view), found);
    await expect(rows(at)).toHaveCount(found === BOTH ? 0 : 1);
    await unsaved(page).toEqual(SAVED);
  }
});

test("an error expected is a change to save, and none once it's taken back; Discard has those saved last again", async ({ page }) => {
  const text = sidecar(OPENS, "1.1");
  const view = await open(page, text, NONE);
  await unsaved(page).toEqual(SAVED);
  await expects(view, NOBODY).click();
  await says(view, ONE);
  await unsaved(page).toEqual(CHANGED);
  await page.keyboard.press("Control+z");
  await says(view, NONE);
  await unsaved(page).toEqual(SAVED);
  await page.keyboard.press("Control+Shift+Z");
  await says(view, ONE);
  await unsaved(page).toEqual(CHANGED);
  await sending(page);
  await expect(page.locator("#link-says")).toHaveText("Files from this computer can't be shared by link.");
  await page.keyboard.press("Escape");
  // Taken back, the file is what it was, its version too.
  await expects(view, NOBODY).click();
  await says(view, NONE);
  await unsaved(page).toEqual(SAVED);
  await sending(page);
  const plain = await saved(page, "plain.tickwave", () => page.locator("#send-file").click());
  expect(handOf(plain)).toBe(text);

  await expects(view, REFUSED).click();
  await says(view, ONE);
  const first = await saved(page, "first.tickwave", () => page.locator("#save").click());
  await unsaved(page).toEqual(SAVED);
  expect(more(handOf(first), text)).toEqual(['format = "tickwave-annotations/1.4"', `expected = ["${REFUSED}"]`]);
  expect(more(text, handOf(first))).toEqual(['format = "tickwave-annotations/1.1"']);
  await expects(view, REFUSED).click();
  await expects(view, NOBODY).click();
  await expect(expects(view, NOBODY)).toHaveAttribute("aria-pressed", "true");
  await expect(expects(view, REFUSED)).toHaveAttribute("aria-pressed", "false");
  await unsaved(page).toEqual(CHANGED);
  page.once("dialog", (d) => void d.accept());
  await fromPageMenu(page, "stage", "Discard the changes");
  await expect(expects(view, REFUSED)).toHaveAttribute("aria-pressed", "true");
  await expect(expects(view, NOBODY)).toHaveAttribute("aria-pressed", "false");
  await says(view, ONE);
  await unsaved(page).toEqual(SAVED);

  await opened(page, [first], ONE);
  await unsaved(page).toEqual(SAVED);
  await expects(view, REFUSED).click();
  await unsaved(page).toEqual(CHANGED);
  const none = await saved(page, "none.tickwave", () => page.locator("#save").click());
  expect(more(handOf(none), text)).toEqual(['format = "tickwave-annotations/1.4"']);
});

test("two changed at once are both saved, and those of the sidecar that name nothing here stay", async ({ page }) => {
  const view = await open(page, sidecar(`${OPENS}expected = ["Not here"]\nexpected_kinds = ["bus/no-such"]\n`), NONE);
  await list(view).evaluate((l) => {
    // The first goes behind the other, which is then the first.
    for (let k = 0; k < 2; k++) l.querySelector<HTMLElement>(".expects")!.click();
  });
  await says(view, BOTH);
  await unsaved(page).toEqual(CHANGED);
  const text = handOf(await saved(page, "both.tickwave", () => page.locator("#save").click()));
  const line = text.split("\n").find((l) => l.startsWith("expected = "))!;
  expect((JSON.parse(line.slice("expected = ".length)) as string[]).sort()).toEqual([REFUSED, NOBODY, "Not here"].sort());
  expect(text).toContain('expected_kinds = ["bus/no-such"]\n');
  await says(view, BOTH);
});

/** The bus's decoder put on from the form, which finds its wires by their names. */
async function decoded(view: Locator): Promise<void> {
  await view.locator('[part~="add-row"]').click();
  const d = view.locator(".decoder-dialog");
  await d.locator("input.find").fill("i2c");
  await d.locator("[role=option]").first().click();
  await d.getByRole("button", { name: "Put it on", exact: true }).click();
  await expect(d).toBeHidden();
}

/** Eight addresses asked for that nobody answers, as a capture: more than a list tells apart by their
 * words, so it has them by their kind. */
function scan(): string {
  const edges: [number, string][] = [];
  let at = 100_000;
  for (let address = 0x20; address < 0x28; address++) {
    edges.push([at, '0"']);
    at += 1_250;
    for (const bit of [...address.toString(2).padStart(7, "0"), 0, 1]) {
      edges.push([at, "0!"], [at + 300, `${bit}"`], [at + 1_250, "1!"]);
      at += 2_500;
    }
    edges.push([at, "0!"], [at + 300, '0"'], [at + 1_250, "1!"], [at + 2_500, '1"']);
    at += 20_000;
  }
  const head = ["$timescale 1ns $end", "$scope module top $end", "$var wire 1 ! SCL $end", '$var wire 1 " SDA $end', "$upscope $end", "$enddefinitions $end", "#0", "1!", '1"'];
  return [...head, ...edges.sort((a, b) => a[0] - b[0]).flatMap(([when, change]) => [`#${when}`, change]), `#${at + 80_000}`, "1!", ""].join("\n");
}

test("a capture keeps the errors expected on it, a kind of them by its name: in the recording Save writes, which says so, and once it's shaped again", async ({ page }) => {
  const asked: string[] = [];
  page.on("dialog", (d) => (asked.push(d.message()), void d.dismiss()));
  const file = join(dir, "scan.vcd");
  writeFileSync(file, scan());
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(file);
  const view = viewOf(page);
  await expect(view).toHaveAttribute("shaping", "");
  await settled(view);
  await decoded(view);
  await openList(view, "errors");
  await says(view, "8 errors");
  const chip = list(view).locator(".chip");
  await expect(chip).toHaveCount(1);
  await chip.locator(".expects").click();
  await says(view, "0 errors, 8 more that you expect");
  const first = await saved(page, "scan.tickwave", () => page.locator("#save").click());
  const text = handOf(first);
  expect(text).toMatch(/\n\[view\]\nexpected_kinds = \["i2c\/no-answer"\]\n/);
  await expect(page.locator("#found")).toContainText("The recording holds 1 decoder from the capture. It keeps which errors you expect.");
  await expect(view).not.toHaveAttribute("shaping");
  await listed(page, "0 errors, 8 more that you expect");
  await unsaved(page).toEqual(SAVED);
  await fromName(page, "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  await listed(page, "0 errors, 8 more that you expect");
  // With its decoder gone, what is expected is still something to lose.
  await view.locator(".track-name > button.name").click();
  await view.locator(".decoder-dialog").getByRole("button", { name: "Take it off", exact: true }).click();
  await expect(view.locator(".track-name")).toHaveCount(0);
  await fromName(page, "Open another…");
  await page.locator("#files").setInputFiles(BUS);
  await expect.poll(() => asked).toEqual(["The annotations have changes that aren't saved. Open another recording and lose them?"]);
});

test("served by tickwave open, what is expected goes beside the recording, and a page loaded again has it; how it opens stays, and one saved since stays too", async ({ page }) => {
  const puts: string[] = [];
  const text = sidecar(OPENS);
  await page.route("**/i2c.annotations.toml", async (route) => {
    const r = route.request();
    if (r.method() === "PUT") puts.push(r.postData() ?? "");
    return route.fulfill({ body: r.method() === "PUT" ? "" : (puts.at(-1) ?? text), headers: { ETag: `"${puts.length}"`, "Content-Type": "application/toml" } });
  });
  const at = "../../fixtures/i2c.annotations.toml";
  await page.goto(`${PAGE}?src=../../${BUS}&annotations=${at}&save=${at}&local`);
  const view = await listed(page, NONE);
  await expects(view, NOBODY).click();
  await unsaved(page).toEqual(CHANGED);
  await page.locator("#save").click();
  await unsaved(page).toEqual(SAVED);
  expect(puts).toHaveLength(1);
  expect([more(puts[0], text), more(text, puts[0])]).toEqual([[`expected = ["${NOBODY}"]`], []]);
  // Saved to open elsewhere, a change of what is expected leaves that as it is now.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(200_000, 400_000));
  await fromName(page, "Save how it opens");
  await expect.poll(() => puts.length).toBe(2);
  await expects(view, REFUSED).click();
  await unsaved(page).toEqual(CHANGED);
  await page.locator("#save").click();
  await expect.poll(() => puts.length).toBe(3);
  expect(puts[2].split("[view]\n")[1].split("\n").slice(0, 4)).toEqual(['channels = ["SDA", "SCL"]', 'start = "200.000 µs"  # where the bus wakes', 'end = "400.000 µs"', `expected = ["${NOBODY}", "${REFUSED}"]`]);
  await page.reload();
  await listed(page, BOTH);
  await unsaved(page).toEqual(SAVED);
});

test("one more than a sidecar holds can't be written: the page says why, and the view still expects it", async ({ page }) => {
  const full = Array.from({ length: 64 }, (_, k) => `"Another ${k}"`).join(", ");
  const view = await open(page, sidecar(`expected = [${full}]\n`), NONE);
  await expects(view, NOBODY).click();
  await expect(page.getByText("Which errors you expect can't go into the sidecar: view: expected lists 65, more than 64")).toBeVisible();
  await says(view, ONE);
  // Its sidecar read again says the same as before, which takes nothing back.
  await view.evaluate((v) => void ((v as unknown as { annotationsText: string }).annotationsText += "\n"));
  await settled(view);
  await says(view, ONE);
  await unsaved(page).toEqual(SAVED);
});

test("by its address, the link says that what is expected doesn't go along, and the sidecar's file has it", async ({ page }) => {
  await page.goto(`${PAGE}?src=../../${BUS}`);
  const view = viewOf(page);
  await settled(view);
  await decoded(view);
  await openList(view, "errors");
  await says(view, NONE);
  await unsaved(page).toEqual(CHANGED);
  const own = await saved(page, "decoded.toml", () => page.locator("#save").click());
  expect(readFileSync(own, "utf8")).not.toContain("expected");
  await expects(view, NOBODY).click();
  await unsaved(page).toEqual(CHANGED);
  await sending(page);
  await expect(page.locator("#link-says")).toHaveText("Your decoders don't go along");
  await page.keyboard.press("Escape");
  const two = await saved(page, "expected.toml", () => page.locator("#save").click());
  expect(readFileSync(two, "utf8")).toContain(`expected = ["${NOBODY}"]`);
  await expect(inName(page, "Save how it opens")).toHaveCount(0);

  await page.route((u) => u.pathname.endsWith("/i2c.expects.toml"), (r) => r.fulfill({ contentType: "text/plain", body: sidecar("") }));
  await page.goto(`${PAGE}?src=../../${BUS}&annotations=../../fixtures/i2c.expects.toml`);
  await listed(page, NONE);
  await expects(view, NOBODY).click();
  await unsaved(page).toEqual(CHANGED);
  await sending(page);
  await expect(page.locator("#link-says")).toHaveText("Your expected errors don't go along");
});

test("a view given another sidecar's text expects what that says, its decoders going on; what a reader changed of it stays until then", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&editor&src=${BUS}`);
  const view = page.locator("#v");
  await settled(view);
  const give = (t: string) => view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), t);
  await give(sidecar(`expected = ["${NOBODY}"]\n`));
  await openList(view, "errors");
  await says(view, ONE);
  await rows(view).first().click();
  await expect(details(view).locator(".heading")).toHaveText(REFUSED);
  await give(sidecar(`expected = ["${REFUSED}"]\n`));
  // The item selected stays, no error any more.
  await expect(details(view).locator(".expects")).toHaveText("expected");
  await expect(rows(view)).toHaveText([new RegExp(NOBODY)]);
  await details(view).locator(".expects").click();
  await says(view, NONE);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 500_000));
  await settled(view);
  await says(view, NONE);
  await give(sidecar(""));
  await settled(view);
  await says(view, NONE);
  await give(sidecar('expected_kinds = ["bus/refused"]\n'));
  await says(view, ONE);
});
