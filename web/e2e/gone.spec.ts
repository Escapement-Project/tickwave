// A view or an inset taken off the page. What it had the decode worker keep goes once it has been
// away for the 10 s that a recording nothing shows stays open; one moved within the page keeps it;
// and one that comes back after that shows what it showed. On e2e/pages/view.html and inset.html.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { hold, holdable, letGo, waiting } from "./held-decode.ts";
import { details, find, rows, says } from "./shelf.ts";

/** The SWD capture with its sidecar's table, and a record of it. */
const RECORD = "fixtures/decoding.record.tickwave";
/** swd-long with its persistence tables. */
const BUNDLE = "fixtures/persistence.bundle.tickwave";

test.skip(![RECORD, BUNDLE].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

const READ = "window=377000000%20377150000";
const ADI = '\n[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
/** identify-swd's sidecar, with two decoders of its wires: each card has what the other one found. */
const DECODED = readFileSync("fixtures/identify-swd.annotations.toml", "utf8").replace('annotations/1"', 'annotations/1.1"')
  .replace("\n\n", ["", ...["wire", "again"].map((id) => `[[decode]]\nid = "${id}"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }`), ""].join("\n\n"));
/** The capture's first read, as the ADIv5 access a reader's decoder gives. */
const ACCESS = "adi/dp-read/377095057";
/** Past the 10 s, and what a busy machine adds. */
const GONE = { timeout: 30_000 };

type Element = HTMLElement & {
  settled(): Promise<void>;
  show(id: string, span: { start: number; end: number }): Promise<void>;
  recipe: string;
  selectedItem: { citation: string } | string | null;
  readonly decoders: { id: string }[];
};

/** Notes each request the page sends its decode worker for a decode or a fold, by its op, the
 * key it names, in order. */
async function noted(page: Page): Promise<(op: string) => Promise<string[]>> {
  await page.addInitScript(() => {
    const sent: { op: string; key: string }[] = ((window as unknown as { sent: unknown[] }).sent = []) as never;
    const post = Worker.prototype.postMessage as (this: Worker, ...a: unknown[]) => void;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string; key?: string }, ...rest: unknown[]) {
      if (m.op && /^(decoding|persisting)-/.test(m.key ?? "")) sent.push({ op: m.op, key: m.key! });
      post.call(this, m, ...rest);
    };
  });
  return (op) => page.evaluate((op) => (window as unknown as { sent: { op: string; key: string }[] }).sent.filter((s) => s.op === op).map((s) => s.key), op);
}

async function open(page: Page, at: string, id: string): Promise<Locator> {
  await page.goto(`/e2e/pages/${at}`);
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
  const e = page.locator(id);
  await settled(e);
  return e;
}

const settled = (e: Locator) => e.evaluate((v) => (v as Element).settled());

/** Takes the element off the page, kept as a page of tabs keeps it; and puts it back. */
const takeOff = (e: Locator) => e.evaluate((v) => {
  (window as unknown as { kept: { e: Node; at: Node } }).kept = { e: v, at: v.parentNode! };
  v.remove();
});
const putBack = (page: Page) => page.evaluate(() => {
  const { e, at } = (window as unknown as { kept: { e: Node; at: Node } }).kept;
  at.appendChild(e);
});

/** The plot's canvas at `selector`, as a hash of its pixels. */
const drawn = (e: Locator, selector: string) => e.evaluate((v, selector) => {
  const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(selector)!;
  const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
  let h = 0;
  for (let i = 0; i < data.length; i++) h = (Math.imul(h, 31) + data[i]) | 0;
  return h;
}, selector);

test("a view taken off the page lets its decode go after 10 s; one moved within the page keeps its own", async ({ page }) => {
  const sent = await noted(page);
  const view = await open(page, `view.html?open&src=${RECORD}&${READ}`, "#v");
  await page.evaluate(() => {
    const two = document.querySelector("#v")!.cloneNode() as HTMLElement;
    two.id = "two";
    document.querySelector("#here")!.append(two);
  });
  await settled(page.locator("#two"));
  const [first, second] = await sent("bind");
  // Moved before the other is taken off, so its 10 s would end first.
  await page.evaluate(() => {
    document.querySelector("#here")!.prepend(document.querySelector("#two")!);
    document.querySelector("#v")!.remove();
  });
  await expect(view).toHaveCount(0);
  await expect.poll(() => sent("close"), GONE).toEqual([first]);
  expect(await sent("bind")).toEqual([first, second]);
});

test("a view back on the page once its decode has gone shows what it showed: the reader's decoder, its item selected, and the find open with what it found", async ({ page }) => {
  const sent = await noted(page);
  const view = await open(page, `view.html?open&editor&src=${RECORD}&${READ}`, "#v");
  await view.evaluate((v, adi) => void ((v as Element).recipe += adi), ADI);
  await expect.poll(() => view.evaluate((v) => (v as Element).decoders.length)).toBe(2);
  await view.evaluate((v, c) => void ((v as Element).selectedItem = c), ACCESS);
  const selected = () => view.evaluate((v) => ((v as Element).selectedItem as { citation: string } | null)?.citation ?? null);
  await expect.poll(selected).toBe(ACCESS);
  await find(view, "dpidr");
  await expect.poll(() => says(view)).toMatch(/\d/);
  await settled(view);
  const listed = () => rows(view).allTextContents();
  await expect.poll(async () => (await listed()).length).toBeGreaterThan(0);
  const shows = async () => ({
    recipe: await view.evaluate((v) => (v as Element).recipe),
    tracks: await view.locator(".track-name > button.name").evaluateAll((names) => names.map((n) => n.ariaLabel)),
    drawn: await drawn(view, ".drawing"),
    selected: await selected(),
    says: await says(view),
    listed: await listed(),
  });
  const before = await shows();
  await page.evaluate(() => document.addEventListener("tickwave-recipe", () => void ((window as unknown as { recipes: number }).recipes = 1)));
  await takeOff(view);
  await expect.poll(() => sent("close"), GONE).toHaveLength(1);
  // The page can still ask what the view held.
  expect(await page.evaluate(() => {
    const v = (window as unknown as { kept: { e: Element } }).kept.e;
    return [v.recipe, (v.selectedItem as { citation: string }).citation];
  })).toEqual([before.recipe, ACCESS]);
  await putBack(page);
  await expect.poll(() => sent("bind"), GONE).toHaveLength(2);
  await settled(view);
  await expect.poll(shows).toEqual(before);
  expect(await page.evaluate(() => (window as unknown as { recipes?: number }).recipes)).toBeUndefined();
});

for (const [what, heading, put] of [
  ["an item", "Read DP 0x0C: OK, 0x00080027", (v: Element) => void (v.selectedItem = "wire/transfer/379070586")],
  ["a note", "The target answers WAIT", (v: Element) => void v.show("first-wait", { start: 379_065_000, end: 379_068_500 })],
] as const)
  test(`a view that leaves while the card of ${what} waits for what lies around it settles once it's back, its new decode asked for that`, async ({ page }) => {
    const around = "window around";
    await page.clock.install();
    await holdable(page);
    await page.route("**/fixtures/own.annotations.toml", (r) => r.fulfill({ contentType: "text/plain", body: DECODED }));
    const view = await open(page, "view.html?open&editor&src=fixtures/identify-swd.tickwave&annotations=fixtures/own.annotations.toml&window=379070000%20379117000", "#v");
    await hold(page, around);
    await view.evaluate(put);
    await expect.poll(() => waiting(page, around)).toBe(1);
    await takeOff(view);
    await page.clock.fastForward(11_000);
    await letGo(page);
    await hold(page, around);
    await putBack(page);
    await expect.poll(() => waiting(page, around)).toBe(1);
    await letGo(page);
    await settled(view);
    await expect(details(view).locator(".heading")).toHaveText(heading);
  });

test("a view's persistence view lets its fold go with it, and folds again under the image it drew", async ({ page }) => {
  const sent = await noted(page);
  const view = await open(page, `view.html?open&src=${BUNDLE}&persistence=transfers`, "#v");
  // Zoomed in by the reader: what comes back is that window, not the table's own.
  await view.locator(".plot").focus();
  await page.keyboard.press("ArrowUp");
  await settled(view);
  const before = await drawn(view, ".persistence > canvas");
  const folds = await sent("persist");
  await takeOff(view);
  await expect.poll(() => sent("close"), GONE).toHaveLength(1);
  expect(await sent("persistStop")).toEqual(folds);
  await putBack(page);
  await expect.poll(async () => (await sent("persist")).length, GONE).toBe(folds.length + 1);
  await settled(view);
  expect(await drawn(view, ".persistence > canvas")).toBe(before);
});

test("an inset's persistence view lets its fold and its decode go with it, and is drawn again", async ({ page }) => {
  const sent = await noted(page);
  const inset = await open(page, `inset.html?src=${BUNDLE}&persistence=transfers`, "#i");
  await expect.poll(() => sent("persist"), GONE).toHaveLength(1);
  await settled(inset);
  const before = await drawn(inset, ".persistence > canvas");
  const folds = await sent("persist");
  await takeOff(inset);
  await expect.poll(() => sent("close"), GONE).toEqual(await sent("bind"));
  expect(await sent("persistStop")).toEqual(folds);
  await putBack(page);
  await expect.poll(() => sent("persist"), GONE).toHaveLength(2);
  await settled(inset);
  expect(await drawn(inset, ".persistence > canvas")).toBe(before);
});
