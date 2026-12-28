// A decoded view's side panel, on e2e/pages/view.html: SWD over the fixtures scripts/generate.ts
// writes, with a decode record (decoding.record.tickwave) and without (decoding.bundle.tickwave);
// the panel's tabs and keys, the moves its actions make, `selectedItem` set by citation,
// `decoders` and `tickwave-decode`, and the line on the decode record.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { answered, hold, holdable, letGo, waiting } from "./held-decode.ts";
import { fromMenu, menuButton, menuItems, pick, pickerButton, pickerField, pickerOptions } from "./menus.ts";
import type { LaneAnswer } from "../src/decode/protocol.ts";

const VIEW = "/e2e/pages/view.html";
const RECORD = "fixtures/decoding.record.tickwave";
const BUNDLE = "fixtures/decoding.bundle.tickwave";
const LONG = "fixtures/swd-long.tickwave";
const CLI = "../target/release/tickwave";

test.skip(![RECORD, BUNDLE, LONG, CLI].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

/** The capture's first read, the transfer that reads DPIDR, and the next, a write, past it. */
const READ = { start: 377_000_000, end: 377_150_000 };
const READ_LABEL = "Read DP 0x00: OK, 0x6BA02477";

/** Records every `tickwave-item` and `tickwave-decode` the view fires, and what the page copies. */
async function listen(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as { items: unknown[]; decodes: unknown[]; copied: string[] };
    w.items = [];
    w.decodes = [];
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void w.copied.push(t) } });
    document.addEventListener("DOMContentLoaded", () => {
      const v = document.querySelector("#v")!;
      v.addEventListener("tickwave-item", (e) => w.items.push((e as CustomEvent).detail));
      v.addEventListener("tickwave-decode", (e) => w.decodes.push((e as CustomEvent).detail));
    });
  });
}

const seen = <T>(page: Page, what: "items" | "decodes" | "copied") => page.evaluate((k) => (window as unknown as Record<string, unknown[]>)[k], what) as Promise<T[]>;

/** The view `query` sets up, open and drawn. Its panel opens under the plot, as these tests
 * measure it, unless `beside`. */
async function open(page: Page, query: string, beside = false): Promise<Locator> {
  await listen(page);
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  if (!beside) await view.evaluate((v) => (v as HTMLElement).style.setProperty("--tickwave-panel-beside", "none"));
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const win = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const item = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string; kind: string; start: number; end: number | null; label: string } | null }).selectedItem);
async function closedItem(view: Locator) {
  const selected = await item(view);
  if (!selected || selected.end === null) throw new Error("expected a closed item");
  return { ...selected, end: selected.end };
}

const active = (view: Locator) => view.evaluate((v) => {
  const a = v.shadowRoot!.activeElement as HTMLElement | null;
  return a ? `${a.getAttribute("role") ?? a.className}:${a.textContent?.trim()}` : null;
});

/** Clicks the first track's first lane at tick `t`: the lane just under the channel rows. */
async function clickTrack(page: Page, view: Locator, t: number): Promise<void> {
  const at = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    const [a, b] = [c.width * 0.4, c.width * 0.6];
    const [ta, tb] = [tickAt(a), tickAt(b)];
    const handles = [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part="row-handle"]')];
    return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + handles.at(-1)!.offsetTop + 16 };
  }, t);
  await page.mouse.click(at.x, at.y);
}

/** The item selected, once the decode has told it. */
async function picked(view: Locator): Promise<{ citation: string; kind: string; start: number; end: number; label: string }> {
  await expect.poll(() => item(view)).not.toBeNull();
  return closedItem(view);
}

const canvasTop = (view: Locator) => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect().top);

test("a click on a box opens the panel under the rows at the item, which stays put as the view grows; its copies take the citation and the tab", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const panel = view.locator(".panel");
  await expect(panel).toBeHidden();
  const [top, height] = [await canvasTop(view), await view.evaluate((v) => (v as HTMLElement).offsetHeight)];
  await clickTrack(page, view, 377_120_000);
  await expect(panel).toBeVisible();
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Selected");
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  const citation = (await panel.locator(".citation").textContent())!;
  expect(citation).toMatch(/^wire\/transfer\/\d+$/);
  expect(await canvasTop(view)).toBe(top);
  expect(await view.evaluate((v) => (v as HTMLElement).offsetHeight)).toBeGreaterThan(height + 12 * 18);
  expect(await win(view)).toEqual(READ);
  expect(await item(view)).toMatchObject({ citation, label: READ_LABEL });
  await fromMenu(view, "selected", "Copy the citation");
  await fromMenu(view, "selected", "Copy as text");
  const copied = await seen<string>(page, "copied");
  expect(copied[0]).toBe(citation);
  expect(copied[1].split("\n")).toContain(citation);
  expect(copied[1].split("\n")[0]).toBe(READ_LABEL);
});

test("--tickwave-panel-lines sets the panel's lines, read again as the view resizes", async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 900 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("--tickwave-panel-lines: 5")}`);
  await clickTrack(page, view, 377_120_000);
  const body = view.locator(".panel .body");
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBe(5 * 18);
  // A page's rule changing it with the width takes effect on the resize.
  await view.evaluate((v) => (v as HTMLElement).style.setProperty("--tickwave-panel-lines", "8"));
  await page.setViewportSize({ width: 1000, height: 900 });
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBe(8 * 18);
});

/** The Panel button's box, and whether it says the panel is open. */
const panelButton = (view: Locator) => view.locator(".toolbar button.panel-open");

test("the Panel button opens the panel and puts it away, the selection kept and the button where it was, and a click on a box opens it again; the body takes its content's height up to 24 lines", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const panel = view.locator(".panel");
  const body = panel.locator(".body");
  const button = panelButton(view);
  await expect(button).toHaveText("Panel");
  await expect(button).toHaveAttribute("aria-expanded", "false");
  const at = await button.boundingBox();
  await button.click();
  await expect(panel).toBeVisible();
  await expect(button).toHaveAttribute("aria-expanded", "true");
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Selected");
  // Nothing selected: a line saying so, the body no taller.
  await expect(body).toContainText("Select an item");
  const short = await body.evaluate((b) => b.getBoundingClientRect().height);
  expect(short).toBeLessThan(3 * 18);
  // An item in full: taller, up to the limit. The panel is in sight, so the plot says nothing.
  await clickTrack(page, view, 377_120_000);
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBeGreaterThan(short);
  expect(await body.evaluate((b) => b.getBoundingClientRect().height)).toBeLessThanOrEqual(24 * 18);
  expect(await view.locator(".hint").textContent()).toBe("");
  // A window of more transfers than the limit holds: 24 lines.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 379_000_000));
  await settled(view);
  await view.locator("[role=tab][data-tab=list]").click();
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBe(24 * 18);
  await view.locator("[role=tab][data-tab=selected]").click();
  await button.click();
  await expect(panel).toBeHidden();
  await expect(button).toHaveAttribute("aria-expanded", "false");
  expect((await item(view))?.label).toBe(READ_LABEL);
  expect(await button.boundingBox()).toEqual(at);
  await button.click();
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  // Put away, a click on a box opens it again.
  await button.click();
  await expect(panel).toBeHidden();
  await clickTrack(page, view, 377_120_000);
  await expect(body).toBeVisible();
  await expect(button).toHaveAttribute("aria-expanded", "true");
});

test("the List's menu copies the rows it shows as text, a header naming each column and then a row a line, the time a plain number of milliseconds, its columns tab-separated, and says it copied; Download saves the same; a kind left out of the Kinds list leaves its rows out of both", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=377000000%20379000000`);
  await clickTrack(page, view, 377_120_000);
  await view.locator("[role=tab][data-tab=list]").click();
  const body = view.locator(".panel .body");
  const picked = body.locator(".row.picked");
  await expect(picked).toBeVisible();
  await fromMenu(view, "list", "Copy the rows");
  await expect.poll(async () => (await seen<string>(page, "copied")).length).toBe(1);
  const text = (await seen<string>(page, "copied"))[0];
  await expect(body.locator(".tab-bar .grow")).toHaveText(`Copied ${(text.split("\n").length - 2).toLocaleString("en-US")} rows`);
  const lines = text.split("\n").slice(0, -1);
  expect(lines[0]).toBe("time (ms)\tkind\tlabel\tmarked");
  // Each time a plain ASCII number of milliseconds; a label keeps its own characters, as a WAIT
  // run's "µs" does.
  expect(lines.slice(1).filter((l) => !/^\d+\.\d+\t/.test(l))).toEqual([]);
  expect(lines.slice(1)).toHaveLength(Number(await picked.getAttribute("aria-setsize")));
  // The selected read's row: its start at 1 ns a tick, in milliseconds, then as the List shows it.
  const kind = picked.locator(".kind");
  const columns = [
    "377.094557",
    ...((await kind.count()) > 0 ? [await kind.textContent()] : []),
    await picked.locator(".label").textContent(),
    (await picked.locator(".mark").count()) > 0 ? "!" : "",
  ];
  expect(lines[Number(await picked.getAttribute("aria-posinset"))].split("\t")).toEqual(columns);
  expect(columns[columns.length - 2]).toBe(READ_LABEL);
  const download = page.waitForEvent("download");
  await fromMenu(view, "list", "Download as wire.tsv");
  const saved = await download;
  expect(saved.suggestedFilename()).toBe("wire.tsv");
  expect(readFileSync((await saved.path())!, "utf8")).toBe(text);
  // Transfers left out: the copy holds the other kinds' rows alone.
  await expect(pickerButton(view, "list")).toHaveAccessibleName(/^Kinds: all \d+: /);
  await pick(view, "list", "transfer", /^transfer$/);
  await page.keyboard.press("Escape");
  await expect(pickerButton(view, "list")).toHaveAccessibleName(/^Kinds: \d+ of \d+: /);
  await fromMenu(view, "list", "Copy the rows");
  await expect.poll(async () => (await seen<string>(page, "copied")).length).toBe(2);
  const rest = (await seen<string>(page, "copied"))[1].split("\n").slice(0, -1);
  expect(rest.length > 1 && rest.length < lines.length, `${rest.length} of ${lines.length}`).toBe(true);
  expect(rest.filter((l) => l.split("\t")[1] === "transfer")).toEqual([]);
});

test("zoomed out, the List says to zoom in, its menu's Copy and Download disabled; a kind toggled with the keys in the Kinds list keeps it open, Escape gives the focus back to Kinds, and Tab goes on to the menu", async ({ page }) => {
  // swd-long's whole recording, whose transfers the window counts.
  const view = await open(page, "src=fixtures/swd-long.record.tickwave");
  await view.locator(".toolbar button.panel-open").click();
  await view.locator("[role=tab][data-tab=list]").click();
  const body = view.locator(".panel .body");
  await expect(body.locator(".note")).toHaveText("Zoom in to list items.");
  await menuButton(view, "list").click();
  await expect(menuItems(view, "list")).toHaveCount(2);
  for (const k of [0, 1]) await expect(menuItems(view, "list").nth(k)).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(47_981_626, 48_041_626));
  await settled(view);
  await menuButton(view, "list").click();
  await expect(menuItems(view, "list").first()).not.toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await expect(menuButton(view, "list")).toBeFocused();
  // The Kinds list by the keys: down opens it, typing filters it, Enter ticks and it stays.
  const kinds = pickerButton(view, "list");
  await kinds.focus();
  await page.keyboard.press("ArrowDown");
  await expect(pickerField(view, "list")).toBeFocused();
  await page.keyboard.type("transfer");
  await expect(pickerOptions(view, "list").first()).toHaveText(/^✓transfer$/);
  await page.keyboard.press("Enter");
  await expect(pickerOptions(view, "list").first()).toHaveAttribute("aria-selected", "false");
  await expect(pickerField(view, "list")).toBeFocused();
  await expect(kinds).toHaveAccessibleName(/^Kinds: 11 of 12: /);
  await page.keyboard.press("Escape");
  await expect(kinds).toBeFocused();
  await expect(kinds).toHaveAttribute("aria-expanded", "false");
  await page.keyboard.press("Tab");
  await expect(menuButton(view, "list")).toBeFocused();
});

test("over a recording with nothing to decode, the Panel button says where to add a decoder, and the toolbar's Add decoder… adds one; no decode loads before it", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (r) => asked.push(r.url()));
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  expect(asked.filter((u) => u.includes("tickwave-decode"))).toEqual([]);
  await panelButton(view).click();
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Selected");
  const body = view.locator(".panel .body");
  await expect(body).toContainText("Nothing decoded yet: add a decoder with Add decoder… in the ⋯ menu beside Panel.");
  expect(asked.filter((u) => u.includes("tickwave-decode"))).toEqual([]);
  await fromMenu(view, "toolbar", "Add decoder…");
  const d = view.locator("dialog.decoder-dialog");
  await d.locator("input.find").fill("swd");
  await d.locator("[role=option]").filter({ has: page.locator(".label", { hasText: /^SWD$/ }) }).click();
  await d.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { decoder: string }[] }).decoders.map((d) => d.decoder))).toEqual(["swd"]);
  await expect(d).toBeHidden();
  await expect(view.locator(".track-name > button.name")).toHaveAttribute("aria-label", "SWD");
  await expect(body).toContainText("Select an item on a track to see it here.");
});

/** Counts each `op` the page asks its decode worker, set up before it loads. */
async function counted(page: Page): Promise<(op: string) => Promise<number>> {
  await page.addInitScript(() => {
    const asked = ((window as unknown as { asked: Record<string, number> }).asked = {});
    const post = Worker.prototype.postMessage as (this: Worker, ...a: unknown[]) => void;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string }, ...rest: unknown[]) {
      if (m.op) (asked as Record<string, number>)[m.op] = ((asked as Record<string, number>)[m.op] ?? 0) + 1;
      post.call(this, m, ...rest);
    };
  });
  return (op) => page.evaluate((op) => (window as unknown as { asked: Record<string, number> }).asked[op] ?? 0, op);
}

for (const [what, start] of [
  ["Add decoder… opened and put away", async (page: Page, view: Locator) => {
    await fromMenu(view, "toolbar", "Add decoder…");
    await expect(view.locator("dialog.decoder-dialog input.find")).toBeFocused();
    await page.keyboard.press("Escape");
  }],
  ["a recipe refused", async (_: Page, view: Locator) => {
    await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "none", SWDIO = "SWDIO" }\n'));
    await expect(view.locator(".notice")).toBeVisible();
  }],
] as const) {
  test(`the List asks once and rests over a decode that holds no analysis: ${what}`, async ({ page }) => {
    const asked = await counted(page);
    const view = await open(page, "src=fixtures/identify-swd.tickwave");
    await start(page, view);
    await panelButton(view).click();
    await view.locator("[role=tab]", { hasText: "List" }).click();
    await expect(view.locator(".panel .tab-note")).toHaveText("No items here.");
    const before = await asked("list");
    expect(before).toBeGreaterThan(0);
    // Each answer draws the rows, which asked again at once: a round trip for each frame.
    await page.evaluate(async () => { for (let i = 0; i < 30; i++) await new Promise((r) => requestAnimationFrame(r)); });
    expect(await asked("list")).toBe(before);
  });
}

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a tap on a box keeps the page where it is and says the details are below; the Panel button brings the panel into sight", async ({ page }) => {
    // Low on the page, as under a page's prose: its tracks on screen, its panel under the foot.
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-top: 480px")}`);
    const scrolled = () => page.evaluate(() => window.scrollY);
    const before = await scrolled();
    // The read's box in SWD's first lane: its track of five rows and the parts' row, 24 px each,
    // last before the axis and the 2 px over it.
    const at = await view.evaluate((v, t) => {
      const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
      const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
      const [a, b] = [c.width * 0.4, c.width * 0.6];
      const [ta, tb] = [tickAt(a), tickAt(b)];
      return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + c.height - 26 - 6 * 24 + 12 };
    }, 377_120_000);
    await page.touchscreen.tap(at.x, at.y);
    await expect.poll(async () => (await item(view))?.label).toBe(READ_LABEL);
    const panel = view.locator(".panel");
    await expect(view.locator(".hint")).toHaveText("The item's details are below");
    await expect(view.locator(".hint")).toHaveClass(/shown/);
    expect(await scrolled()).toBe(before);
    expect(await panel.evaluate((p) => p.getBoundingClientRect().top)).toBeGreaterThanOrEqual(844);
    // Put away and opened again from the toolbar: the page scrolls to it.
    await panelButton(view).tap();
    await expect(panel).toBeHidden();
    await panelButton(view).tap();
    // Into sight to the pixel: Chromium scrolls the page by whole pixels, so a foot that lies a
    // fraction into one can stop up to half a pixel past the screen's edge.
    await expect.poll(() => panel.evaluate((p) => p.getBoundingClientRect().bottom)).toBeLessThanOrEqual(844.5);
    expect(await scrolled()).toBeGreaterThan(before);
  });
});

/** The box of the view's part `sel`, in the window. */
const rectOf = (view: Locator, sel: string) => view.evaluate((v, s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().toJSON() as DOMRect, sel);

test("the toolbar sticks under the page's offset while the plot is on screen, its height and controls as they were, and goes with the plot once its foot passes the toolbar's", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-bottom: 1500px; --tickwave-toolbar-top: 40px")}`);
  await view.locator(".toolbar button.panel-open").click();
  await expect(view.locator(".panel")).toBeVisible();
  const [bar, fit] = [await rectOf(view, ".toolbar"), await rectOf(view, ".toolbar .menu-button")];
  // The view's top 100 px past the offset: the toolbar at the offset, the plot still under it.
  await page.evaluate((y) => window.scrollBy(0, y), bar.top - 40 + 100);
  const stuck = await rectOf(view, ".toolbar");
  expect([stuck.top, stuck.height]).toEqual([40, bar.height]);
  expect((await rectOf(view, ".toolbar .menu-button")).top - stuck.top).toBe(fit.top - bar.top);
  expect((await rectOf(view, ".plot")).bottom).toBeGreaterThan(stuck.bottom);
  // The plot's foot 50 px past the toolbar's: the toolbar goes with it, hiding none of its rows.
  await page.evaluate((y) => window.scrollBy(0, y), (await rectOf(view, ".plot")).bottom - stuck.bottom + 50);
  const [gone, plot] = [await rectOf(view, ".toolbar"), await rectOf(view, ".plot")];
  expect(gone.top).toBeLessThan(40);
  expect(gone.bottom).toBeLessThanOrEqual(plot.bottom + 0.5);
});

test("the stuck toolbar has a hairline under it, taking no height: none at rest, there while rows pass under it, gone once the plot's foot carries it up", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const style = "margin-bottom: 1500px; --tickwave-toolbar-top: 40px; --hair: rgb(200, 0, 0)";
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent(style)}`);
  await view.locator(".toolbar button.panel-open").click();
  await expect(view.locator(".panel")).toBeVisible();
  const shadow = () => view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".toolbar")!).boxShadow);
  const bar = await rectOf(view, ".toolbar");
  expect(await shadow()).toBe("none");
  await page.evaluate((y) => window.scrollBy(0, y), bar.top - 40 + 100);
  await expect.poll(shadow).toContain("rgb(200, 0, 0)");
  const stuck = await rectOf(view, ".toolbar");
  expect([stuck.top, stuck.height]).toEqual([40, bar.height]);
  await page.evaluate((y) => window.scrollBy(0, y), (await rectOf(view, ".plot")).bottom - stuck.bottom + 50);
  await expect.poll(async () => (await rectOf(view, ".toolbar")).top).toBeLessThan(40);
  await expect.poll(shadow).toBe("none");
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect.poll(async () => (await rectOf(view, ".toolbar")).top).toBe(bar.top);
  await expect.poll(shadow).toBe("none");
});

test("--tickwave-toolbar-top: none keeps the toolbar in its place, top falling back to auto", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-bottom: 1500px; --tickwave-toolbar-top: none")}`);
  expect(await view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".toolbar")!).top)).toBe("auto");
  const bar = await rectOf(view, ".toolbar");
  await page.evaluate((y) => window.scrollBy(0, y), bar.top + 100);
  expect((await rectOf(view, ".toolbar")).top).toBeCloseTo(-100, 0);
});

test("the stuck toolbar takes the viewer's background, as a page sets it", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-bottom: 1500px")}`);
  await page.addStyleTag({ content: "body { background: rgb(250, 250, 250); } #v::part(viewer) { background: rgb(10, 20, 30); }" });
  const bar = await rectOf(view, ".toolbar");
  await page.evaluate((y) => window.scrollBy(0, y), bar.top + 100);
  expect((await rectOf(view, ".toolbar")).top).toBe(0);
  expect(await view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".toolbar")!).backgroundColor)).toBe("rgb(10, 20, 30)");
});

// Narrower than where the recording takes the window, and the page scrolls.
for (const [width, under] of [
  [860, true],
  [390, false],
] as const) {
  test(`on the Open page at ${width}, the toolbar ${under ? "sticks under the header" : "stays in its place, as the header scrolls away"}`, async ({ page }) => {
    // The Panel button brings the panel into sight, smoothly unless motion is reduced: a scroll still
    // running would move the page under the test's own.
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: 700 });
    await page.goto(`/dist/site/open.html?src=fixtures/identify-swd.tickwave`);
    const view = page.locator("tickwave-view");
    await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
    await settled(view);
    // The header goes away, and the toolbar stops sticking under it, on the page's scroll event,
    // which comes with the next frame: each reading waits for it.
    const frames = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    await view.locator(".toolbar button.panel-open").click();
    await page.addStyleTag({ content: "body { padding-bottom: 1500px; }" });
    await frames();
    // Scrolled 20 px past where the toolbar would stick under the header, or at 390 past the toolbar
    // itself: the plot, a short one, still under it. The project's base sheet keeps the toolbar in
    // its place where the header scrolls away, since the header comes back over the window's top.
    const header = await page.locator("header").evaluate((h) => h.getBoundingClientRect().height);
    const bar = await rectOf(view, ".toolbar");
    await page.evaluate((y) => window.scrollBy(0, y), bar.top - (under ? header : 0) + 20);
    await frames();
    const top = (await rectOf(view, ".toolbar")).top;
    expect(top).toBeCloseTo(under ? await page.locator("header").evaluate((h) => h.getBoundingClientRect().bottom) : -20, 0);
    expect((await rectOf(view, ".plot")).bottom).toBeGreaterThan((await rectOf(view, ".toolbar")).bottom);
  });
}

test("the tabs are a tablist the arrows move along; Tab reaches it after the plot, and Escape gives the focus back to the plot", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await view.locator(".plot").focus();
  // Past the plot's own controls, its rows' handles and its tracks' names, grips and ⋯, and before
  // the readout.
  const stops: (string | null)[] = [];
  for (let k = 0; k < 20 && stops.at(-1) !== "tab:Selected"; k++) {
    await page.keyboard.press("Tab");
    stops.push(await active(view));
  }
  expect(stops.at(-1)).toBe("tab:Selected");
  expect(stops.slice(0, -1).every((s) => s?.startsWith("separator:") || s?.startsWith("scale") || s === "name:" || s === "track-grip:⠿" || s === "menu-button:⋯")).toBe(true);
  for (const [key, tab] of [["ArrowRight", "List"], ["ArrowRight", "Text"], ["ArrowRight", "Selected"], ["End", "Text"], ["ArrowLeft", "List"], ["Home", "Selected"]]) {
    await page.keyboard.press(key);
    expect(await active(view)).toBe(`tab:${tab}`);
    await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText(tab);
    await expect(view.locator("[role=tabpanel]")).toHaveAttribute("aria-labelledby", `panel-tab-${tab.toLowerCase()}`);
  }
  await page.keyboard.press("Tab");
  expect(await active(view)).toBe("menu-button:⋯");
  await page.keyboard.press("Escape");
  expect(await active(view)).toMatch(/^group:/);
  // The Text tab, where no analysis declares its text.
  await view.locator("[role=tab]", { hasText: "Text" }).click();
  await expect(view.locator(".panel .note")).toHaveText("No analysis here reads as text.");
});

test("in List, up and down move along the rows and Enter selects one, the plot moving to it, keeping its span, where the window cuts it", async ({ page }) => {
  // It ends inside the second transfer.
  const cut = { start: READ.start, end: 377_250_000 };
  const view = await open(page, `src=${RECORD}&window=${cut.start}%20${cut.end}`);
  await clickTrack(page, view, 377_120_000);
  await view.locator("[role=tab]", { hasText: "List" }).click();
  const rows = view.locator(".panel .rows");
  await expect(rows.locator("[role=option][aria-selected=true]")).toHaveAttribute("aria-label", new RegExp(READ_LABEL.replace(/[()]/g, "\\$&")));
  await rows.focus();
  // The selection's row, then down to the next transfer's: a row's time is its start.
  const startOf = async () => {
    const id = await rows.getAttribute("aria-activedescendant");
    const label = await rows.locator(`#${id}`).getAttribute("aria-label");
    return { label: label!, ms: parseFloat(label!) };
  };
  let row = await startOf();
  while (!(row.ms * 1e6 > READ.end && row.label.includes("  transfer  "))) {
    await page.keyboard.press("ArrowDown");
    row = await startOf();
  }
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowDown");
  expect((await startOf()).label).toBe(row.label);
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(view))?.start).toBe(Math.round(row.ms * 1e6));
  const w = await win(view);
  const it = await closedItem(view);
  expect(w.end - w.start).toBeCloseTo(cut.end - cut.start, 0);
  expect(it.start).toBeGreaterThanOrEqual(w.start);
  expect(it.end).toBeGreaterThan(cut.end);
  expect(it.end).toBeLessThanOrEqual(w.end);
  expect(row.label).toContain(it.label);
});

test("Enter in a List with no row marked takes its first", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await view.locator(".panel-open").click();
  await view.locator("[role=tab]", { hasText: "List" }).click();
  const rows = view.locator(".panel .rows");
  const first = parseFloat((await rows.locator("[role=option]").first().getAttribute("aria-label"))!);
  expect(await item(view)).toBeNull();
  await rows.focus();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(view))?.start).toBe(Math.round(first * 1e6));
});

test("the stepper's › and ‹ step through the selected item's kind, moving the plot to an item off screen; a click on a track never moves it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  expect(await win(view)).toEqual(READ);
  await expect(view.locator(".steps .kind option:checked")).toHaveText("transfer");
  const next = view.locator(".steps .next");
  const place = await next.boundingBox();
  await next.click();
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(READ.end);
  const second = await closedItem(view);
  const w = await win(view);
  expect(w.end - w.start).toBeCloseTo(READ.end - READ.start, 0);
  expect((second.start + second.end) / 2).toBeCloseTo((w.start + w.end) / 2, -1);
  // ‹ and › stay where they were pressed.
  expect(await next.boundingBox()).toEqual(place);
  await view.locator(".steps .prev").click();
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
  expect((await win(view)).start).toBeLessThanOrEqual(first.start);
  // A click on a box the window cuts off, as a panel action would bring into view, moves nothing.
  const cut = { start: first.start - 100_000, end: Math.round((first.start + first.end) / 2) };
  await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), cut);
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string | null }).selectedItem = null));
  await settled(view);
  await clickTrack(page, view, (first.start + cut.end) / 2);
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
  await page.waitForTimeout(300);
  expect(await win(view)).toEqual(cut);
});

test("a reader and a link select the item they name: a transfer's ADIv5 access, and back; the link reads as its item, its citation on hover", async ({ page }) => {
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", LONG], { encoding: "utf8" }))![0];
  const sidecar = [
    'format = "tickwave-annotations/1.1"',
    `recording_id = "${id}"`,
    "",
    "[[decode]]",
    'id = "wire"',
    'decoder = "swd"',
    "version = 1",
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
    "",
    "[[decode]]",
    'id = "adi"',
    'decoder = "adiv5"',
    "version = 1",
    'inputs = { transfers = { analysis = "wire" } }',
  ].join("\n");
  await page.route("**/fixtures/adi.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const view = await open(page, `src=${LONG}&annotations=fixtures/adi.annotations.toml&window=0%2060000`);
  await clickTrack(page, view, 8_000);
  const transfer = await picked(view);
  expect(transfer.citation).toMatch(/^wire\/transfer\//);
  const reader = view.locator(".panel .links button.link.whole");
  await expect(reader).toHaveCount(1);
  await expect(reader).toHaveText(/^read as .+ \(ADIv5, its /);
  await reader.click();
  await expect.poll(async () => (await item(view))?.citation).toMatch(/^adi\//);
  const link = view.locator(".panel .links button.link").filter({ has: page.locator(`[title="${transfer.citation}"]`) });
  await expect(link).toHaveText(`the SWD transfer ${transfer.label}`);
  await expect(link).toHaveText(/^the SWD transfer (Read|Write) (AP|DP) 0x[0-9A-F]{2}: OK/);
  await link.click();
  await expect.poll(async () => (await item(view))?.citation).toBe(transfer.citation);
  // A link to an item 48 ms back, which the window's decode doesn't hold: selected, and in view.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(48_000_000, 48_060_000));
  await settled(view);
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "adi/ap-read/48015758"));
  await expect.poll(async () => (await item(view))?.citation).toBe("adi/ap-read/48015758");
  await view.locator(".panel .links button.link").filter({ has: page.locator('[title="adi/dp-write/2152"]') }).click();
  await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000 }).toBe("adi/dp-write/2152");
  const w = await win(view);
  expect(w.start).toBeLessThanOrEqual(2152);
  expect(w.end).toBeGreaterThan(2152);
});

test("an item picked ahead of the pass names the write that chose its bank once the pass has gone by it, not only when the pass ends", async ({ page }) => {
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", LONG], { encoding: "utf8" }))![0];
  const sidecar = [
    'format = "tickwave-annotations/1.1"',
    `recording_id = "${id}"`,
    '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
    '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }',
  ].join("\n");
  await page.route("**/fixtures/adi.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  await page.addInitScript(() => {
    const w = window as unknown as { over: boolean };
    w.over = false;
    const seen = new WeakSet<Worker>();
    const post = Worker.prototype.postMessage as (this: Worker, ...a: unknown[]) => void;
    Worker.prototype.postMessage = function (this: Worker, ...a: unknown[]) {
      if (!seen.has(this)) {
        seen.add(this);
        this.addEventListener("message", (e: MessageEvent<{ push?: string; progress?: { over: boolean }[] }>) => {
          if (e.data.push === "progress" && e.data.progress!.every((p) => p.over)) w.over = true;
        });
      }
      post.apply(this, a);
    };
  });
  const over = () => page.evaluate(() => (window as unknown as { over: boolean }).over);
  // Each read held back, so the pass comes to the window seconds after it was decoded on its own.
  const view = await open(page, `src=${LONG}&annotations=fixtures/adi.annotations.toml&window=9080000%209140000&tag=panel-${process.pid}-${Date.now()}&after=0&stall=250`);
  const read = "adi/ap-read/9109900";
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), read);
  await expect.poll(async () => (await item(view))?.citation).toBe(read);
  const bank = view.locator(".panel .links button.link").filter({ has: page.locator('[title="adi/dp-write/2152"]') });
  expect(await bank.count(), "decoded on its own, the window knows no write 9 ms back").toBe(0);
  await expect(bank).toHaveCount(1, { timeout: 40_000 });
  expect(await over(), "the pass is over").toBe(false);
  expect((await item(view))?.citation).toBe(read);
});

test("an item panned off screen stays in Selected, and previous and next go on from it, not from the window", async ({ page }) => {
  // The WAITs before and after one, whose window's decode holds neither.
  for (const [button, to] of [["prev", "wire/wait/380384379"], ["next", "wire/wait/380861972"]]) {
    await page.goto("about:blank");
    const view = await open(page, `src=${RECORD}&window=380561000%20380576000`);
    await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "wire/wait/380563955"));
    await expect.poll(async () => (await item(view))?.citation).toBe("wire/wait/380563955");
    const heading = await view.locator(".panel .heading").textContent();
    await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(388_000_000, 388_015_000));
    await settled(view);
    await expect(view.locator(".panel .heading")).toHaveText(heading!);
    await view.locator(`.steps .${button}`).click();
    await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000 }).not.toBe("wire/wait/380563955");
    expect((await item(view))?.citation).toBe(to);
  }
});

test("selectedItem set to a citation selects it, moving the plot there; one naming nothing, or nothing at its anchor, leaves it null, tells the page, and the panel says why", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await view.locator(".steps .next").click();
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(READ.end);
  const second = await closedItem(view);
  await view.locator(".steps .prev").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(second.citation);
  await settled(view);
  const items = (await seen(page, "items")).length;
  const set = (c: string | null) => view.evaluate((v, c) => void ((v as unknown as { selectedItem: string | null }).selectedItem = c), c);
  await set(second.citation);
  await expect.poll(async () => (await item(view))?.citation).toBe(second.citation);
  const w = await win(view);
  expect(second.start).toBeGreaterThanOrEqual(w.start);
  expect(second.end).toBeLessThanOrEqual(w.end);
  expect((await seen<{ citation: string }>(page, "items")).at(-1)?.citation).toBe(second.citation);
  // Nothing the decode binds: null, told; and told again while it is already null.
  await set("nowire/transfer/1");
  await expect.poll(async () => (await seen(page, "items")).length).toBe(items + 2);
  expect((await seen(page, "items")).at(-1)).toBeNull();
  expect(await item(view)).toBeNull();
  await expect(view.locator(".panel .note")).toHaveText('nowire/transfer/1: its analysis "nowire" isn\'t decoded');
  await set("wire/transfer/2");
  await expect.poll(async () => (await seen(page, "items")).length, { timeout: 20_000 }).toBe(items + 3);
  expect((await seen(page, "items")).at(-1)).toBeNull();
  await expect(view.locator(".panel .note")).toHaveText(/^wire\/transfer\/2: missing, /);
  await set(null);
  expect(await item(view)).toBeNull();
});

test("selectedItem set before the view's decode binds selects the item once it has", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const citation = (await picked(view)).citation;
  await page.goto("about:blank");
  await listen(page);
  await page.goto(`${VIEW}?src=${RECORD}`);
  const closed = page.locator("#v");
  await closed.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
  expect(await item(closed)).toBeNull();
  await closed.evaluate((v) => ((v as unknown as { open: boolean }).open = true));
  await expect.poll(async () => (await item(closed))?.citation, { timeout: 20_000 }).toBe(citation);
  await expect(closed.locator(".panel")).toBeVisible();
  await expect(closed.locator(".panel .heading")).toHaveText(READ_LABEL);
});

test("decoders says where each analysis's result comes from, and tickwave-decode fires as the view binds and as the pass finishes", async ({ page }) => {
  const view = await open(page, `src=${RECORD}`);
  const decoders = await view.evaluate((v) => (v as unknown as { decoders: unknown }).decoders);
  expect(decoders).toEqual([{ id: "wire", decoder: "swd", settings: expect.any(Object), from: "record", why: null }]);
  await expect.poll(async () => (await seen(page, "decodes")).length).toBe(1);
  expect((await seen(page, "decodes"))[0]).toEqual(decoders);

  await page.goto("about:blank");
  const plain = await open(page, `src=${BUNDLE}`);
  const passed = await plain.evaluate((v) => (v as unknown as { decoders: unknown }).decoders);
  expect(passed).toEqual([{ id: "wire", decoder: "swd", settings: expect.any(Object), from: "pass", why: "decode record: none" }]);
  // Once as it binds, once more as its pass finishes; never as the reader pans.
  await expect.poll(async () => (await seen(page, "decodes")).length, { timeout: 20_000 }).toBe(2);
  await plain.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(plain);
  await page.waitForTimeout(300);
  expect((await seen(page, "decodes")).length).toBe(2);
});

test("without a record, a line between the toolbar and the plot says so with the pass's progress, from the first frame, and stays as the pass finishes; with one, none", async ({ page }) => {
  const record = await open(page, `src=${RECORD}`);
  await expect(record.locator(".record-line")).toBeHidden();

  await page.goto("about:blank");
  // Every frame from the first drawn: the line, and the view's height.
  await page.addInitScript(() => {
    const frames: [string, number][] = [];
    (window as unknown as { frames: typeof frames }).frames = frames;
    const watch = () => {
      const v = document.querySelector("#v") as HTMLElement | null;
      const root = v?.shadowRoot;
      if (root && root.querySelector("canvas")!.style.height !== "") {
        const line = root.querySelector<HTMLElement>(".record-line")!;
        frames.push([line.hidden ? "" : line.textContent!, v!.offsetHeight]);
      }
      requestAnimationFrame(watch);
    };
    requestAnimationFrame(watch);
  });
  const plain = await open(page, `src=${BUNDLE}`);
  const line = plain.locator(".record-line");
  await expect(line).toHaveText("Decoded from the start, as the recording has no decode record", { timeout: 20_000 });
  await expect(line).toHaveAttribute("title", "decode record: none; decoded");
  await expect(line).not.toHaveAttribute("aria-live");
  expect(await line.evaluate((l) => getComputedStyle(l).fontVariantNumeric)).toBe("tabular-nums");
  const frames = await page.evaluate(() => (window as unknown as { frames: [string, number][] }).frames);
  expect(frames[0][0]).toMatch(/^(Decoding from the start, \d+ %|Decoded from the start), as the recording has no decode record$/);
  expect(new Set(frames.map(([, h]) => h)).size).toBe(1);
  // Between the toolbar and the plot: the stage's, its column's laid out as its own.
  const order = await plain.evaluate((v) => {
    const flat = (e: Element): Element[] => [...e.children].flatMap((c) => (getComputedStyle(c).display === "contents" ? flat(c) : [c]));
    return flat(v.shadowRoot!.querySelector(".stage")!).map((c) => c.className.split(" ")[0]);
  });
  expect(order.indexOf("record-line")).toBe(order.indexOf("toolbar") + 1);
  expect(order.indexOf("plot")).toBe(order.indexOf("record-line") + 1);
});

const setItem = (view: Locator, to: string | { citation: string } | null) =>
  view.evaluate((v, to) => void ((v as unknown as { selectedItem: unknown }).selectedItem = to), to);

test("selectedItem set from the whole recording, without a record, selects a transfer or a part by showing a window the decode derives", async ({ page }) => {
  for (const citation of ["wire/transfer/377095057", "wire/request/377095057"]) {
    await page.goto("about:blank");
    const view = await open(page, `src=${BUNDLE}`);
    const whole = await win(view);
    await setItem(view, citation);
    await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000, message: citation }).toBe(citation);
    const w = await win(view);
    const it = await closedItem(view);
    expect(w.end - w.start, citation).toBeLessThan(whole.end - whole.start);
    expect(it.start).toBeGreaterThanOrEqual(w.start);
    expect(it.end).toBeLessThanOrEqual(w.end);
  }
});

/** `citation` set as the view's selectedItem as the page loads, before the decode binds. Every
 * window the view asks of the decode worker waits until the first citation asked is answered, as
 * where the citation reaches the worker first; each citation asked is recorded with the width it
 * carried. With `strip`, the first goes without the view's window, as a worker would answer it
 * for 1000 points. */
async function citeFirst(page: Page, citation: string, strip: boolean): Promise<void> {
  await page.addInitScript(
    ([citation, strip]) => {
      const w = window as unknown as { cites: (number | null)[]; lane: LaneAnswer };
      w.cites = [];
      const post = Worker.prototype.postMessage;
      let first: number | null = null;
      let answered = false;
      const held: (() => void)[] = [];
      Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
        const msg = m as { op?: string; id?: number; window?: { width: number } };
        const send = (x: unknown) => (post as (...a: unknown[]) => void).call(this, x, ...rest);
        if (msg?.op === "window") {
          const record = (e: MessageEvent<{ id: number; lanes?: LaneAnswer[] }>) => {
            if (e.data?.id !== msg.id) return;
            this.removeEventListener("message", record);
            if (e.data.lanes) w.lane = e.data.lanes[0];
          };
          this.addEventListener("message", record);
          if (!answered) {
            held.push(() => send(m));
            return;
          }
        }
        if (msg?.op === "cite") {
          w.cites.push(strip && first === null ? null : (msg.window?.width ?? null));
          if (first === null) {
            first = msg.id!;
            const done = (e: MessageEvent) => {
              if ((e.data as { id?: number } | null)?.id !== first) return;
              this.removeEventListener("message", done);
              answered = true;
              for (const f of held.splice(0)) f();
            };
            this.addEventListener("message", done);
            if (strip) {
              const { window: _, ...without } = msg;
              send(without);
              return;
            }
          }
        }
        send(m);
      };
      document.addEventListener("DOMContentLoaded", () => void ((document.querySelector("#v") as unknown as { selectedItem: string }).selectedItem = citation));
    },
    [citation, strip] as const,
  );
}

/** The item selected once the citation settles, or the panel's note on why none is: read at once,
 * as a selection made between two reads takes the note away and a wait for it would never end. */
const citedOrWhy = (view: Locator) =>
  view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? v.shadowRoot!.querySelector(".panel .note")?.textContent ?? null);

test.describe("a citation on a view about 240 px wide", () => {
  test.use({ viewport: { width: 390, height: 900 } });
  // Near the start, the widened 12 ms window still fits the prefetch budget.
  const CITATION = "wire/transfer/2006445";

  test("a citation whose 12 ms window exceeds the budget selects the transfer and shows its fields over a track of counts", async ({ page }) => {
    const citation = "wire/transfer/20020917";
    await citeFirst(page, citation, true);
    const view = await open(page, "src=fixtures/swd-long.record.tickwave");
    await expect.poll(() => citedOrWhy(view), { timeout: 20_000 }).toBe(citation);
    await settled(view);
    const { cites, lane } = await page.evaluate(() => {
      const { cites, lane } = window as unknown as { cites: (number | null)[]; lane: LaneAnswer };
      return { cites, lane };
    });
    // The first answer is for 1000 points. At the view's own width it may take a narrower window
    // still, as the blocks that hold it say.
    expect(cites.length).toBeLessThanOrEqual(3);
    const { start, end } = await win(view);
    expect(end - start).toBe(3_002_601);
    expect(lane.skipped).toBe(false);
    expect(lane.items).toBeUndefined();
    expect(lane.density!.rows[0].counts.some((n) => n > 0)).toBe(true);
    await expect(view.locator(".panel .heading")).toHaveText("Read DP 0x0C: OK, 0x344B7F40");
    await expect(view.locator(".panel .citation")).toHaveText(citation);
    await expect(view.locator(".panel .body")).toContainText("complete");
  });

  test("answered first for 1000 points, the view follows the narrower window the decode answers then, and selects the item", async ({ page }) => {
    await citeFirst(page, CITATION, true);
    const view = await open(page, "src=fixtures/swd-long.record.tickwave");
    await expect.poll(() => citedOrWhy(view), { timeout: 20_000 }).toBe(CITATION);
    const cites = await page.evaluate(() => (window as unknown as { cites: (number | null)[] }).cites);
    expect(cites[0]).toBeNull();
    expect(cites).toHaveLength(3);
  });

  test("a citation is asked with the view's width; an anchor with no item is missing once the window the decode answers stops changing", async ({ page }) => {
    await citeFirst(page, "wire/transfer/2", false);
    const view = await open(page, "src=fixtures/swd-long.record.tickwave");
    await expect(view.locator(".panel .note")).toHaveText(/^wire\/transfer\/2: missing, /, { timeout: 20_000 });
    await settled(view);
    // The first answer's window, shown and decoded, then the same window again: no third.
    const cites = await page.evaluate(() => (window as unknown as { cites: (number | null)[] }).cites);
    expect(cites).toHaveLength(2);
    // The plot's width, a little under the view's 374 px less its names column.
    expect(cites[0]).toBeGreaterThan(200);
    expect(cites[0]).toBeLessThan(300);
  });
});

test("selectedItem takes another view's selectedItem, and keeps its value while a set is under way", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  await view.locator(".steps .next").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(first.citation);
  const second = await closedItem(view);
  // The previous one back, as the object the getter gave: until it is found, the getter gives the
  // one selected.
  const during = await view.evaluate((v, to) => {
    const e = v as unknown as { selectedItem: unknown };
    e.selectedItem = to;
    return (e.selectedItem as { citation: string } | null)?.citation ?? null;
  }, first);
  expect(during).toBe(second.citation);
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
});

test("Enter on ‹ back to the first item, and again there, where it looks past the window and finds none: ‹ is disabled, the plot says so, the window is as it was, and the focus is on the stepper's kind", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  await view.locator(".steps .next").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(first.citation);
  const there = await win(view);
  await view.locator(".steps .prev").focus();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
  await settled(view);
  // Its row holds a line reset and a select before it, so previous may find one.
  await expect(view.locator(".steps .prev")).toBeEnabled();
  const back = await win(view);
  await page.keyboard.press("Enter");
  await expect(view.locator(".steps .prev")).toBeDisabled({ timeout: 20_000 });
  await expect(view.locator(".hint")).toHaveText("No previous transfer found past this one");
  expect(await win(view)).toEqual(back);
  expect(there).not.toEqual(back);
  expect((await item(view))?.citation).toBe(first.citation);
  await expect(view.locator(".steps .kind")).toBeFocused();
});

test.describe("at 390", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("in an analysis's dialog, its decoder and record lines wrap rather than lose their ends", async ({ page }) => {
    const recipe =
      '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
      '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n\n' +
      '[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adi" } }\n';
    const view = await open(page, "src=fixtures/identify-swd.tickwave");
    await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), recipe);
    const names = view.locator(".track-name > button.name");
    await expect(names).toHaveCount(3, { timeout: 20_000 });
    const d = view.locator("dialog.decoder-dialog");
    for (let k = 0; k < 3; k++) {
      await names.nth(k).click();
      const lines = d.locator(".quiet.line");
      await expect(lines.filter({ hasText: "From the pass" })).toHaveCount(1, { timeout: 20_000 });
      const cut = await lines.evaluateAll((ls) => ls.filter((l) => l.scrollWidth > l.clientWidth + 1).map((l) => l.textContent));
      expect(cut).toEqual([]);
      await page.keyboard.press("Escape");
      await expect(d).toBeHidden();
    }
  });

  test("the Text tab wraps a long line onto the rows under it, which carry no time, and no row runs past the panel's edge", async ({ page }) => {
    const recipe =
      '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
      '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n\n' +
      '[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adi" } }\n';
    const view = await open(page, `src=${RECORD}`);
    await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), recipe);
    await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(3);
    await settled(view);
    await view.locator(".toolbar button.panel-open").click();
    await view.locator("[role=tab][data-tab=text]").click();
    const rows = view.locator(".panel .rows.text .row");
    await expect(rows.first()).toBeVisible({ timeout: 20_000 });
    const laid = await view.locator(".panel .rows.text").evaluate((box) => {
      const edge = box.getBoundingClientRect().right;
      return [...box.querySelectorAll(".row")].map((r) => ({
        time: r.querySelector(".time")!.textContent,
        right: r.querySelector(".label")!.getBoundingClientRect().left + (r.querySelector(".label") as HTMLElement).scrollWidth,
        edge,
      }));
    });
    expect(laid.filter((r) => r.right > r.edge + 1), JSON.stringify(laid.slice(0, 3))).toEqual([]);
    expect(laid.some((r) => r.time === ""), "a line wraps onto a row of its own").toBe(true);
  });
});

test("the Text tab's time column is as wide as the recording's length reads, so a 641 µs recording's times fill it", async ({ page }) => {
  const recipe = readFileSync("fixtures/jtag-dap.recipe.toml", "utf8");
  const view = await open(page, "src=fixtures/jtag-dap.record.tickwave");
  // No tables: the Panel button binds a decode of none, which the recipe then sets.
  await view.locator(".toolbar button.panel-open").click();
  await expect(view.locator(".panel .body")).toContainText("Nothing decoded yet");
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), recipe);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length), { timeout: 20_000 }).toBe(4);
  await settled(view);
  await view.locator("[role=tab][data-tab=text]").click();
  await expect(view.locator(".panel .rows.text .row").first()).toBeVisible({ timeout: 20_000 });
  // The column, and the widest time drawn in it, by its text's own box.
  const [column, widest] = await view.locator(".panel .rows.text").evaluate((box) => {
    const range = document.createRange();
    const widths = [...box.querySelectorAll(".row .time")].filter((t) => t.textContent).map((t) => {
      range.selectNodeContents(t);
      return range.getBoundingClientRect().width;
    });
    return [parseFloat((box as HTMLElement).style.getPropertyValue("--time-width")), Math.max(...widths)];
  });
  // Times in µs to the nanosecond, as the length's "641.200 µs" reads, not "000.000000 ms".
  expect(column - widest, `${column} for ${widest}`).toBeGreaterThanOrEqual(0);
  expect(column - widest, `${column} for ${widest}`).toBeLessThan(2);
});

test("the stepper goes on from the selected item where an annotation of its kind names it: with the second of three selected, › goes to the third", async ({ page }) => {
  const reads = ["wire/transfer/377095057", "wire/transfer/377230978", "wire/transfer/377278181"];
  const text =
    '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n' +
    reads.map((r, i) => `\n[[annotation]]\nid = "read-${i + 1}"\nref = "${r}"\nkind = "read"\nlabel = "Read ${i + 1}"\n`).join("");
  // identify-swd's own sidecar's head, at the version that holds decode tables.
  const head = readFileSync("fixtures/identify-swd.annotations.toml", "utf8").split("\n").slice(0, 3).join("\n").replace('"tickwave-annotations/1"', '"tickwave-annotations/1.1"');
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), `${head}\n\n${text}`);
  await expect(view.locator("select.kind")).toHaveValue("read");
  await settled(view);
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), reads[1]);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe(reads[1]);
  await expect(view.locator(".steps .count")).toHaveText("2 of 3");
  await view.locator(".steps .next").click();
  await expect(view.locator(".steps .count")).toHaveText("3 of 3");
  const w = await view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  expect(w.start <= 377_277_681 && 377_323_683 <= w.end, JSON.stringify(w)).toBe(true);
});

test("previous and next reach past a narrow window's items: next finds the following WAIT, previous comes back", async ({ page }) => {
  // The first WAIT, the window round it no wider than it, so the window's items hold no other.
  const wait = { citation: "wire/wait/379057159", start: 379_057_159, end: 379_068_160 };
  const view = await open(page, `src=${RECORD}&window=${wait.start - 2_000}%20${wait.end + 2_000}`);
  const selected = () => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string; kind: string; start: number } | null }).selectedItem);
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), wait.citation);
  await expect.poll(async () => (await selected())?.citation).toBe(wait.citation);
  const next = view.locator(".steps .next");
  await expect(next).toBeEnabled();
  await next.click();
  await expect.poll(async () => (await selected())?.start ?? 0, { timeout: 20_000 }).toBeGreaterThan(wait.start);
  expect((await selected())?.kind).toBe("wait");
  await settled(view);
  const previous = view.locator(".steps .prev");
  await expect(previous).toBeEnabled();
  await previous.click();
  await expect.poll(async () => (await selected())?.citation, { timeout: 20_000 }).toBe(wait.citation);
});

/** Counts the view's moves of its window from here on: `setWindow` calls, as previous and next
 * make them. */
async function countMoves(view: Locator): Promise<() => Promise<number>> {
  await view.evaluate((v) => {
    const w = v as unknown as { moves: number; setWindow(a: number, b: number): void };
    const set = Object.getPrototypeOf(w).setWindow as (a: number, b: number) => void;
    w.moves = 0;
    w.setWindow = function (this: typeof w, a: number, b: number) {
      this.moves++;
      set.call(this, a, b);
    };
  });
  return () => view.evaluate((v) => (v as unknown as { moves: number }).moves);
}

/** Previous and next past the window, on `src`, its pass finished: the window moves each makes for a WAIT 180 µs on, one 3.25 ms on, none before the first transfer, and a
 * transfer just past the window that the decode holds already. */
async function seekMoves(page: Page, src: string): Promise<Record<string, number>> {
  const selected = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? null);
  const at = async (window: string, citation: string) => {
    await page.goto("about:blank");
    const view = await open(page, `src=${src}&window=${window}`);
    await expect.poll(async () => (await seen(page, "decodes")).length, { timeout: 20_000 }).toBe(2);
    await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
    await expect.poll(() => selected(view)).toBe(citation);
    await settled(view);
    return { view, moves: await countMoves(view) };
  };
  const counts: Record<string, number> = {};
  let { view, moves } = await at(`${READ.start}%20${READ.end}`, "wire/transfer/377095057");
  await view.locator(".steps .next").click();
  await expect.poll(() => selected(view)).toBe("wire/transfer/377230978");
  counts.held = await moves();
  ({ view, moves } = await at("380382000%20380397000", "wire/wait/380384379"));
  await view.locator(".steps .next").click();
  await expect.poll(() => selected(view), { timeout: 20_000 }).toBe("wire/wait/380563955");
  counts.neighbour = await moves();
  ({ view, moves } = await at("384291000%20384306000", "wire/wait/384293088"));
  await view.locator(".steps .next").click();
  await expect.poll(() => selected(view), { timeout: 20_000 }).toBe("wire/wait/387544040");
  counts.wait = await moves();
  ({ view, moves } = await at(`${READ.start}%20${READ.end}`, "wire/transfer/377095057"));
  const back = await win(view);
  await view.locator(".steps .prev").click();
  await expect(view.locator(".steps .prev")).toBeDisabled({ timeout: 20_000 });
  await expect(view.locator(".hint")).toHaveText("No previous transfer found past this one");
  expect(await win(view)).toEqual(back);
  counts.first = await moves();
  return counts;
}

/** Holds a step's look past the window at each window it shows, which it waits to see settled, until
 * the function returned is called. */
async function holdLooks(view: Locator): Promise<() => Promise<void>> {
  await view.evaluate((v) => {
    const w = v as unknown as { go(): void; settled(): Promise<void> };
    const held = new Promise<void>((resolve) => (w.go = resolve));
    const settled = Object.getPrototypeOf(w).settled as () => Promise<void>;
    w.settled = () => held.then(() => settled.call(w));
  });
  return () => view.evaluate((v) => (v as unknown as { go(): void }).go());
}

/** A WAIT whose next is 3.25 ms on, past the window; › takes one move to it and one to centre it. */
const WAITS = { window: "384291000%20384306000", citation: "wire/wait/384293088", next: "wire/wait/387544040" };

/** `BUNDLE` over `window` with `citation` selected and its pass over, its looks held. */
async function looking(page: Page, window: string, citation: string) {
  await holdable(page);
  const view = await open(page, `src=${BUNDLE}&window=${window}`);
  await expect.poll(async () => (await seen(page, "decodes")).length, { timeout: 20_000 }).toBe(2);
  await setItem(view, citation);
  await settled(view);
  const back = await win(view);
  return { view, back, moves: await countMoves(view), go: await holdLooks(view) };
}

for (const act of ["a drag", "Escape"])
  test(`${act} while › looks past the window ends the look: the view stays there with the same item selected, and › looks again from it`, async ({ page }) => {
    const { view, moves, go } = await looking(page, WAITS.window, WAITS.citation);
    await view.locator(".steps .next").click();
    await expect.poll(moves).toBe(1);
    if (act === "Escape") await view.locator(".plot").press("Escape");
    else {
      const box = (await view.locator("canvas").first().boundingBox())!;
      await page.mouse.move(box.x + 600, box.y + 20);
      await page.mouse.down();
      await page.mouse.move(box.x + 400, box.y + 20, { steps: 4 });
      await page.mouse.up();
    }
    const chosen = await win(view);
    await go();
    await settled(view);
    await answered(page);
    expect(await win(view)).toEqual(chosen);
    expect((await item(view))?.citation).toBe(WAITS.citation);
    await view.locator(".steps .next").click();
    await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000 }).not.toBe(WAITS.citation);
    expect((await item(view))?.citation).toBe(WAITS.next);
  });

test("‹ pressed while › looks past the window looks from the window › was pressed at, and goes back to it where it finds none", async ({ page }) => {
  const { view, back, moves, go } = await looking(page, "377090000%20377100000", "wire/transfer/377095057");
  await view.locator(".steps .next").click();
  await expect.poll(moves).toBe(1);
  expect(await win(view)).not.toEqual(back);
  await view.locator(".steps .prev").click();
  await expect(view.locator(".hint")).toHaveText("No previous transfer found past this one");
  expect(await win(view)).toEqual(back);
  await go();
});

test("› pressed again while it looks past the window leaves the look going", async ({ page }) => {
  const { view, moves, go } = await looking(page, WAITS.window, WAITS.citation);
  await view.locator(".steps .next").click();
  await expect.poll(moves).toBe(1);
  await view.locator(".steps .next").click();
  await go();
  await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000 }).toBe(WAITS.next);
  expect(await moves()).toBe(2);
});

test("previous and next jump to the nearest stretch the pass's counts say holds items: a WAIT 180 µs on and one 3.25 ms on take a move to it and one to centre it, and none before the first transfer one move back", async ({ page }) => {
  const counts = await seekMoves(page, BUNDLE);
  console.log("MOVES pass", JSON.stringify(counts));
  // The pass counts the transfers' row's every start, so it knows none lies before the first.
  expect(counts).toEqual({ held: 0, neighbour: 2, wait: 2, first: 1 });
});

test("Enter on the plot selects the decoded item under cursor A, placing A at the middle first, and opens the panel, whose next goes on from it; zoomed out, it zooms in on the items there first", async ({ page }) => {
  // The first read spans the window's middle, 377.12 ms.
  const view = await open(page, `src=${RECORD}&window=377080000%20377160000`);
  const plot = view.locator(".plot");
  await plot.focus();
  await page.keyboard.press("Enter");
  await expect(view.locator(".readout")).toContainText("A 377.120000 ms");
  const first = await picked(view);
  expect(first.label).toBe(READ_LABEL);
  await expect(view.locator(".panel .heading")).toHaveText(READ_LABEL);
  // Shift+Enter places cursor B there, the selection kept.
  await plot.focus();
  await page.keyboard.press("Shift+Enter");
  await expect(view.locator(".readout")).toContainText("B 377.120000 ms");
  expect((await item(view))?.label).toBe(READ_LABEL);
  await view.locator(".steps .next").click();
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(first.start);
  // The whole capture: cursor A at its middle, where nothing is decoded.
  await page.goto("about:blank");
  const whole = await open(page, `src=${RECORD}`);
  const plot2 = whole.locator(".plot");
  await plot2.focus();
  await page.keyboard.press("Enter");
  await expect(whole.locator(".hint")).toHaveText("No decoded item at cursor A");
  expect(await item(whole)).toBeNull();
  // Escape takes cursor A away again. Cursor A on the first read by a click on the first row, over
  // the read's window: across the whole capture a pixel holds ten times the read, and Firefox moves
  // a click to a whole pixel. Then the whole capture again, and Enter.
  await page.keyboard.press("Escape");
  const all = await win(whole);
  const setWindow = (s: number, e: number) => whole.evaluate((v, [s, e]) => (v as unknown as { setWindow(s: number, e: number): void }).setWindow(s, e), [s, e]);
  await setWindow(READ.start, READ.end);
  await settled(whole);
  const at = await whole.evaluate((v) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    const [a, b] = [c.width * 0.4, c.width * 0.6];
    const [ta, tb] = [tickAt(a), tickAt(b)];
    const handle = v.shadowRoot!.querySelector<HTMLElement>('[part="row-handle"]')!;
    return { x: c.x + a + ((377_120_000 - ta) / (tb - ta)) * (b - a), y: c.y + handle.offsetTop - 10 };
  });
  await page.mouse.click(at.x, at.y);
  const a = await whole.evaluate((v) => (v as unknown as { cursors: { a: number | null } }).cursors.a);
  expect(a !== null && first.start <= a && a < first.end, `cursor A at ${a}, the read from ${first.start} to ${first.end}`).toBe(true);
  await setWindow(all.start, all.end);
  await settled(whole);
  await plot2.focus();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(whole))?.label ?? null, { timeout: 20_000 }).toBe(READ_LABEL);
  const w = await win(whole);
  expect(w.end - w.start < 523_583_100 && w.start <= 377_120_000 && 377_120_000 < w.end, JSON.stringify(w)).toBe(true);
});

test("Enter on next steps item to item, the focus staying on next; an answer equal to the one shown leaves an opened part open", async ({ page }) => {
  const view = await open(page, `src=fixtures/swd-long.record.tickwave&window=20000000%2020060000`);
  await clickTrack(page, view, 20_030_000);
  const starts = [(await picked(view)).start];
  await view.locator(".steps .next").focus();
  for (let k = 0; k < 3; k++) {
    await page.keyboard.press("Enter");
    await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(starts.at(-1)!);
    starts.push((await item(view))!.start);
    await settled(view);
    expect(await active(view)).toMatch(/^next:/);
  }
  // The same item again: its answer equal, Selected stays as it is, the part opened open.
  const part = view.locator(".panel details.part").first();
  await part.locator("summary").click();
  await expect(part).toHaveAttribute("open", "");
  await view.evaluate((v) => ((window as unknown as { shown: unknown }).shown = v.shadowRoot!.querySelector(".panel .heading")));
  await setItem(view, (await item(view))!.citation);
  await expect.poll(async () => (await seen(page, "items")).length).toBe(5);
  await settled(view);
  await page.waitForTimeout(300);
  await expect(part).toHaveAttribute("open", "");
  expect(await view.evaluate((v) => v.shadowRoot!.querySelector(".panel .heading") === (window as unknown as { shown: unknown }).shown)).toBe(true);
});

test("an item longer than the window is fitted with a quarter of its length either side", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  // A window a tenth of the transfer, on its start: next's transfer is longer than it.
  const short = Math.round((first.end - first.start) / 10);
  await view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [first.start, first.start + short]);
  await settled(view);
  await view.locator(".steps .next").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(first.citation);
  const next = await closedItem(view);
  const quarter = (next.end - next.start) / 4;
  const w = await win(view);
  expect(w.start).toBeCloseTo(next.start - quarter, -1);
  expect(w.end).toBeCloseTo(next.end + quarter, -1);
});

test("Zoom to it, in the Selected menu, fits the window to the selected item, a quarter of its length either side, where its box shows its fullest label", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { drawn: Set<string> };
    w.drawn = new Set();
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
      w.drawn.add(text);
      return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
    };
  });
  // 16 ms of the capture: the read's box is under a pixel wide, with no label.
  const view = await open(page, `src=${RECORD}&window=376000000%20392000000`);
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), "wire/transfer/377095057");
  await expect(view.locator(".panel .heading")).toHaveText(READ_LABEL);
  await settled(view);
  const drawn = () => page.evaluate(() => [...(window as unknown as { drawn: Set<string> }).drawn]);
  expect(await drawn()).not.toContain(READ_LABEL);
  const it = await closedItem(view);
  await fromMenu(view, "selected", "Zoom to it");
  await settled(view);
  const quarter = (it.end - it.start) / 4;
  const w = await win(view);
  expect(w.start).toBeCloseTo(it.start - quarter, -1);
  expect(w.end).toBeCloseTo(it.end + quarter, -1);
  await expect.poll(drawn).toContain(READ_LABEL);
});

test("a List answered while its view is hidden shows its rows once it shows again", async ({ page }) => {
  // When the decode last answered anything.
  await page.addInitScript(() => {
    const Real = window.Worker;
    window.Worker = class extends Real {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        this.addEventListener("message", () => ((window as unknown as { listed: number }).listed = performance.now()));
      }
    };
  });
  const view = await open(page, `src=fixtures/swd-long.record.tickwave&window=20000000%2020150000`);
  await clickTrack(page, view, 20_030_000);
  await picked(view);
  await view.locator("[role=tab]", { hasText: "List" }).click();
  const rows = view.locator(".panel .rows .row");
  await expect.poll(() => rows.count()).toBeGreaterThan(5);
  const shown = await rows.count();
  const time = () => rows.first().locator(".time").textContent();
  const before = await time();
  await view.evaluate((v) => {
    document.body.style.display = "none";
    (v as unknown as { setWindow(a: number, b: number): void }).setWindow(30_000_000, 30_150_000);
  });
  // Another window's rows, and all it will be told of them, answered while it's hidden.
  await expect.poll(time).not.toBe(before);
  await settled(view);
  await expect.poll(() => page.evaluate(() => performance.now() - (window as unknown as { listed: number }).listed)).toBeGreaterThan(1_000);
  await page.evaluate(() => void (document.body.style.display = ""));
  await expect(rows).toHaveCount(shown);
});

test("the List follows a pan, its kinds' column one width whatever the kind, and PageDown, PageUp, Home and End move along it", async ({ page }) => {
  const view = await open(page, `src=fixtures/swd-long.record.tickwave&window=20000000%2020150000`);
  await clickTrack(page, view, 20_030_000);
  await picked(view);
  await view.locator("[role=tab]", { hasText: "List" }).click();
  const rows = view.locator(".panel .rows");
  const firstRow = () => rows.locator("[role=option]").first().getAttribute("aria-label");
  await expect.poll(firstRow).not.toBeNull();
  const before = await firstRow();
  // Each row's kind and label: the labels all start at one x.
  const columns = await rows.evaluate((r) =>
    [...r.querySelectorAll<HTMLElement>("[role=option]")].map((o) => [o.querySelector(".kind")!.textContent, o.querySelector<HTMLElement>(".kind")!.getBoundingClientRect().width, o.querySelector<HTMLElement>(".label")!.getBoundingClientRect().left] as const),
  );
  expect(new Set(columns.map(([kind]) => kind)).size).toBeGreaterThan(1);
  expect(new Set(columns.map(([, w]) => w)).size).toBe(1);
  expect(new Set(columns.map(([, , x]) => x)).size).toBe(1);
  // The keys: from the selection's row.
  await rows.focus();
  const at = async () => Number((await rows.getAttribute("aria-activedescendant"))!.replace("panel-row-", ""));
  const total = Number(await rows.locator("[role=option]").first().getAttribute("aria-setsize"));
  const page_ = Math.floor((await rows.evaluate((r) => r.clientHeight)) / 18) - 1;
  await page.keyboard.press("Home");
  expect(await at()).toBe(0);
  await page.keyboard.press("PageDown");
  expect(await at()).toBe(page_);
  await page.keyboard.press("PageDown");
  expect(await at()).toBe(2 * page_);
  await page.keyboard.press("PageUp");
  expect(await at()).toBe(page_);
  await page.keyboard.press("End");
  expect(await at()).toBe(total - 1);
  // A pan far away, the List at its top: it reads what the decode holds there.
  await page.keyboard.press("Home");
  expect(await firstRow()).toBe(before);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(40_000_000, 40_060_000));
  await settled(view);
  await expect.poll(firstRow, { timeout: 5_000 }).not.toBe(before);
  expect(parseFloat((await firstRow())!)).toBeGreaterThan(39);
});

test("a double click on an item's box zooms to it, a quarter of its length either side, as the Selected menu's Zoom to it does", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const it = await picked(view);
  expect(it.label).toBe(READ_LABEL);
  await expect(menuItems(view, "selected")).toHaveCount(0);
  await menuButton(view, "selected").click();
  await expect(view.getByRole("menuitem", { name: /^Zoom to it/ })).toContainText("double-click");
  await page.keyboard.press("Escape");
  const at = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const handles = [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part="row-handle"]')];
    const x = (v as unknown as { tickAt(x: number): number }).tickAt(c.x + 100);
    const y = (v as unknown as { tickAt(x: number): number }).tickAt(c.x + 200);
    return { x: c.x + 100 + ((t - x) / (y - x)) * 100, y: c.y + handles.at(-1)!.offsetTop + 16 };
  }, 377_120_000);
  await page.mouse.dblclick(at.x, at.y);
  await settled(view);
  const quarter = (it.end - it.start) / 4;
  await expect.poll(async () => (await win(view)).start).toBeCloseTo(it.start - quarter, -1);
  expect((await win(view)).end).toBeCloseTo(it.end + quarter, -1);
  expect((await item(view))?.citation).toBe(it.citation);
});

test("Shift-drag on the plot selects a span, as a drag on the time axis does, the window staying; a Shift-press that moves less than a drag places a cursor; a plain drag that can't pan says how to select", async ({ page }) => {
  const view = await open(page, "src=fixtures/identify-swd.tickwave&window=377000000%20377150000");
  const selection = () => view.evaluate((v) => (v as unknown as { selection: { start: number; end: number } | null }).selection);
  const cursors = () => view.evaluate((v) => (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors);
  const box = (await view.locator(".plot").boundingBox())!;
  const tickAt = (x: number) => view.evaluate((v, x) => (v as unknown as { tickAt(x: number): number }).tickAt(x), x);
  const y = box.y + 20;
  const [x0, x1] = [box.x + box.width * 0.4, box.x + box.width * 0.7];
  const w = await win(view);
  await page.keyboard.down("Shift");
  await page.mouse.move(x0, y);
  await page.mouse.down();
  await page.mouse.move((x0 + x1) / 2, y, { steps: 4 });
  await page.mouse.move(x1, y, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  const s = (await selection())!;
  expect(s).not.toBeNull();
  expect(Math.abs(s.start - (await tickAt(x0)))).toBeLessThan(2_000);
  expect(Math.abs(s.end - (await tickAt(x1)))).toBeLessThan(2_000);
  expect(await win(view)).toEqual(w);
  await expect(view.locator(".readout")).toContainText("Selection");
  // Under a drag's few pixels, a click: cursor A.
  await page.keyboard.press("Escape");
  await view.locator(".plot").focus();
  await page.keyboard.press("Escape");
  await page.keyboard.down("Shift");
  await page.mouse.move(x0, y);
  await page.mouse.down();
  await page.mouse.move(x0 + 2, y);
  await page.mouse.up();
  await page.keyboard.up("Shift");
  expect(await selection()).toBeNull();
  expect((await cursors()).a).not.toBeNull();
  // The whole capture, which a plain drag can't pan: it says how to select.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 1e12));
  await settled(view);
  const whole = await win(view);
  await page.mouse.move(x0, y);
  await page.mouse.down();
  await page.mouse.move(x1, y, { steps: 6 });
  await page.mouse.up();
  expect(await win(view)).toEqual(whole);
  await expect(view.locator(".hint")).toHaveText("Shift-drag to select a span");
  expect(await view.locator(".plot").getAttribute("aria-label")).toContain("Shift-drag on the plot");
});

test("every ⋯ menu opens from its button by the arrows, moves by them, takes an item with Enter, and Escape closes it, giving the focus back to its button; each item names its key", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await picked(view);
  const focused = () => view.evaluate((v) => {
    const a = v.shadowRoot!.activeElement as HTMLElement | null;
    return a?.getAttribute("role") === "menuitem" ? a.querySelector(".label")!.textContent : (a?.getAttribute("part") ?? null);
  });
  for (const [place, tab, first, last, name] of [
    ["toolbar", null, "Fit the whole capture", "Add decoder…", "More for the view"],
    ["selected", "selected", "Copy the citation", "Zoom to it", "More for the selected item"],
    ["list", "list", "Copy the rows", "Download as wire.tsv", "More for the List"],
    ["track", null, "Remove", "Remove", "More for SWD"],
  ] as const) {
    if (tab) await view.locator(`[role=tab][data-tab=${tab}]`).click();
    // A track's ⋯ shows while its name has the focus.
    if (place === "track") await view.locator(".track-name > button.name").first().focus();
    const button = menuButton(view, place);
    await expect(button).toHaveAccessibleName(name);
    await expect(button).toHaveAttribute("aria-haspopup", "menu");
    await button.focus();
    await page.keyboard.press("ArrowDown");
    await expect(button).toHaveAttribute("aria-expanded", "true");
    await expect(view.locator(`[part~="${place}-menu"]`)).toHaveAttribute("role", "menu");
    await expect(view.locator(`[part~="${place}-menu"]`)).toHaveAccessibleName(name);
    const live = await menuItems(view, place).evaluateAll((es) => es.filter((e) => e.getAttribute("aria-disabled") !== "true").length);
    if (live > 0) {
      expect(await focused(), place).toBe(first);
      await page.keyboard.press("End");
      expect(await focused(), place).toBe(last);
      await page.keyboard.press("ArrowDown");
      expect(await focused(), place).toBe(first);
    }
    await page.keyboard.press("Escape");
    await expect(button).toHaveAttribute("aria-expanded", "false");
    await expect(button).toBeFocused();
    await page.keyboard.press("ArrowUp");
    if (live > 0) expect(await focused(), place).toBe(last);
    await page.keyboard.press("Escape");
  }
  // The toolbar's items name their keys, and Enter takes one: Zoom in narrows the window.
  await menuButton(view, "toolbar").focus();
  await page.keyboard.press("ArrowDown");
  expect(await menuItems(view, "toolbar").evaluateAll((es) => es.map((e) => e.getAttribute("aria-keyshortcuts")))).toEqual(["Home", "ArrowUp", "ArrowDown", null, null, null]);
  expect(await menuItems(view, "toolbar").locator(".keys").allTextContents()).toEqual(["Home", "↑", "↓"]);
  const before = await win(view);
  await page.keyboard.press("ArrowDown");
  expect(await focused()).toBe("Zoom in");
  await page.keyboard.press("Enter");
  await expect(menuButton(view, "toolbar")).toHaveAttribute("aria-expanded", "false");
  await expect(menuButton(view, "toolbar")).toBeFocused();
  await expect.poll(async () => { const w = await win(view); return w.end - w.start; }).toBeLessThan(before.end - before.start);
  // A press off the menu closes it.
  await menuButton(view, "toolbar").click();
  await page.mouse.click(5, 5);
  await expect(menuButton(view, "toolbar")).toHaveAttribute("aria-expanded", "false");
});

test.describe("at 390, every menu and list", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("opens inside the view, toward the side with room, the List's ⋯ at the panel's right edge too", async ({ page }) => {
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
    await clickTrack(page, view, 377_120_000);
    await picked(view);
    const viewer = await view.evaluate((v) => v.shadowRoot!.querySelector(".viewer")!.getBoundingClientRect().toJSON() as DOMRect);
    // Placed again as its choices come and widen it: inside once it has settled.
    const inside = async (sel: string) => {
      const rect = () => view.evaluate((v, s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().toJSON() as DOMRect, sel);
      await expect.poll(async () => { const r = await rect(); return r.width > 0 && r.left >= viewer.left && r.right <= viewer.right; }, { message: sel }).toBe(true);
    };
    await menuButton(view, "toolbar").click();
    await inside('[part~="toolbar-menu"]');
    await page.keyboard.press("Escape");
    await view.locator("[role=tab][data-tab=list]").click();
    await menuButton(view, "list").click();
    await inside('[part~="list-menu"]');
    await page.keyboard.press("Escape");
    await pickerButton(view, "list").click();
    await inside('[part~="list-picker"]');
    await page.keyboard.press("Escape");
    // A track's ⋯, beside its name in the names column.
    await view.locator(".track-name > button.name").first().focus();
    await menuButton(view, "track").first().click();
    await inside('[part~="track-menu"]:not([hidden])');
    await page.keyboard.press("Escape");
  });
});

test.describe("at 1280, a view wider than --tickwave-panel-beside", () => {
  test.use({ viewport: { width: 1280, height: 800 } });
  const rect = (view: Locator, sel: string) => view.evaluate((v, s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().toJSON() as DOMRect, sel);
  /** Axis ticks a point of the plot's traces. */
  const scale = (view: Locator) => view.evaluate((v) => {
    const w = (v as unknown as { window: { start: number; end: number } }).window;
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const at = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    return { per: at(c.width / 2 + 100) - at(c.width / 2), start: w.start, end: w.end };
  });

  test("opens the panel beside the plot, reserving no column before: the plot keeps its start and scale, its end coming in; the readout under the plot, the toolbar across the view; put away, the end goes back out", async ({ page }) => {
    // The read starts 15 µs in: it stays whole however far the end comes in.
    const view = await open(page, "src=fixtures/decoding.record.tickwave&window=377080000%20377230000", true);
    const width = await view.evaluate((v) => v.getBoundingClientRect().width);
    expect(width).toBeGreaterThanOrEqual(1200);
    const plotBefore = await rect(view, ".plot");
    const before = await scale(view);
    await clickTrack(page, view, 377_120_000);
    await picked(view);
    await expect(view.locator(".viewer")).toHaveClass(/beside/);
    const [plot, panel, toolbar, viewer, readout] = await Promise.all([".plot", ".panel", ".toolbar", ".viewer", ".readout"].map((s) => rect(view, s)));
    expect(panel.left).toBeGreaterThanOrEqual(plot.right);
    // A third of the view, 360 to 480 px: its column, the panel and its margins.
    const margins = await view.locator(".panel").evaluate((p) => parseFloat(getComputedStyle(p).marginLeft) + parseFloat(getComputedStyle(p).marginRight));
    expect(Math.round(panel.width + margins)).toBe(Math.round(Math.min(480, Math.max(360, width / 3))));
    expect(plot.width).toBeLessThan(plotBefore.width - 300);
    expect(readout.top).toBeGreaterThanOrEqual(plot.bottom - 1);
    expect(readout.right).toBeLessThanOrEqual(panel.left + 1);
    expect(toolbar.width).toBeGreaterThan(viewer.width - 30);
    // At least 12 lines, sticking under the toolbar.
    expect(await view.locator(".panel .body").evaluate((b) => parseFloat(getComputedStyle(b).maxHeight))).toBeGreaterThanOrEqual(12 * 18);
    expect(await view.locator(".panel").evaluate((p) => getComputedStyle(p).position)).toBe("sticky");
    const after = await scale(view);
    expect(after.start).toBe(before.start);
    expect(Math.abs(after.per - before.per) / before.per).toBeLessThan(0.01);
    expect(after.end).toBeLessThan(before.end);
    // The read stays whole: it began in the window's first part.
    const it = await closedItem(view);
    expect(it.end).toBeLessThanOrEqual(after.end);
    // Put away: under no more, the end back out, the start as it was.
    await panelButton(view).click();
    await expect(view.locator(".viewer")).not.toHaveClass(/beside/);
    const back = await scale(view);
    expect(back.start).toBe(before.start);
    expect(Math.abs(back.end - before.end) / (before.end - before.start)).toBeLessThan(0.01);
  });

  test("a selected item the narrower window would cut moves the window just enough to keep it whole", async ({ page }) => {
    // The read ends near the window's end: beside, the end comes in past it.
    const view = await open(page, "src=fixtures/decoding.record.tickwave&window=377000000%20377150000", true);
    const before = await scale(view);
    await clickTrack(page, view, 377_120_000);
    const it = await picked(view);
    await expect(view.locator(".viewer")).toHaveClass(/beside/);
    const after = await scale(view);
    expect(after.end).toBeGreaterThanOrEqual(it.end);
    expect(after.start).toBeGreaterThan(before.start);
    expect(after.start).toBeLessThanOrEqual(it.start);
    expect(Math.abs(after.per - before.per) / before.per).toBeLessThan(0.01);
  });

  test("in a view the page gives no height, the rows keep theirs as a taller panel opens beside them", async ({ page }) => {
    const view = await open(page, "src=fixtures/uart.tickwave", true);
    await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "uart"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\n'));
    const height = async (of: string) => (await view.locator(of).first().boundingBox())!.height;
    await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(1);
    await settled(view);
    const before = await height("canvas");
    await view.locator(".panel-open").click();
    await view.locator("[role=tab]", { hasText: "List" }).click();
    await expect.poll(() => height('[part~="panel"]')).toBeGreaterThan(before + 60);
    // Laid out anew, they don't take the panel's height for the page's.
    const row = view.locator('[part="row-handle"]').first();
    await row.press("Enter");
    expect(await height("canvas")).toBe(before);
    // The panel grows and shrinks with them.
    const least = await height('[part~="panel"]');
    await row.press("End");
    await expect.poll(() => height('[part~="panel"]')).toBeGreaterThan(least + 20);
    await row.press("Enter");
    await expect.poll(() => height('[part~="panel"]')).toBe(least);
  });

  test("in a view the page gives a height, the panel is as tall as the plot beside it, and shrinks as the view does", async ({ page }) => {
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`, true);
    const high = (px: number) => view.evaluate((v, h) => void ((v as HTMLElement).style.height = `${h}px`), px);
    await high(700);
    await view.locator(".panel-open").click();
    await view.getByRole("tab", { name: "Text" }).click();
    const [panel, main] = [view.locator('[part~="panel"]'), view.locator(".main")];
    const heights = async () => [(await panel.boundingBox())!.height, (await main.boundingBox())!.height];
    await expect.poll(async () => (await heights())[1]).toBeGreaterThan(500);
    await high(400);
    await expect.poll(async () => Math.max(...(await heights()))).toBeLessThan(400);
  });

  test("--tickwave-panel-beside: none keeps the panel under the plot, as a length past the view's width does", async ({ page }) => {
    for (const value of ["none", "2000px"]) {
      const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent(`--tickwave-panel-beside: ${value}`)}`, true);
      await clickTrack(page, view, 377_120_000);
      await picked(view);
      await expect(view.locator(".viewer")).not.toHaveClass(/beside/);
      const [plot, panel] = await Promise.all([".plot", ".panel"].map((s) => rect(view, s)));
      expect(panel.top, value).toBeGreaterThanOrEqual(plot.bottom);
      await page.goto("about:blank");
    }
  });
});

test("a span dragged over a decoded track starts on the channels' edge near it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=377118000%20377122000`);
  await clickTrack(page, view, 377_120_000);
  const { start } = await picked(view);
  await view.evaluate((v, t) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(t - 1_000, t + 1_000), start);
  await settled(view);
  const track = (await view.locator('[part="row-handle"]').last().boundingBox())!;
  const x = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const at = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(x);
    const [a, b] = [c.x + c.width * 0.4, c.x + c.width * 0.6];
    return a + ((t - at(a)) / (at(b) - at(a))) * (b - a);
  }, start);
  await page.keyboard.down("Shift");
  // From its right: the other channel has an edge a tick before it.
  await page.mouse.move(x + 4, track.y + 16);
  await page.mouse.down();
  await page.mouse.move(x + 150, track.y + 16, { steps: 3 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selection: { start: number } | null }).selection?.start)).toBe(start);
});

test("the List lists the selection's items, decoded for it whatever the window; a row selects its item, bringing it into view; back on the window, the span is let go", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=377000000%20379000000`);
  // A selection from 377.5 to 378.5 ms by a Shift-drag across the plot.
  const box = (await view.locator(".plot").boundingBox())!;
  const xAt = (t: number) => view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const at = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    const [a, b] = [c.width * 0.4, c.width * 0.6];
    return c.x + a + ((t - at(a)) / (at(b) - at(a))) * (b - a);
  }, t);
  const [x0, x1] = [await xAt(377_500_000), await xAt(378_500_000)];
  await page.keyboard.down("Shift");
  await page.mouse.move(x0, box.y + 20);
  await page.mouse.down();
  await page.mouse.move(x1, box.y + 20, { steps: 6 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  const sel = (await view.evaluate((v) => (v as unknown as { selection: { start: number; end: number } | null }).selection))!;
  expect(sel).not.toBeNull();
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(385_000_000, 386_000_000));
  await settled(view);
  await panelButton(view).click();
  await view.locator("[role=tab][data-tab=list]").click();
  const body = view.locator(".panel .body");
  const span = body.locator("select[data-key=span]");
  await expect(span.locator("option")).toHaveText(["the window", "the selection"]);
  const rowTimes = () => body.locator(".rows .row .time").allTextContents();
  await expect.poll(async () => (await rowTimes()).length).toBeGreaterThan(0);
  // The window's: the items that meet it, though its decode reaches past both its ends.
  const windowRows = (await rowTimes()).map(parseFloat);
  expect(windowRows.every((t) => t >= 384.9 && t <= 386)).toBe(true);
  await span.selectOption("selection");
  await expect.poll(async () => { const t = await rowTimes(); return t.length > 0 && t.every((x) => parseFloat(x) < 379); }, { timeout: 20_000 }).toBe(true);
  await expect(body.locator(".tab-note")).toHaveText("");
  const times = (await rowTimes()).map(parseFloat);
  expect(times.every((t) => t >= sel.start / 1e6 - 0.2 && t <= sel.end / 1e6)).toBe(true);
  // The plot didn't move for it.
  expect((await win(view)).start).toBe(385_000_000);
  // A row selects its item, bringing it into view.
  await body.locator(".rows .row").nth(2).click();
  await expect.poll(async () => (await item(view))?.start ?? Infinity, { timeout: 20_000 }).toBeLessThan(379_000_000);
  const w = await win(view);
  const it = await closedItem(view);
  expect(it.start).toBeGreaterThanOrEqual(w.start);
  expect(it.end).toBeLessThanOrEqual(w.end);
  // Back on the window.
  await span.selectOption("window");
  await expect.poll(async () => { const t = (await rowTimes()).map(parseFloat); return t.length > 0 && t.every((x) => x >= w.start / 1e6 - 0.1 && x <= w.end / 1e6); }).toBe(true);
});

test("the List's span is decoded again for the analysis it lists once the selection moves to another, not left reading", async ({ page }) => {
  const sessions = '[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  const view = await open(page, `src=${RECORD}&window=377000000%20379000000`);
  const recipe = await view.evaluate((v) => (v as unknown as { recipe: string }).recipe);
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${recipe}\n${sessions}`);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(2);
  await settled(view);
  // A selection across the plot's middle, by a Shift-drag.
  const box = (await view.locator(".plot").boundingBox())!;
  const y = box.y + box.height / 2;
  await page.keyboard.down("Shift");
  await page.mouse.move(box.x + box.width * 0.2, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.8, y, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  expect(await view.evaluate((v) => (v as unknown as { selection: unknown }).selection)).not.toBeNull();
  // A transfer selected, so the List lists SWD; its span the selection.
  await clickTrack(page, view, 377_120_000);
  await expect.poll(async () => (await item(view))?.kind).toBe("transfer");
  await view.locator("[role=tab][data-tab=list]").click();
  const body = view.locator(".panel .body");
  await body.locator("select[data-key=span]").selectOption("selection");
  const kinds = () => body.locator(".rows .row .kind").allTextContents();
  await expect.poll(async () => (await kinds()).includes("transfer"), { timeout: 20_000 }).toBe(true);
  // The sessions' item that reads the transfer, from the Selected tab: the List lists the sessions'
  // items now, over the same span.
  await view.locator("[role=tab][data-tab=selected]").click();
  await body.locator('button.link[data-key^="reader "]').first().click();
  await expect.poll(async () => (await item(view))?.citation).toMatch(/^sessions\//);
  await view.locator("[role=tab][data-tab=list]").click();
  await expect(body.locator("select[data-key=span]")).toHaveValue("selection");
  await expect.poll(async () => (await kinds()).includes("session"), { timeout: 20_000 }).toBe(true);
  await expect(body.locator(".tab-note")).toHaveText("");
});

/** A page's change of a view: another recipe, or its channels moved. */
type Changing = { recipe?: string; shape?: Record<string, { offset: number }> };

/** The rows tab `tab` shows over `src` once `first`, then `change` where given, are made, scrolled to
 * `top` in between; the List's over a selection. The rows before the change, and what reads them. */
async function rowsAfter(page: Page, src: string, tab: "list" | "text", top: number, first: Changing, change: Changing | null) {
  const make = (view: Locator, c: Changing) =>
    view.evaluate((v, c) => {
      const w = v as unknown as { recipe: string; shape: unknown };
      if (c.recipe !== undefined) w.recipe = c.recipe;
      if (c.shape !== undefined) w.shape = c.shape;
    }, c);
  const view = await open(page, `src=${src}&shaping`);
  await make(view, first);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length), { timeout: 20_000 }).toBeGreaterThan(0);
  await settled(view);
  const box = (await view.locator(".plot").boundingBox())!;
  await page.keyboard.down("Shift");
  await page.mouse.move(box.x + box.width * 0.2, box.y + 20);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.9, box.y + 20, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  await panelButton(view).click();
  await view.locator(`[role=tab][data-tab=${tab}]`).click();
  const body = view.locator(".panel .body");
  if (tab === "list") await body.locator("select[data-key=span]").selectOption("selection");
  await expect(body.locator(".rows .row").nth(3)).toBeVisible({ timeout: 20_000 });
  await expect(body.locator(".tab-note")).toHaveText("");
  const rows = body.locator(".rows");
  await rows.evaluate((r, top) => void (r.scrollTop = top), top);
  const read = () => rows.evaluate((r) => ({ rows: [...r.querySelectorAll(".row")].map((x) => x.textContent!), note: r.parentElement!.querySelector(".tab-note")!.textContent, top: r.scrollTop }));
  // The rows are drawn for where it is scrolled to at its next frame.
  await expect.poll(() => rows.evaluate((r) => Math.floor(r.scrollTop / 18) * 18 - r.querySelector<HTMLElement>(".row")!.offsetTop)).toBe(0);
  const before = await read();
  expect(before.top).toBe(top);
  if (change) await make(view, change);
  return { before, read };
}

const uart = (data: number) => `[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\nsettings = { data = ${data} }\n`;
const MEM =
  '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
  '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n\n' +
  '[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adi" } }\n';
for (const [what, src, tab, first, change] of [
  ["the List over the selection is read again after a setting changes", "fixtures/uart.tickwave", "list", { recipe: uart(8) }, { recipe: uart(7) }],
  ["the List over the selection is read again after a channel moves", "fixtures/uart.tickwave", "list", { recipe: uart(8) }, { shape: { TX: { offset: 50_000 } } }],
  // Its tracks count the items there, so the decode holds the window for the Text alone.
  ["the Text of a window too full to draw is read again after its channels move", LONG, "text", { recipe: MEM }, { shape: { SWCLK: { offset: 1_000_000 }, SWDIO: { offset: 1_000_000 } } }],
] as [string, string, "list" | "text", Changing, Changing][])
  test(`${what}, as in a view opened so, and stays where it was scrolled to`, async ({ page, context }) => {
    test.skip(!existsSync(src), "scripts/generate.ts writes the recording");
    const fresh = await rowsAfter(await context.newPage(), src, tab, 60, { ...first, ...change }, null);
    const live = await rowsAfter(page, src, tab, 60, first, change);
    expect(live.before.rows).not.toEqual(fresh.before.rows);
    await expect.poll(live.read, { timeout: 10_000 }).toEqual(fresh.before);
  });

test("on a view with no annotations, the stepper comes with a selection and holds its width as the selected item's kind changes", async ({ page }) => {
  const view = await open(page, `src=fixtures/identify-swd.tickwave&window=${READ.start}%20${READ.end}`);
  const swd = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
  // No tables: the Panel button binds a decode of none, which the recipe then sets.
  await panelButton(view).click();
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), swd);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(1);
  await settled(view);
  await expect(view.locator(".steps")).toBeHidden();
  await clickTrack(page, view, 377_120_000);
  await expect.poll(async () => (await item(view))?.kind).toBe("transfer");
  await expect(view.locator(".steps .kind option:checked")).toHaveText("transfer");
  await expect(view.locator(".steps .count")).toHaveText("–");
  const boxes = () => Promise.all([".steps .kind", ".steps .prev", ".steps .next"].map((s) => view.locator(s).boundingBox()));
  const transfer = await boxes();
  // A kind of a shorter name, from the List: the stepper as wide as it was.
  await view.locator("[role=tab]", { hasText: "List" }).click();
  await view.locator(".panel .rows [role=option]").filter({ has: page.locator(".kind", { hasText: /^ack$/ }) }).first().click();
  await expect.poll(async () => (await item(view))?.kind).toBe("ack");
  await expect(view.locator(".steps .kind option:checked")).toHaveText("ack");
  expect(await boxes()).toEqual(transfer);
  // No selection: no kind to step, and the stepper goes.
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string | null }).selectedItem = null));
  await expect(view.locator(".steps")).toBeHidden();
});

test("a recipe the page sets that the record no longer gives whole has its line on the record in place once the view settles, and nothing moves after", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const sessions = '[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  const view = await open(page, `src=${RECORD}&window=377000000%20379000000`, true);
  const placed = () =>
    view.evaluate((v) => {
      const line = v.shadowRoot!.querySelector<HTMLElement>(".record-line")!;
      const plot = v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect();
      return { shown: !line.hidden && line.style.visibility !== "hidden", plot: Math.round(plot.top) };
    });
  const before = await placed();
  expect(before.shown).toBe(false);
  // Whether the line is laid out as the view says the change is made.
  await view.evaluate((v) => {
    v.addEventListener("tickwave-decode", () => {
      const line = v.shadowRoot!.querySelector<HTMLElement>(".record-line")!;
      (window as unknown as { lined: boolean[] }).lined = [...((window as unknown as { lined?: boolean[] }).lined ?? []), !line.hidden && line.style.visibility !== "hidden"];
    });
  });
  const recipe = await view.evaluate((v) => (v as unknown as { recipe: string }).recipe);
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${recipe}\n${sessions}`);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(2);
  expect(await page.evaluate(() => (window as unknown as { lined: boolean[] }).lined[0]), "laid out with the change").toBe(true);
  await settled(view);
  const at = await placed();
  expect(at.shown, "the line on the record, with the change").toBe(true);
  expect(at.plot).toBeGreaterThan(before.plot);
  await page.waitForTimeout(400);
  expect(await placed()).toEqual(at);
});

for (const width of [1280, 320]) {
  test(`at ${width}, every control of the List's bar reads whole, the bar wrapping between its groups, never a control on a line alone`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const sessions = '[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
    const view = await open(page, `src=${RECORD}&window=377000000%20379000000`, true);
    const recipe = await view.evaluate((v) => (v as unknown as { recipe: string }).recipe);
    await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${recipe}\n${sessions}`);
    await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(2);
    await settled(view);
    // A selection, so the span dropdown offers it. Across the plot's middle: the line on the decode
    // record can come in above the plot after the view has settled, moving it down.
    const box = (await view.locator(".plot").boundingBox())!;
    const y = box.y + box.height / 2;
    await page.keyboard.down("Shift");
    await page.mouse.move(box.x + box.width * 0.5, y);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.7, y, { steps: 4 });
    await page.mouse.up();
    await page.keyboard.up("Shift");
    expect(await view.evaluate((v) => (v as unknown as { selection: unknown }).selection), "Shift-drag selected a span").not.toBeNull();
    await panelButton(view).click();
    await view.locator("[role=tab][data-tab=list]").click();
    const bar = view.locator(".panel .tab-bar");
    await expect(bar.locator("select[data-key=span] option")).toHaveText(["the window", "the selection"]);
    const laid = await bar.evaluate((b) => {
      const within = b.getBoundingClientRect();
      const controls = [...b.querySelectorAll<HTMLElement>("select, button")];
      return controls.map((c) => {
        const r = c.getBoundingClientRect();
        // What the control takes left to itself: a copy of it laid out with nothing to fit.
        const free = c.cloneNode(true) as HTMLElement;
        free.style.cssText = "position: absolute; visibility: hidden; flex: none; width: auto; max-width: none; min-width: 0";
        b.append(free);
        const natural = free.getBoundingClientRect().width;
        free.remove();
        // Inside the bar, and the bar inside the page: none runs out past its end.
        const inside = r.left >= within.left - 0.5 && r.right <= Math.min(within.right, document.documentElement.clientWidth) + 0.5;
        return { name: c.getAttribute("aria-label") ?? c.textContent!.trim(), width: r.width, natural, top: r.top, bottom: r.bottom, cut: c.scrollWidth > c.clientWidth + 1, inside };
      });
    });
    for (const c of laid) {
      expect(c.width, `${c.name} at ${width}`).toBeGreaterThanOrEqual(c.natural - 0.5);
      expect(c.cut, `${c.name} at ${width}`).toBe(false);
      expect(c.inside, `${c.name} at ${width}, inside the bar`).toBe(true);
    }
    // Controls by line: each line holds two at least.
    const lines: (typeof laid)[] = [];
    for (const c of laid) {
      const line = lines.find((l) => c.top < l[0].bottom && l[0].top < c.bottom);
      if (line) line.push(c);
      else lines.push([c]);
    }
    expect(lines.map((l) => l.length).every((n) => n >= 2), JSON.stringify(lines.map((l) => l.map((c) => c.name)))).toBe(true);
  });
}

async function openPending(page: Page) {
  // Delay the transfer's end until the next window, leaving its framing hint intact.
  await page.addInitScript(() => {
    const post = Worker.prototype.postMessage;
    const watched = new WeakSet<Worker>();
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string }, ...args: unknown[]) {
      if (m.op === "select" && !watched.has(this)) {
        watched.add(this);
        const receive = this.onmessage!;
        this.onmessage = (event) => {
          const value = event.data.value;
          if (value?.citation && value.frameEnd !== undefined && document.body.hasAttribute("data-hold")) {
            document.addEventListener("release", () => this.onmessage!(event), { once: true });
            document.body.setAttribute("data-held", "");
            document.body.removeAttribute("data-hold");
            return;
          }
          if (value?.citation && value.frameEnd !== undefined && !document.body.hasAttribute("data-closed")) {
            value.end = null;
            value.status = document.body.dataset.status ?? "end not yet known";
            if (document.body.hasAttribute("data-cut")) {
              value.cut = "gap";
              value.status = "complete";
              const n = Number(document.body.dataset.polls ?? 0);
              document.body.dataset.polls = String(n + 1);
            }
          }
          receive.call(this, event);
        };
      }
      return (post as (...a: unknown[]) => void).call(this, m, ...args);
    };
  });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await expect(view.locator(".panel")).toContainText("end not yet known");
  const pending = await item(view);
  expect(pending).toHaveProperty("end", null);
  expect(pending).not.toHaveProperty("frameEnd");
  expect(await seen(page, "items")).toEqual([pending]);
  return { view, pending };
}

test("an open selection ignores a late reply after it is cleared", async ({ page }) => {
  const { view, pending } = await openPending(page);
  await page.evaluate(() => document.body.setAttribute("data-hold", ""));
  await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end + 100), READ);
  await expect(page.locator("body")).toHaveAttribute("data-held", "");
  // A reply that says other than the last did, which would show were it taken.
  await view.evaluate((v) => {
    (v as unknown as { selectedItem: null }).selectedItem = null;
    document.body.setAttribute("data-status", "a late reply");
    document.dispatchEvent(new Event("release"));
  });
  await settled(view);
  expect(await item(view)).toBeNull();
  expect(await seen(page, "items")).toEqual([pending, null]);
});

test("an open selection reports its end once when a fresh answer finds it", async ({ page }) => {
  const { view, pending } = await openPending(page);
  await page.evaluate(() => document.body.setAttribute("data-closed", ""));
  for (const by of [100, 200]) {
    await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), { ...READ, end: READ.end + by });
    await settled(view);
    await expect.poll(async () => (await item(view))?.end).toBeGreaterThan(READ.start);
  }
  const closed = await item(view);
  expect(closed?.citation).toBe(pending?.citation);
  expect(closed).not.toHaveProperty("frameEnd");
  await expect(view.locator(".panel")).not.toContainText("end not yet known");
  expect(await seen(page, "items")).toEqual([pending, closed]);
});

/** The pending selection `openPending` opens, the window moved so the decode answers again, and
 * the selection's next reply held while `answer` runs in the page, then let go. Then the plot's
 * frames drawn since, the panel's nodes changed since, and whether `selectedItem` is the object it
 * was. */
async function heldAnswer(page: Page, answer: () => void) {
  // Every whole-canvas clear on the page: a plot's frame.
  await page.addInitScript(() => {
    const w = window as unknown as { draws: number };
    w.draws = 0;
    const clear = CanvasRenderingContext2D.prototype.clearRect;
    CanvasRenderingContext2D.prototype.clearRect = function (this: CanvasRenderingContext2D, x: number, y: number, width: number, height: number) {
      if (this.canvas.isConnected && x === 0 && y === 0 && width === this.canvas.width && height === this.canvas.height) w.draws++;
      clear.call(this, x, y, width, height);
    };
  });
  const { view, pending } = await openPending(page);
  await page.evaluate(() => document.body.setAttribute("data-hold", ""));
  await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), { ...READ, end: READ.end + 100 });
  await expect(page.locator("body")).toHaveAttribute("data-held", "");
  await settled(view);
  await view.evaluate((v) => {
    const w = window as unknown as { draws: number; drawsBefore: number; changed: Node[]; itemBefore: unknown };
    w.drawsBefore = w.draws;
    w.changed = [];
    w.itemBefore = (v as unknown as { selectedItem: unknown }).selectedItem;
    new MutationObserver((m) => w.changed.push(...m.map((r) => r.target))).observe(v.shadowRoot!.querySelector(".panel")!, { subtree: true, childList: true, characterData: true, attributes: true });
  });
  await page.evaluate(answer);
  await page.evaluate(() => document.dispatchEvent(new Event("release")));
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const after = await view.evaluate((v) => {
    const w = window as unknown as { draws: number; drawsBefore: number; changed: Node[]; itemBefore: unknown };
    const named = (n: Node) => (n instanceof Element ? n.className || n.localName : n.nodeName);
    return { draws: w.draws - w.drawsBefore, changed: w.changed.map(named), sameItem: (v as unknown as { selectedItem: unknown }).selectedItem === w.itemBefore };
  });
  return { view, pending, after };
}

test("an open selection's answer that shows what the last did draws, changes and fires nothing", async ({ page }) => {
  const { pending, after } = await heldAnswer(page, () => {});
  expect(after).toEqual({ draws: 0, changed: [], sameItem: true });
  expect(await seen(page, "items")).toEqual([pending]);
});

test("an open selection's answer with other words changes those alone, and draws no frame", async ({ page }) => {
  const { view, pending, after } = await heldAnswer(page, () => void (document.body.dataset.status = "end not yet known, still decoding"));
  expect(after).toEqual({ draws: 0, changed: ["scroll"], sameItem: false });
  await expect(view.locator(".panel .status")).toHaveText("end not yet known, still decoding");
  expect(await seen(page, "items")).toEqual([pending]);
});

test("a gap leaves a pending selection without an end, another event or more reads", async ({ page }) => {
  const { view, pending } = await openPending(page);
  await page.evaluate(() => document.body.setAttribute("data-cut", ""));
  for (const by of [100, 200]) {
    await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), { ...READ, end: READ.end + by });
    await settled(view);
    await expect(view.locator(".panel .cut > span:first-child")).toHaveText("end not recorded (gap)");
    await expect(page.locator("body")).toHaveAttribute("data-polls", "1");
    expect(await item(view)).toEqual(pending);
    expect(await seen(page, "items")).toEqual([pending]);
  }
});

for (const when of ["its recording is read", "its sidecar is read", "its decode is bound"])
  for (const tab of ["selected", "list"])
    test(`a panel opened on the ${tab} tab before ${when} stays open there, and shows what one opened after does`, async ({ page, context }) => {
      // Recorded, the decode makes no pass, whose end would tell the panel.
      const query = `${when === "its decode is bound" ? `src=${RECORD}` : "annotations=fixtures/persistence.annotations.toml"}&window=${READ.start}%20${READ.end}`;
      const press = async (view: Locator) => {
        await panelButton(view).click();
        await view.locator(`[role=tab][data-tab=${tab}]`).click();
      };
      const shown = (view: Locator) =>
        view.locator(".panel").evaluate((p) => ({
          shut: (p as HTMLElement).hidden,
          tab: p.querySelector("[role=tab][aria-selected=true]")!.textContent,
          analyses: [...p.querySelectorAll("select[data-key=analysis] option")].map((o) => o.textContent),
          kinds: p.querySelector("[data-key=kinds]")?.getAttribute("aria-label") ?? null,
          body: [...p.querySelectorAll(".body p, .rows .row")].map((e) => e.textContent),
        }));
      const after = await open(await context.newPage(), query);
      await press(after);
      if (tab === "list") await expect(after.locator(".panel .rows .row").first()).toBeVisible();
      const want = await shown(after);

      await holdable(page);
      let release!: () => void;
      const released = new Promise<void>((r) => (release = r));
      const late = when === "its recording is read" ? "**/identify-swd.tickwave*" : "**/persistence.annotations.toml";
      await page.route(late, async (route) => {
        await released;
        await route.continue();
      });
      await page.goto(`${VIEW}?${query}`);
      const view = page.locator("#v");
      await view.evaluate((v) => (v as HTMLElement).style.setProperty("--tickwave-panel-beside", "none"));
      if (when === "its decode is bound") await hold(page);
      await view.evaluate((v) => v.setAttribute("open", ""));
      if (when === "its decode is bound") await expect.poll(() => waiting(page)).toBeGreaterThan(0);
      if (when === "its sidecar is read") await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height)).not.toBe("");
      await press(view);
      expect(await shown(view)).not.toEqual(want);
      if (when === "its decode is bound") await letGo(page);
      else release();
      await settled(view);
      await expect.poll(() => shown(view), { timeout: 10_000 }).toEqual(want);
    });

test("another recording puts away a panel opened over one with nothing decoded", async ({ page }) => {
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  await panelButton(view).click();
  await expect(view.locator(".panel")).toBeVisible();
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-jtag.tickwave"));
  await settled(view);
  await expect(view.locator(".panel")).toBeHidden();
});
