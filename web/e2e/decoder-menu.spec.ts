// What a right click on a decoder's row offers, and a decoder that is hidden: its row gone while it goes
// on, brought back by + Row and by a link, and saved so with the recording. Which rows a view has then is
// testdata/view/rows.json's, and what is saved of it testdata/view/carry.json's.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { about, entry as inName } from "./corner.ts";
import { addingRow } from "./menus.ts";
import { rowMiddle, rowNames } from "./rows.ts";
import { details, entry, list, openList, rows as listed } from "./shelf.ts";

type Viewer = HTMLElement & { settled(): Promise<void>; recipe: string | null; decoders: { id: string }[]; get selectedItem(): { citation: string } | null; set selectedItem(citation: string | null); show(id: string): Promise<void> };

const CJTAG = "src=fixtures/cjtag.record.tickwave&window=12000%2014000";
const JTAG_ON_CJTAG = readFileSync(new URL("../fixtures/cjtag.recipe.toml", import.meta.url), "utf8");
/** A bus with a clock's decoder on one of its wires, two rows that can trade places. */
const I2C = '[[decode]]\nid = "bus"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n';

const PLACES = ["Move up", "Move down", "Keep it at the top"];

const settled = (view: Locator) => view.evaluate((v) => (v as Viewer).settled());
const menu = (view: Locator) => view.getByRole("menu");
const items = (view: Locator) => menu(view).getByRole("menuitem");
const item = (view: Locator, label: string) => menu(view).getByRole("menuitem", { name: label });
const labels = (view: Locator) => items(view).locator(".label").allTextContents();
const nameOf = (view: Locator, name: string) => view.locator('[part~="row-name"]').getByRole("button", { name, exact: true });
const ids = (view: Locator) => view.evaluate((v) => (v as Viewer).decoders.map((d) => d.id));

/** The view at `query`, decoding what `recipe` says, once the row `first` has a name. */
async function open(page: Page, query: string, recipe: string, first: string): Promise<Locator> {
  await page.goto(`/e2e/pages/view.html?open&editor&${query}`);
  const view = page.locator("#v");
  await settled(view);
  await view.evaluate((v, r) => void ((v as Viewer).recipe = r), recipe);
  await expect(nameOf(view, first)).toBeVisible({ timeout: 30_000 });
  await settled(view);
  return view;
}

async function ask(view: Locator, name: string): Promise<void> {
  await nameOf(view, name).click({ button: "right" });
  await expect(menu(view).locator(".of")).toHaveText(name);
}

/** Takes `label` from the menu of the row `name`. */
async function take(view: Locator, name: string, label: string): Promise<void> {
  await ask(view, name);
  await item(view, label).click();
  await expect(menu(view)).toBeHidden();
  await settled(view);
}

/** What `+ Row` lists as hidden, by name. */
async function hidden(page: Page, view: Locator): Promise<string[]> {
  const sheet = await addingRow(view);
  await expect(sheet.getByRole("option").first()).toBeVisible();
  const names = await sheet.getByRole("option").filter({ hasText: "hidden now" }).locator(".label").allTextContents();
  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();
  return names;
}
const bringBack = async (view: Locator, name: string) => (await addingRow(view)).getByRole("option").filter({ hasText: "hidden now" }).filter({ hasText: name }).click();

test("a right click on a decoder's name has its settings, its rows, its list, its place, hiding it and taking it off", async ({ page }) => {
  const view = await open(page, CJTAG, JTAG_ON_CJTAG, "JTAG");
  await ask(view, "cJTAG");
  expect(await labels(view)).toEqual(["Settings…", "Show its wires and rows", "List what it found", ...PLACES, "Hide it", "Take it off"]);
  await item(view, "Settings…").click();
  const form = view.locator(".decoder-dialog");
  await expect(form.locator("h2")).toHaveText("cJTAG");
  await page.keyboard.press("Escape");
  await expect(form).toBeHidden();
  await expect(nameOf(view, "cJTAG")).toBeFocused();

  const folded = await rowNames(view);
  await take(view, "cJTAG", "Show its wires and rows");
  await expect.poll(async () => (await rowNames(view)).length).toBeGreaterThan(folded.length);
  await take(view, "cJTAG", "Fold into one row");
  await expect.poll(() => rowNames(view)).toEqual(folded);

  await take(view, "JTAG", "List what it found");
  await expect(list(view)).toBeVisible();
  await expect(entry(view, "jtag")).toHaveAttribute("aria-expanded", "true");
  await take(view, "JTAG", "Shut its list");
  await expect(list(view)).toBeHidden();
});

test("a decoder's menu opens on the empty part of its row and by a key at its name, and its name still opens its settings after", async ({ page, browserName }) => {
  const view = await open(page, "src=fixtures/i2c.tickwave&window=0%2090000", I2C, "I2C");
  const plot = (await view.locator(".drawing").boundingBox())!;
  await page.mouse.click(plot.x + 400, plot.y + (await rowMiddle(view, "I2C")), { button: "right" });
  await expect(menu(view).locator(".of")).toHaveText("I2C");
  await page.keyboard.press("Escape");
  // That of the row that has the focus, not of the item selected.
  await openList(view, "bus");
  await listed(view).nth(1).click();
  await expect(details(view)).toBeVisible();
  await nameOf(view, "I2C").focus();
  for (let k = 0; k < 2; k++) {
    // Playwright's Firefox sends no contextmenu for the key.
    if (browserName === "firefox") await nameOf(view, "I2C").dispatchEvent("contextmenu", { button: 0, bubbles: true, cancelable: true });
    else await page.keyboard.press("Shift+F10");
    await expect(menu(view).locator(".of")).toHaveText("I2C");
    await expect(item(view, "Settings…")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(nameOf(view, "I2C")).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await expect(view.locator(".decoder-dialog h2")).toHaveText("I2C");
});

test("a channel's name has the menu its row has, with its place", async ({ page }) => {
  const view = await open(page, "src=fixtures/i2c.tickwave", I2C, "I2C");
  await take(view, "I2C", "Hide it");
  await ask(view, "SDA");
  expect((await labels(view)).slice(-4)).toEqual([...PLACES, "Hide it"]);
  await item(view, "Move up").click();
  await expect.poll(() => rowNames(view)).toEqual(["SDA", "SCL"]);
});

test("one that is hidden goes on: its wires stand by themselves, its list and its items stay, and only a link or + Row brings its row back", async ({ page }) => {
  const view = await open(page, "src=fixtures/i2c.tickwave", I2C, "I2C");
  const all = await rowNames(view);
  await take(view, "I2C", "Hide it");
  await expect(nameOf(view, "I2C")).toHaveCount(0);
  await expect.poll(() => rowNames(view)).toEqual(["SCL", "SDA"]);
  expect(await ids(view)).toEqual(["bus"]);
  expect(await hidden(page, view)).toEqual(["I2C"]);

  await openList(view, "bus");
  await listed(view).nth(1).click();
  await expect(details(view)).toBeVisible();
  await settled(view);
  await expect(nameOf(view, "I2C")).toHaveCount(0);

  const cited = await view.evaluate((v) => (v as Viewer).selectedItem!.citation);
  await bringBack(view, "I2C");
  await expect.poll(() => rowNames(view)).toEqual(all);
  expect(await hidden(page, view)).toEqual([]);

  await take(view, "I2C", "Hide it");
  await view.evaluate((v, id) => void ((v as Viewer).selectedItem = id), cited);
  await expect(nameOf(view, "I2C")).toBeVisible();
});

test("a note that cites an item, and a link to one, bring the row back of the decoder it's of", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/sessions.bundle.tickwave");
  const view = page.locator("#v");
  const sessions = nameOf(view, "SWD sessions");
  await expect(sessions).toBeVisible({ timeout: 30_000 });
  await settled(view);
  for (const id of ["member", "sessions/transfer/377278181"]) {
    await take(view, "SWD sessions", "Hide it");
    await expect(sessions).toHaveCount(0);
    await view.evaluate((v, id) => (v as Viewer).show(id), id);
    await expect(sessions).toBeVisible();
  }
});

test("a link on a card, to an item far out of the window, leaves its decoder hidden", async ({ page }) => {
  const adi = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  const view = await open(page, "src=fixtures/swd-long.record.tickwave&window=48000000%2048060000", adi, "ADIv5");
  const picked = () => view.evaluate((v) => (v as Viewer).selectedItem?.citation);
  await view.evaluate((v) => void ((v as Viewer).selectedItem = "adi/ap-read/48015758"));
  await expect.poll(picked, { timeout: 20_000 }).toBe("adi/ap-read/48015758");
  await take(view, "ADIv5", "Hide it");
  // The write that chose its bank, 48 ms back.
  await details(view).locator('.linked button.link[title="adi/dp-write/2152"]').click({ timeout: 20_000 });
  await expect.poll(picked, { timeout: 20_000 }).toBe("adi/dp-write/2152");
  await settled(view);
  await expect(nameOf(view, "ADIv5")).toHaveCount(0);
});

test("a stack whose first decoder is hidden stands on the wires that read, and the last row can't be hidden", async ({ page }) => {
  const view = await open(page, CJTAG, JTAG_ON_CJTAG, "JTAG");
  await nameOf(view, "cJTAG").click();
  await view.locator(".decoder-dialog").getByRole("button", { name: "Hide it" }).click();
  await expect(view.locator(".decoder-dialog")).toBeHidden();
  await expect(nameOf(view, "cJTAG")).toHaveCount(0);
  await expect(nameOf(view, "JTAG")).toBeVisible();
  // No other row goes with it: the wires stay in sight, though one alone on its wires folds them away.
  expect(await rowNames(view)).toEqual(["TCKC", "TMSC", "JTAG, on cJTAG"]);
  expect(await ids(view)).toEqual(["cjtag", "jtag"]);
  await take(view, "JTAG", "Hide it");
  await expect.poll(() => rowNames(view)).toEqual(["TCKC", "TMSC"]);
  await take(view, "TCKC", "Hide it");
  await ask(view, "TMSC");
  await expect(item(view, "Hide it")).toHaveAttribute("aria-disabled", "true");
  await expect(item(view, "Hide it").locator(".why")).toHaveText("the only row");
  await page.keyboard.press("Escape");
  expect(await hidden(page, view)).toEqual(["TCKC", "cJTAG", "JTAG"]);
});

test("another recording has its decoders' rows, though one of that name was hidden in the last", async ({ page }) => {
  const view = await open(page, "src=fixtures/i2c.tickwave", I2C, "I2C");
  await take(view, "I2C", "Hide it");
  await view.evaluate((v, r) => {
    v.setAttribute("src", "../../fixtures/i2c.tickwave?again");
    (v as Viewer).recipe = r;
  }, I2C);
  await expect(nameOf(view, "I2C")).toBeVisible({ timeout: 20_000 });
});

test("taken off, a decoder goes with what reads it, and put on again it has its row", async ({ page }) => {
  const view = await open(page, CJTAG, JTAG_ON_CJTAG, "JTAG");
  await take(view, "JTAG", "Hide it");
  await take(view, "cJTAG", "Take it off");
  await expect.poll(() => ids(view)).toEqual([]);
  await expect.poll(() => rowNames(view)).toEqual(["TCKC", "TMSC"]);
  expect(await hidden(page, view)).toEqual([]);
  await view.evaluate((v, r) => void ((v as Viewer).recipe = r), JTAG_ON_CJTAG);
  await expect(nameOf(view, "JTAG")).toBeVisible();
});

test("a stretch between the cursors comes first where it's asked for on a decoder's row", async ({ page }) => {
  const view = await open(page, "src=fixtures/i2c.tickwave&window=0%2090000", I2C, "I2C");
  const plot = (await view.locator(".drawing").boundingBox())!;
  const y = plot.y + (await rowMiddle(view, "I2C"));
  await page.mouse.move(plot.x + 300, plot.y + 5);
  await page.mouse.down();
  await page.mouse.move(plot.x + 500, plot.y + 5, { steps: 4 });
  await page.mouse.up();
  await page.mouse.click(plot.x + 400, y, { button: "right" });
  await expect(menu(view).locator(".of")).toHaveText([/^A to B, /, "I2C"]);
  const all = await labels(view);
  expect(all.slice(all.indexOf("Settings…"))).toEqual(["Settings…", "Fold into one row", "List what it found", ...PLACES, "Hide it", "Take it off"]);
  expect(all.indexOf("Settings…")).toBeGreaterThan(0);
});

test("a view in an article has no menu at a decoder's name", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&src=fixtures/sessions.bundle.tickwave");
  const view = page.locator("#v");
  await settled(view);
  const plot = (await view.locator(".drawing").boundingBox())!;
  await page.mouse.click(plot.x + 20, plot.y + (await rowMiddle(view, "SWD")), { button: "right" });
  await expect(menu(view)).toBeHidden();
});

test.describe("on the Open page", () => {
  let dir = "";
  test.beforeAll(() => void (dir = mkdtempSync(join(tmpdir(), "decoder-menu-"))));
  test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

  const OPENS = "Save how it opens";
  async function opened(page: Page, file: string): Promise<Locator> {
    await page.goto("/dist/site/open.html");
    await page.locator("#files").setInputFiles(file);
    const view = page.locator("#stage tickwave-view");
    await settled(view);
    return view;
  }
  async function saved(page: Page, name: string): Promise<string> {
    await about(page);
    const [d] = await Promise.all([page.waitForEvent("download"), inName(page, OPENS).click()]);
    const path = join(dir, name);
    await d.saveAs(path);
    return path;
  }
  /** What the `[view]` table of the sidecar in the recording at `path` hides of the decoders. */
  const hides = (path: string) => {
    const read = (...of: string[]) => execFileSync(process.execPath, ["scripts/bundled.ts", path, ...of], { encoding: "utf8" });
    return /^hidden_decoders = .*$/m.exec(read((JSON.parse(read()) as string[]).find((f) => f.endsWith(".toml"))!))?.[0] ?? null;
  };

  test("a recording saved with a decoder hidden opens so, and as before once it is back", async ({ page }) => {
    let view = await opened(page, "fixtures/sessions.bundle.tickwave");
    await expect(nameOf(view, "SWD")).toBeVisible({ timeout: 30_000 });
    const all = await rowNames(view);
    await take(view, "SWD", "Hide it");
    const without = await rowNames(view);
    expect(all).toContain("SWD");
    expect(without).toEqual(["SWCLK", "SWDIO", "SWD sessions, on SWD"]);
    await expect(page.locator("#name")).not.toHaveClass(/unsaved/);
    const first = await saved(page, "hidden.tickwave");
    await expect(page.locator("#edit-state")).toHaveAttribute("title", /with 1 decoder hidden\.$/);
    expect(hides(first)).toBe('hidden_decoders = ["swd"]');

    view = await opened(page, first);
    await expect.poll(() => rowNames(view), { timeout: 30_000 }).toEqual(without);
    await about(page);
    await expect(inName(page, OPENS)).toHaveCount(0);
    await page.keyboard.press("Escape");
    expect(await hidden(page, view)).toEqual(["SWD"]);
    await take(view, "SWD sessions", "Hide it");
    await expect.poll(() => rowNames(view)).toEqual(["SWCLK", "SWDIO"]);
    await about(page);
    await inName(page, "Reset the view to how it was saved").click();
    await expect.poll(() => rowNames(view)).toEqual(without);
    await about(page);
    await inName(page, "Go back to how I had the view").click();
    await expect.poll(() => rowNames(view)).toEqual(["SWCLK", "SWDIO"]);
    await bringBack(view, "SWD sessions");
    await expect(nameOf(view, "SWD sessions")).toBeVisible();
    await bringBack(view, "SWD");
    await expect.poll(() => rowNames(view)).toEqual(all);
    expect(hides(await saved(page, "back.tickwave"))).toBeNull();
  });

  test("the only decoder, saved hidden, opens by itself as it is brought back", async ({ page }) => {
    let view = await opened(page, "fixtures/decoding.record.tickwave");
    await take(view, "SWD", "Hide it");
    view = await opened(page, await saved(page, "alone.tickwave"));
    await expect.poll(() => rowNames(view), { timeout: 30_000 }).toEqual(["SWCLK", "SWDIO"]);
    await bringBack(view, "SWD");
    await expect.poll(async () => (await rowNames(view)).slice(0, 3)).toEqual(["SWD, transfers", "SWCLK", "SWDIO"]);
  });
});

test.describe("a touch screen", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a finger that rests on a decoder's name opens its menu alone, and a tap its settings", async ({ page, browserName }) => {
    test.skip(browserName !== "chromium", "a touch that rests is driven through Chromium's DevTools protocol");
    const view = await open(page, "src=fixtures/i2c.tickwave", I2C, "I2C");
    const b = (await nameOf(view, "I2C").boundingBox())!;
    const at = { x: b.x + 10, y: b.y + b.height / 2 };
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at] });
    await expect(menu(view)).toBeVisible();
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await settled(view);
    await expect(menu(view)).toBeVisible();
    await expect(view.locator(".decoder-dialog")).toBeHidden();
    await page.touchscreen.tap(200, 20);
    await expect(menu(view)).toBeHidden();
    await page.touchscreen.tap(at.x, at.y);
    await expect(view.locator(".decoder-dialog h2")).toHaveText("I2C");
  });
});
