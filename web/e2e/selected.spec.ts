// What is selected in a decoded view, on e2e/pages/view.html: SWD over the fixtures
// scripts/generate.ts writes, with a decode record (decoding.record.tickwave) and without
// (decoding.bundle.tickwave); an item in full in the shelf, the moves its links and the stepper
// make, `selectedItem` set by citation, `decoders` and `tickwave-decode`, the toolbar as the page
// scrolls, and the line on the decode record.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { answered, holdable } from "./held-decode.ts";
import { rowMiddle, traceMiddle } from "./rows.ts";
import { fromItemMenu, itemMenu, menuButton, menuItems } from "./menus.ts";
import { details, entry, inHead, openList, risen, rows, shelf } from "./shelf.ts";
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

/** The view `query` sets up, open and drawn. */
async function open(page: Page, query: string): Promise<Locator> {
  await listen(page);
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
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

/** Clicks SWD's row at tick `t`. */
async function clickTrack(page: Page, view: Locator, t: number): Promise<void> {
  const at = await view.evaluate((v, [t, y]) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
    const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    const [a, b] = [c.width * 0.4, c.width * 0.6];
    const [ta, tb] = [tickAt(a), tickAt(b)];
    return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + y };
  }, [t, await traceMiddle(view, "SWD")]);
  await page.mouse.click(at.x, at.y);
}

/** The item selected, once the decode has told it. */
async function picked(view: Locator): Promise<{ citation: string; kind: string; start: number; end: number; label: string }> {
  await expect.poll(() => item(view)).not.toBeNull();
  return closedItem(view);
}

const canvasTop = (view: Locator) => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect().top);

test("a click on a box shows its item in the shelf, its row in sight over it; its menu copies its value, its citation and all of it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const panel = details(view);
  await expect(shelf(view)).toBeHidden();
  const [top, middle] = [await canvasTop(view), await traceMiddle(view, "SWD")];
  await clickTrack(page, view, 377_120_000);
  await expect(panel).toBeVisible();
  // A press on what still rises has Playwright scroll the page.
  await risen(view);
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  const { citation } = await picked(view);
  expect(citation).toMatch(/^wire\/transfer\/\d+$/);
  // The rows scroll only as far as shows the one pressed, and go back once the shelf shuts.
  const sight = () => view.evaluate((v, middle) => {
    const [box, c, shelf] = [".scroll", ".drawing", ".shelf"].map((s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect());
    const y = c.top + middle;
    return box.top < y && y < box.bottom && box.bottom <= shelf.top + 0.5;
  }, middle);
  await expect.poll(sight).toBe(true);
  // An article's view takes 540 px at most, with the shelf in it.
  expect(await view.evaluate((v) => v.shadowRoot!.querySelector<HTMLElement>(".viewer")!.offsetHeight)).toBeLessThanOrEqual(540);
  expect(await win(view)).toEqual(READ);
  expect(await item(view)).toMatchObject({ citation, label: READ_LABEL });
  for (const what of ["Copy its value", "Copy the citation", "Copy as text"]) await fromItemMenu(view, what);
  const copied = await seen<string>(page, "copied");
  expect(copied.slice(0, 2)).toEqual([READ_LABEL, citation]);
  expect(copied[2].split("\n")).toContain(citation);
  expect(copied[2].split("\n")[0]).toBe(READ_LABEL);
  await panel.getByRole("button", { name: "Shut" }).click();
  await expect(shelf(view)).toBeHidden();
  expect(await canvasTop(view)).toBe(top);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a tap on a box keeps the page where it is and says the details are below", async ({ page }) => {
    // The read's box at the screen's foot, in the one row there is: the shelf that opens is under
    // it.
    const view = await open(page, `src=${RECORD}&channels=SWCLK&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin: 900px 0")}`);
    const scrolled = () => page.evaluate(() => window.scrollY);
    await view.evaluate((v, y) => window.scrollBy(0, v.shadowRoot!.querySelector(".drawing")!.getBoundingClientRect().top + y + 6 - innerHeight), await traceMiddle(view, "SWD"));
    const before = await scrolled();
    // The read's box in SWD's row.
    const at = await view.evaluate((v, [t, y]) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
      const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
      const [a, b] = [c.width * 0.4, c.width * 0.6];
      const [ta, tb] = [tickAt(a), tickAt(b)];
      return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + y };
    }, [377_120_000, await traceMiddle(view, "SWD")]);
    await page.touchscreen.tap(at.x, at.y);
    await expect.poll(async () => (await item(view))?.label).toBe(READ_LABEL);
    await expect(view.locator(".hint")).toHaveText("The item's details are below");
    await expect(view.locator(".hint")).toHaveClass(/shown/);
    expect(await scrolled()).toBe(before);
    await risen(view);
    expect(await shelf(view).evaluate((p) => p.getBoundingClientRect().top)).toBeGreaterThan(844 - 90);
  });
});

/** The box of the view's part `sel`, in the window. */
const rectOf = (view: Locator, sel: string) => view.evaluate((v, s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().toJSON() as DOMRect, sel);

test("the toolbar sticks under the page's offset while the plot is on screen, its height and controls as they were, and goes with the plot once its foot passes the toolbar's", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-bottom: 1500px; --tickwave-toolbar-top: 40px")}`);
  const [bar, fit] = [await rectOf(view, ".toolbar"), await rectOf(view, ".toolbar .menu-button")];
  // The view's top 100 px past the offset: the toolbar at the offset, the plot still under it.
  await page.evaluate((y) => window.scrollBy(0, y), bar.top - 40 + 100);
  const stuck = await rectOf(view, ".toolbar");
  expect([stuck.top, stuck.height]).toEqual([40, bar.height]);
  expect((await rectOf(view, ".toolbar .menu-button")).top - stuck.top).toBe(fit.top - bar.top);
  expect((await rectOf(view, ".plot")).bottom).toBeGreaterThan(stuck.bottom);
  // The rows' foot 50 px past the toolbar's: the toolbar goes with it, hiding none of its rows.
  await page.evaluate((y) => window.scrollBy(0, y), (await rectOf(view, ".scroll")).bottom - stuck.bottom + 50);
  const [gone, plot] = [await rectOf(view, ".toolbar"), await rectOf(view, ".scroll")];
  expect(gone.top).toBeLessThan(40);
  expect(gone.bottom).toBeLessThanOrEqual(plot.bottom + 0.5);
});

test("the stuck toolbar has a hairline under it, taking no height: none at rest, there while rows pass under it, gone once the plot's foot carries it up", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const style = "margin-bottom: 1500px; --tickwave-toolbar-top: 40px; --hair: rgb(200, 0, 0)";
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent(style)}`);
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
    await page.setViewportSize({ width, height: 700 });
    await page.goto(`/dist/site/open.html?src=fixtures/identify-swd.tickwave`);
    const view = page.locator("tickwave-view");
    await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
    await settled(view);
    // The header goes away, and the toolbar stops sticking under it, on the page's scroll event,
    // which comes with the next frame: each reading waits for it.
    const frames = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    await openList(view, "find");
    await page.addStyleTag({ content: "body { padding-bottom: 1500px; }" });
    await frames();
    // Scrolled 20 px past where the toolbar would stick under the header, or at 390 past the
    // toolbar itself: the plot, a short one, still under it. The project's base sheet keeps the
    // toolbar in its place where the header scrolls away, since the header comes back over the
    // window's top.
    const header = await page.locator("header").evaluate((h) => h.getBoundingClientRect().height);
    const bar = await rectOf(view, ".toolbar");
    await page.evaluate((y) => window.scrollBy(0, y), bar.top - (under ? header : 0) + 20);
    await frames();
    const top = (await rectOf(view, ".toolbar")).top;
    expect(top).toBeCloseTo(under ? await page.locator("header").evaluate((h) => h.getBoundingClientRect().bottom) : -20, 0);
    expect((await rectOf(view, ".plot")).bottom).toBeGreaterThan((await rectOf(view, ".toolbar")).bottom);
  });
}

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
  // A click on a box the window cuts off, as a list's row would bring into view, moves nothing.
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
  const reader = view.locator(".linked button.link").filter({ hasText: "ADIv5" });
  await expect(reader).toHaveCount(1);
  await expect(reader).toHaveText(/^read as .+ \(ADIv5, its /);
  await reader.click();
  await expect.poll(async () => (await item(view))?.citation).toMatch(/^adi\//);
  const link = view.locator(`.linked button.link[title="${transfer.citation}"]`);
  await expect(link).toHaveText(`the SWD transfer ${transfer.label}`);
  await expect(link).toHaveText(/^the SWD transfer (Read|Write) (AP|DP) 0x[0-9A-F]{2}: OK/);
  await link.click();
  await expect.poll(async () => (await item(view))?.citation).toBe(transfer.citation);
  // A link to an item 48 ms back, which the window's decode doesn't hold: selected, and in view.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(48_000_000, 48_060_000));
  await settled(view);
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "adi/ap-read/48015758"));
  await expect.poll(async () => (await item(view))?.citation).toBe("adi/ap-read/48015758");
  await view.locator('.linked button.link[title="adi/dp-write/2152"]').click();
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
  const view = await open(page, `src=${LONG}&annotations=fixtures/adi.annotations.toml&window=9080000%209140000&tag=selected-${process.pid}-${Date.now()}&after=0&stall=250`);
  const read = "adi/ap-read/9109900";
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), read);
  await expect.poll(async () => (await item(view))?.citation).toBe(read);
  const bank = view.locator('.linked button.link[title="adi/dp-write/2152"]');
  expect(await bank.count(), "decoded on its own, the window knows no write 9 ms back").toBe(0);
  await expect(bank).toHaveCount(1, { timeout: 40_000 });
  expect(await over(), "the pass is over").toBe(false);
  expect((await item(view))?.citation).toBe(read);
});

test("an item panned off screen stays in the details, and previous and next go on from it, not from the window", async ({ page }) => {
  // The WAITs before and after one, whose window's decode holds neither.
  for (const [button, to] of [["prev", "wire/wait/380384379"], ["next", "wire/wait/380861972"]]) {
    await page.goto("about:blank");
    const view = await open(page, `src=${RECORD}&window=380561000%20380576000`);
    await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "wire/wait/380563955"));
    await expect.poll(async () => (await item(view))?.citation).toBe("wire/wait/380563955");
    const heading = await details(view).locator(".heading").textContent();
    await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(388_000_000, 388_015_000));
    await settled(view);
    await expect(details(view).locator(".heading")).toHaveText(heading!);
    await view.locator(`.steps .${button}`).click();
    await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000 }).not.toBe("wire/wait/380563955");
    expect((await item(view))?.citation).toBe(to);
  }
});

test("selectedItem set to a citation selects it, moving the plot there; one naming nothing, or nothing at its anchor, leaves it null, tells the page, and the shelf says why", async ({ page }) => {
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
  await expect(details(view).locator(".why")).toHaveText('nowire/transfer/1: its analysis "nowire" isn\'t decoded');
  await set("wire/transfer/2");
  await expect.poll(async () => (await seen(page, "items")).length, { timeout: 20_000 }).toBe(items + 3);
  expect((await seen(page, "items")).at(-1)).toBeNull();
  await expect(details(view).locator(".why")).toHaveText(/^wire\/transfer\/2: missing, /);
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
  await expect(details(closed)).toBeVisible();
  await expect(details(closed).locator(".heading")).toHaveText(READ_LABEL);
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
      if (root && root.querySelector<HTMLCanvasElement>(".drawing")!.style.height !== "") {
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
  // Between the toolbar and the strip over the plot: the stage's, its column's laid out as its own.
  const order = await plain.evaluate((v) => {
    const flat = (e: Element): Element[] => [...e.children].flatMap((c) => (getComputedStyle(c).display === "contents" ? flat(c) : [c]));
    return flat(v.shadowRoot!.querySelector(".stage")!).map((c) => c.className.split(" ")[0]);
  });
  expect(order.indexOf("record-line")).toBe(order.indexOf("toolbar") + 1);
  expect(order.indexOf("over")).toBe(order.indexOf("record-line") + 1);
  expect(order.indexOf("scroll")).toBe(order.indexOf("over") + 1);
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

/** The item selected once the citation settles, or the shelf's note on why none is: read at once,
 * as a selection made between two reads takes the note away and a wait for it would never end. */
const citedOrWhy = (view: Locator) =>
  view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? v.shadowRoot!.querySelector(".card:not(.kept) .why")?.textContent ?? null);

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
    await expect(details(view).locator(".heading")).toHaveText("Read DP 0x0C: OK, 0x344B7F40");
    await expect(details(view).locator(".cell").first()).toBeVisible();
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
    await expect(details(view).locator(".why")).toHaveText(/^wire\/transfer\/2: missing, /, { timeout: 20_000 });
    await settled(view);
    // The first answer's window, shown and decoded, then the same window again: no third.
    const cites = await page.evaluate(() => (window as unknown as { cites: (number | null)[] }).cites);
    expect(cites).toHaveLength(2);
    // The plot's width, the view's 374 px less its margins: its names stand over their rows.
    expect(cites[0]).toBeGreaterThan(330);
    expect(cites[0]).toBeLessThan(374);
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

/** Previous and next past the window, on `src`, its pass finished: the window moves each makes for
 * a WAIT 180 µs on, one 3.25 ms on, none before the first transfer, and a transfer just past the
 * window that the decode holds already. */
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
      const box = (await view.locator(".drawing").boundingBox())!;
      const y = box.y + (await rowMiddle(view, "SWD"));
      await page.mouse.move(box.x + 600, y);
      await page.mouse.down();
      await page.mouse.move(box.x + 400, y, { steps: 4 });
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

const cursorsOf = (view: Locator) => view.evaluate((v) => (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors);

test("Enter on the plot selects the decoded item under cursor A, placing A at the middle first, shows it in the shelf, and next goes on from it; zoomed out, it zooms in on the items there first", async ({ page }) => {
  // The first read spans the window's middle, 377.12 ms.
  const view = await open(page, `src=${RECORD}&window=377080000%20377160000`);
  const plot = view.locator(".plot");
  await plot.focus();
  await page.keyboard.press("Enter");
  await expect.poll(() => cursorsOf(view)).toEqual({ a: 377_120_000, b: null });
  const first = await picked(view);
  expect(first.label).toBe(READ_LABEL);
  await expect(details(view).locator(".heading")).toHaveText(READ_LABEL);
  // Shift+Enter places cursor B there, the selection kept.
  await plot.focus();
  await page.keyboard.press("Shift+Enter");
  await expect.poll(() => cursorsOf(view)).toEqual({ a: 377_120_000, b: 377_120_000 });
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
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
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

test("Enter on next steps item to item, the focus staying on next; an answer equal to the one shown leaves an opened sequence open", async ({ page }) => {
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
  // The same item again: its answer equal, the card stays as it is, the sequence opened open.
  const card = details(view);
  const whole = card.locator(".cell[aria-expanded=false]").first();
  await whole.click();
  await expect(card.locator(".elements")).toBeVisible();
  await view.evaluate((v) => ((window as unknown as { shown: unknown }).shown = v.shadowRoot!.querySelector(".card:not(.kept) .elements")));
  await setItem(view, (await item(view))!.citation);
  await expect.poll(async () => (await seen(page, "items")).length).toBe(5);
  await settled(view);
  await page.waitForTimeout(300);
  await expect(card.locator(".elements")).toBeVisible();
  expect(await view.evaluate((v) => v.shadowRoot!.querySelector(".card:not(.kept) .elements") === (window as unknown as { shown: unknown }).shown)).toBe(true);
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

test("Zoom to it, in the menu of what is selected, and a press on its start, fits the window to the selected item, a quarter of its length either side, where its box shows its fullest label", async ({ page }) => {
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
  await expect(details(view).locator(".heading")).toHaveText(READ_LABEL);
  await settled(view);
  const drawn = () => page.evaluate(() => [...(window as unknown as { drawn: Set<string> }).drawn]);
  expect(await drawn()).not.toContain(READ_LABEL);
  const it = await closedItem(view);
  const quarter = (it.end - it.start) / 4;
  const wide = await win(view);
  for (const zoom of [() => fromItemMenu(view, /^Zoom to it/), () => details(view).getByRole("button", { name: /^377\.\d+\sms$/ }).click()]) {
    await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), wide);
    await settled(view);
    await zoom();
    await settled(view);
    const w = await win(view);
    expect(w.start).toBeCloseTo(it.start - quarter, -1);
    expect(w.end).toBeCloseTo(it.end + quarter, -1);
  }
  await expect.poll(drawn).toContain(READ_LABEL);
});

test("a double click on an item's box zooms to it, a quarter of its length either side, as the menu's Zoom to it does", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const it = await picked(view);
  expect(it.label).toBe(READ_LABEL);
  await itemMenu(view);
  await expect(view.getByRole("menuitem", { name: /^Zoom to it/ })).toContainText("double-click");
  await page.keyboard.press("Escape");
  // Playwright may have scrolled the page to a button that was still rising into its place.
  await page.evaluate(() => scrollTo(0, 0));
  const at = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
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

test("Shift-drag on the plot sets A and B, as a drag on the time axis does, the window staying; a Shift-press that moves less than a drag places a cursor; a plain drag that can't pan says what Shift does", async ({ page }) => {
  const view = await open(page, "src=fixtures/identify-swd.tickwave&window=377000000%20377150000");
  const selection = () => view.evaluate((v) => (v as unknown as { selection: { start: number; end: number } | null }).selection);
  const cursors = () => cursorsOf(view);
  const box = (await view.locator(".plot").boundingBox())!;
  const tickAt = (x: number) => view.evaluate((v, x) => (v as unknown as { tickAt(x: number): number }).tickAt(x), x);
  const y = box.y + (await rowMiddle(view, "SWCLK"));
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
  await expect(entry(view, "marks")).toHaveText("A to B");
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
  // The whole capture, which a plain drag can't pan: it says what Shift does.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 1e12));
  await settled(view);
  const whole = await win(view);
  await page.mouse.move(x0, y);
  await page.mouse.down();
  await page.mouse.move(x1, y, { steps: 6 });
  await page.mouse.up();
  expect(await win(view)).toEqual(whole);
  await expect(view.locator(".hint")).toHaveText("Shift-drag to set A and B");
  expect(await view.locator(".plot").getAttribute("aria-label")).toContain("Shift-drag on the plot");
});

test("the ⋯ menu opens from its button by the arrows, moves by them, takes an item with Enter, and Escape closes it, giving the focus back to its button; each item names its key", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await picked(view);
  const focused = () => view.evaluate((v) => {
    const a = v.shadowRoot!.activeElement as HTMLElement | null;
    return a?.getAttribute("role") === "menuitem" ? a.querySelector(".label")!.textContent : (a?.getAttribute("part") ?? null);
  });
  for (const [place, first, last, name] of [
    ["toolbar", "Zoom in", "Add decoder…", "More for the view"],
  ] as const) {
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
  expect(await menuItems(view, "toolbar").evaluateAll((es) => es.map((e) => e.getAttribute("aria-keyshortcuts")))).toEqual(["ArrowUp", "ArrowDown", null, null, null]);
  expect(await menuItems(view, "toolbar").locator(".keys").allTextContents()).toEqual(["↑", "↓"]);
  const before = await win(view);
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

test.describe("at 390, every menu", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("opens inside the view, toward the side with room", async ({ page }) => {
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
    await risen(view);
    await itemMenu(view);
    await inside('[part~="context-menu"]');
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
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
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

test("on a view with no annotations, the stepper comes with a selection and holds its width as the selected item's kind changes", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=fixtures/identify-swd.tickwave&window=${READ.start}%20${READ.end}`);
  const swd = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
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
  // A kind of a shorter name, from the decoder's list: the stepper as wide as it was.
  await openList(view, "wire");
  await inHead(view, "kinds").selectOption({ label: "ack" });
  await rows(view).first().click();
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
  const view = await open(page, `src=${RECORD}&window=377000000%20379000000`);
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
  await expect(details(view)).toContainText("end not yet known");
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
  await expect(details(view)).not.toContainText("end not yet known");
  expect(await seen(page, "items")).toEqual([pending, closed]);
});

/** The pending selection `openPending` opens, the window moved so the decode answers again, and
 * the selection's next reply held while `answer` runs in the page, then let go. Then the plot's
 * frames drawn since, the shelf's nodes changed since, and whether `selectedItem` is the object it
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
    new MutationObserver((m) => w.changed.push(...m.map((r) => r.target))).observe(v.shadowRoot!.querySelector(".card:not(.kept)")!, { subtree: true, childList: true, characterData: true, attributes: true });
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
  expect(after).toEqual({ draws: 0, changed: ["prose"], sameItem: false });
  await expect(details(view).locator(".status")).toHaveText("end not yet known, still decoding");
  expect(await seen(page, "items")).toEqual([pending]);
});

test("a gap leaves a pending selection without an end, another event or more reads", async ({ page }) => {
  const { view, pending } = await openPending(page);
  await page.evaluate(() => document.body.setAttribute("data-cut", ""));
  for (const by of [100, 200]) {
    await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), { ...READ, end: READ.end + by });
    await settled(view);
    await expect(details(view).locator(".status")).toHaveText("end not recorded (gap)");
    await expect(page.locator("body")).toHaveAttribute("data-polls", "1");
    expect(await item(view)).toEqual(pending);
    expect(await seen(page, "items")).toEqual([pending]);
  }
});
