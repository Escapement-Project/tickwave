// What a recording's decoders find, kept in the file that the Open page's Save and Send write: the
// record that `tickwave decode --record` writes, so that the file opens with its decoding done.

import { test, expect, type Locator, type Page, type Route } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sendFile, sending } from "./corner.ts";
import { menuButton } from "./menus.ts";
import { addNote } from "./note.ts";

const PAGE = "/dist/site/open.html";
/** One with a decoder, and the same after `tickwave decode --record`. */
const [PLAIN, RECORDED] = ["fixtures/decoding.bundle.tickwave", "fixtures/decoding.record.tickwave"];
const CLI = "../target/release/tickwave";
test.skip(!existsSync(CLI), "needs target/release/tickwave");

let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "decode-kept-"));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

type View = HTMLElement & { settled(): Promise<void>; recipe: string | null };

async function open(page: Page, path: string | string[]): Promise<Locator> {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(path);
  return ready(page);
}

async function ready(page: Page): Promise<Locator> {
  const view = page.locator("#stage tickwave-view");
  await view.evaluate((v) => (v as View).settled());
  await expect.poll(() => view.evaluate((v) => (v as View).recipe)).not.toBeNull();
  return view;
}

async function saved(page: Page, name: string, act: () => Promise<unknown>): Promise<string> {
  const [d] = await Promise.all([page.waitForEvent("download"), act()]);
  const path = join(dir, name);
  await d.saveAs(path);
  return path;
}

const tick = (page: Page) => page.locator("#sending").getByRole("checkbox", { name: "What was decoded too" });
const says = (page: Page) => page.locator("#decoded-says");
const inMenu = (page: Page) => page.getByRole("menuitemcheckbox", { name: "Save what was decoded too" });

/** Whether the recording at `path` holds what its decoders find now, as the command judges that. */
function holds(path: string): boolean {
  try {
    execFileSync(CLI, ["decode", path, "--check", "--full"], { stdio: "pipe" });
    return true;
  } catch (e) {
    expect((e as { status: number }).status).toBe(3);
    return false;
  }
}

test("ticked in Send, what was decoded goes along, and its size is said before the file is written", async ({ page }) => {
  await open(page, PLAIN);
  await sending(page);
  await expect(tick(page)).not.toBeChecked();
  await expect(says(page)).toBeEmpty();
  await tick(page).check();
  await expect(says(page)).toHaveText(/^Adds [\d.]+ (bytes|kB)$/);
  expect(holds(await saved(page, "sent.tickwave", () => sendFile(page)))).toBe(true);

  await sending(page);
  await tick(page).uncheck();
  await expect(says(page)).toBeEmpty();
  expect(holds(await saved(page, "plain.tickwave", () => sendFile(page)))).toBe(false);
});

test("a recording that holds it keeps it through Save until the reader leaves it out", async ({ page }) => {
  expect([holds(PLAIN), holds(RECORDED)]).toEqual([false, true]);
  const view = await open(page, RECORDED);
  await sending(page);
  await expect(tick(page)).toBeChecked();
  await expect(says(page)).toHaveText(/^Adds /);
  await page.keyboard.press("Escape");
  await addNote(view, "Mine");
  expect(holds(await saved(page, "noted.tickwave", () => page.locator("#save").click()))).toBe(true);

  await addNote(view, "Another");
  await menuButton(page.locator("body"), "stage").click();
  await expect(inMenu(page)).toHaveAttribute("aria-checked", "true");
  await expect(inMenu(page)).toContainText(/Adds /);
  await inMenu(page).click();
  await expect(inMenu(page)).toHaveAttribute("aria-checked", "false");
  await expect(inMenu(page)).not.toContainText("Adds");
  await page.keyboard.press("Escape");
  expect(holds(await saved(page, "without.tickwave", () => page.locator("#save").click()))).toBe(false);
});

test("with other decoders than the recording's own was written for, it's decoded again as it's saved", async ({ page }) => {
  const sidecar = join(dir, "decoding.record.annotations.toml");
  const id = execFileSync(CLI, ["info", RECORDED], { encoding: "utf8" }).match(/blake3:[0-9a-f]{64}/)![0];
  const text = `format = "tickwave-annotations/1.1"\nrecording = "decoding.record.tickwave"\nrecording_id = "${id}"\n\n[[decode]]\nid = "link"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n`;
  writeFileSync(sidecar, text);
  const view = await open(page, [RECORDED, sidecar]);
  expect(await view.evaluate((v) => (v as View).recipe)).toContain('"link"');
  await sending(page);
  await expect(tick(page)).toBeChecked();
  expect(holds(await saved(page, "changed.tickwave", () => sendFile(page)))).toBe(true);
});

test("until it's decoded the page says how far that is, a tick taken back stops it, and what fails is said", async ({ page }) => {
  let held: (() => Promise<void>)[] = [];
  await page.route("**/tickwave-convert.wasm", (r) => void held.push(() => r.continue().catch(() => {})));
  await open(page, PLAIN);
  await sending(page);
  await tick(page).check();
  await expect(says(page)).toHaveText("Decoding");
  for (let i = 0; i < 3; i++) {
    await tick(page).uncheck();
    await expect(says(page)).toBeEmpty();
    await tick(page).check();
  }
  await tick(page).uncheck();
  for (const go of held) await go();
  held = [];
  await tick(page).check();
  await expect(says(page)).toHaveText("Decoding");
  await expect.poll(() => held.length).toBeGreaterThan(0);
  const file = saved(page, "waited.tickwave", () => sendFile(page));
  // Send waits for it.
  await page.unroute("**/tickwave-convert.wasm");
  for (const go of held) await go();
  expect(holds(await file)).toBe(true);

  const gone = (r: Route) => r.fulfill({ status: 404 });
  await open(page, PLAIN);
  await sending(page);
  await page.route("**/tickwave-convert.wasm", gone);
  await tick(page).check();
  await expect(says(page)).toHaveText(/^It can't be decoded: /);
  // Nor could the page read the notes.
  await open(page, PLAIN);
  await sending(page);
  await tick(page).check();
  await expect(says(page)).toHaveText(/^It can't be decoded: /);
});

test("a recording by its address has the tick in Send alone, as its Save writes the notes; one without decoders has none", async ({ page }) => {
  await page.goto(`${PAGE}?src=../../${PLAIN}`);
  const view = await ready(page);
  await sending(page);
  await tick(page).check();
  await expect(says(page)).toHaveText(/^Adds /);
  expect(holds(await saved(page, "address.tickwave", () => sendFile(page)))).toBe(true);
  await addNote(view, "Mine");
  await menuButton(page.locator("body"), "stage").click();
  await expect(page.getByRole("menuitem", { name: "Discard the changes" })).toBeVisible();
  await expect(inMenu(page)).toHaveCount(0);

  await page.goto(PAGE);
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  await sending(page);
  await expect(page.locator("#file-says")).toHaveText("Its 5 notes go along");
  await expect(tick(page)).toBeHidden();
});
