// A view's `recipe` taking analyses added and left out as well as settings, and the selection
// kept, or let go, and read again across a change; and the window it shows decoded at once after a
// change, provisional until the pass behind it reaches it, its items and its paint on the wire pale
// and dashed (A5). On e2e/pages/view.html and the decode worker's harness page; the fixtures
// scripts/generate.ts writes with the CLI.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import type { Hold } from "./decode-harness.ts";
import type { DecodePush, LaneAnswer } from "../src/decode/protocol.ts";

const VIEW = "/e2e/pages/view.html";
/** The SWD capture with its sidecar's table, and a record of it. */
const RECORD = "fixtures/decoding.record.tickwave";
/** 48 ms of synthetic SWD with a record the CLI wrote, which holds no checkpoint: its overview's
 * buckets far wider than a window zoomed in. */
const LONG = "fixtures/swd-long-aliases.record.tickwave";
/** Its last 60 µs. */
const END = { start: 47_981_626, end: 48_041_626 };
const READ = { start: 377_000_000, end: 377_150_000 };
/** The capture's first read, as SWD's transfer and as ADIv5's access, which reads that transfer. */
const [TRANSFER, READ_LABEL] = ["wire/transfer/377095057", "Read DP 0x00: OK, 0x6BA02477"];
const [ACCESS, ACCESS_LABEL] = ["adi/dp-read/377095057", "DP read DPIDR 0x6BA02477"];

test.skip(![RECORD, LONG].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

const ADI = '\n[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
const withTurnaround = (text: string, n: number) => text.replace("[decode.settings]", `[decode.settings]\nturnaround = ${n}`);

async function open(page: Page, query: string): Promise<Locator> {
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
  await settled(view);
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const recipe = (view: Locator) => view.evaluate((v) => (v as unknown as { recipe: string }).recipe);
const setRecipe = (view: Locator, text: string) => view.evaluate((v, t) => void ((v as unknown as { recipe: string }).recipe = t), text);
const decoders = (view: Locator) => view.evaluate((v) => (v as unknown as { decoders: { id: string; from: string }[] }).decoders.map((d) => [d.id, d.from]));
const selected = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? null);
const select = (view: Locator, citation: string) => view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
const height = (view: Locator) => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect().height);

test("recipe adds an analysis and leaves it out again, the tracks laid out for them; a refused one leaves the view as it was", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await page.evaluate(() => {
    const w = window as unknown as { recipes: number };
    w.recipes = 0;
    document.addEventListener("tickwave-recipe", () => w.recipes++);
  });
  const text = await recipe(view);
  const before = await height(view);
  // The record gives SWD's chain whole, not with ADIv5 on it: the chain decodes for it.
  await setRecipe(view, text + ADI);
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adi", "pass"],
  ]);
  await settled(view);
  expect(await height(view)).toBeGreaterThan(before);
  await setRecipe(view, text);
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  await settled(view);
  expect(await height(view)).toBe(before);
  // A decoder this tickwave hasn't: refused in the session's words, nothing changed.
  await setRecipe(view, text + ADI.replace('"adiv5"', '"nope"'));
  await expect(view.locator('[part="notice"]')).toContainText("adi: no decoder nope of major version 1");
  expect(await decoders(view)).toEqual([["wire", "record"]]);
  expect(await height(view)).toBe(before);
  expect(await page.evaluate(() => (window as unknown as { recipes: number }).recipes)).toBe(0);
});

test("settled() waits for the tracks of a recipe set on an open view, however long the decoder takes to start", async ({ page }) => {
  await page.route("**/tickwave-decode.wasm", async (route) => {
    await new Promise((r) => setTimeout(r, 1000));
    await route.continue();
  });
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  const tracks = view.locator(".track-name");
  expect(await tracks.count()).toBe(0);
  await setRecipe(view, '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n');
  await settled(view);
  expect(await tracks.count()).toBe(1);
});

test("a recipe that changes the tracks keeps the selection where its analysis stays bound, and the panel open: an analysis added; and lets the selection go with its analysis left out", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await page.evaluate(() => {
    const w = window as unknown as { items: unknown[] };
    w.items = [];
    document.querySelector("#v")!.addEventListener("tickwave-item", (e) => w.items.push((e as CustomEvent).detail));
  });
  const told = () => page.evaluate(() => (window as unknown as { items: ({ citation: string } | null)[] }).items.map((i) => i?.citation ?? null));
  const panel = view.locator(".panel");
  const text = await recipe(view);
  // The capture's first read selected, then ADIv5 added.
  await select(view, TRANSFER);
  await expect.poll(() => selected(view)).toBe(TRANSFER);
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  await setRecipe(view, text + ADI);
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adi", "pass"],
  ]);
  await settled(view);
  expect(await selected(view)).toBe(TRANSFER);
  await expect(panel).toBeVisible();
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  // ADIv5's access of that read selected, then ADIv5 left out.
  await select(view, ACCESS);
  await expect.poll(() => selected(view)).toBe(ACCESS);
  await expect(panel.locator(".heading")).toHaveText(ACCESS_LABEL);
  await setRecipe(view, text);
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  await settled(view);
  expect(await selected(view)).toBeNull();
  await expect(panel).toBeVisible();
  await expect(panel.locator(".heading")).toHaveCount(0);
  expect(await told()).toEqual([TRANSFER, ACCESS, null]);
});

// identify-swd's first AP read is of AP 4's register 0x00, its class unknown until ADIv5's idr
// setting gives AP 4's IDR, that of a MEM-AP, which names the register CSW.
const AP_READ = "adi/ap-read/378858521";
const IDR = 'settings = { idr = [-1, -1, -1, -1, 0x24770011] }\n';

test("a selection kept across a decoder change is read again once the change has decoded the window: a reader added, a setting that changes its fields, and none where a change leaves no such item", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const panel = view.locator(".panel");
  const text = await recipe(view);
  // The first read, which no analysis reads yet; then ADIv5, whose access reads it.
  await select(view, TRANSFER);
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  await expect(panel).not.toContainText(ACCESS_LABEL);
  await setRecipe(view, text + ADI);
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await expect(panel).toContainText(ACCESS_LABEL);
  expect(await selected(view)).toBe(TRANSFER);
  // An access of AP 4, and the setting that gives its class.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(378_840_000, 378_900_000));
  await settled(view);
  await select(view, AP_READ);
  await expect(panel.locator(".heading")).toHaveText("AP read 0x00 0x00080027");
  await setRecipe(view, text + ADI + IDR);
  await expect(panel.locator(".heading")).toHaveText("AP read CSW 0x00080027");
  await expect(panel).toContainText("MEM-AP");
  expect(await selected(view)).toBe(AP_READ);
  // SWD bound afresh on its channels the other way round: it decodes no such access. The
  // selection goes, and the panel says why.
  const swapped = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWDIO", SWDIO = "SWCLK" }\n';
  await setRecipe(view, swapped + ADI + IDR);
  await expect.poll(() => selected(view)).toBeNull();
  await expect(panel.locator(".note")).toHaveText("The change leaves no such item here.");
});

test.describe("about 257 px wide", () => {
  test.use({ viewport: { width: 390, height: 900 } });

  test("once ADIv5 joins SWD's chain, whose record then gives its overview alone, the window still decodes and the selection is read again", async ({ page }) => {
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
    const panel = view.locator(".panel");
    const text = await recipe(view);
    await select(view, TRANSFER);
    await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
    await setRecipe(view, text + ADI);
    await expect.poll(() => decoders(view)).toHaveLength(2);
    await expect(panel.locator(".links button.link.whole")).toHaveCount(1);
    expect(await selected(view)).toBe(TRANSFER);
    await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  });
});

test("after a change the worker answers the window at once, provisional with its items, then exact", async ({ page }) => {
  await page.goto("/e2e/pages/decode.html");
  await page.waitForFunction(() => (window as unknown as { ready?: boolean }).ready === true);
  const answers = await page.evaluate(
    async ([src, end]) => {
      const h = (window as unknown as { tickwaveDecode: Hold }).tickwaveDecode;
      const tables = [{ id: "wire", decoder: "swd", version: 1, label: null, inputs: { SWCLK: "SWCLK", SWDIO: "SWDIO" }, settings: {} }];
      await h.bind("a", src, tables, []);
      const d = h.get("a");
      const before = await d.window({ ...end, width: 970 });
      const at = h.pushes.length;
      await d.setRecipe('[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\nsettings = { turnaround = 2 }\n');
      // Until the pass has finished, and a little after.
      for (let n = 0; n < 200; n++) {
        await new Promise((r) => setTimeout(r, 25));
        const progress = h.pushes.slice(at).filter((p) => p.push === "progress").at(-1) as Extract<DecodePush, { push: "progress" }> | undefined;
        if (progress?.progress[0].finished != null) break;
      }
      await new Promise((r) => setTimeout(r, 200));
      const seen = h.pushes.slice(at).filter((p): p is Extract<DecodePush, { push: "window" }> => p.push === "window");
      const sum = (l: LaneAnswer) => ({ provisional: l.provisional, skipped: l.skipped, items: l.items?.length ?? 0 });
      return { before: sum(before[0]), seen: seen.map((p) => sum(p.lanes[0])) };
    },
    [`/${LONG}`, END] as const,
  );
  expect(answers.before).toEqual({ provisional: false, skipped: false, items: expect.any(Number) });
  // The first answer after the change: decoded ahead of the pass, not skipped. The last is exact,
  // so there are two at least.
  expect(answers.seen[0], JSON.stringify(answers.seen)).toEqual({ provisional: true, skipped: false, items: expect.any(Number) });
  expect(answers.seen[0].items).toBeGreaterThan(0);
  expect(answers.seen.at(-1)).toEqual({ provisional: false, skipped: false, items: expect.any(Number) });
});

test("a view draws the window a change decodes ahead of the pass pale and dashed, its paint on SWDIO pale and dashed too, then exact", async ({ page }) => {
  const style = encodeURIComponent("--tickwave-role-probe: rgb(0, 0, 230); --tickwave-role-target: rgb(230, 0, 0)");
  const view = await open(page, `src=${LONG}&window=${END.start}%20${END.end}&style=${style}`);
  // Each frame from here: in the transfers row, pixels drawn whole and drawn pale; on SWDIO, the
  // roles' colours drawn whole and drawn pale, and the runs along x of the columns holding each.
  await view.evaluate((v) => {
    const w = window as unknown as { frames: number[][]; sampling: boolean };
    [w.frames, w.sampling] = [[], true];
    const c = v.shadowRoot!.querySelector("canvas")!;
    const ctx = c.getContext("2d")!;
    const s = c.width / c.getBoundingClientRect().width;
    const handle = v.shadowRoot!.querySelectorAll<HTMLElement>('[part="row-handle"]')[1];
    const runs = (columns: boolean[]) => columns.filter((on, x) => on && !columns[x - 1]).length;
    const counts = (top: number, height: number, colours: boolean) => {
      const x0 = Math.round(120 * s);
      const width = c.width - x0;
      const d = ctx.getImageData(x0, Math.round(top * s), width, Math.round(height * s)).data;
      let [whole, pale] = [0, 0];
      const [wholeAt, paleAt] = [new Array<boolean>(width).fill(false), new Array<boolean>(width).fill(false)];
      for (let i = 0; i < d.length; i += 4) {
        const role = d[i] > 190 || d[i + 2] > 190;
        if (colours && !role) continue;
        const x = (i / 4) % width;
        if (d[i + 3] > 200) [whole, wholeAt[x]] = [whole + 1, true];
        else if (d[i + 3] > 40 && d[i + 3] < 130) [pale, paleAt[x]] = [pale + 1, true];
      }
      return colours ? [whole, pale, runs(wholeAt), runs(paleAt)] : [whole, pale];
    };
    const sample = () => {
      const h = c.getBoundingClientRect().height;
      // The track's first row, its transfers, sits above its four others and the axis.
      w.frames.push([...counts(h - 26 - 124 + 4, 24, false), ...counts(handle.offsetTop - 28, 28, true)]);
      if (w.sampling) requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
  });
  await setRecipe(view, withTurnaround(await recipe(view), 2));
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { from: string }[] }).decoders[0].from)).toBe("pass");
  // The worker's words, on hover, end with how far the pass has come.
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLElement>('[part="record-line"]')!.title), { timeout: 20_000 }).toMatch(/decoded$/);
  await settled(view);
  await page.waitForTimeout(200);
  const frames = await page.evaluate(() => {
    const w = window as unknown as { frames: number[][]; sampling: boolean };
    w.sampling = false;
    return w.frames;
  });
  // Exact from the record at first, then a frame of the window decoded ahead of the pass: its items
  // pale, none whole, and SWDIO's paint pale and dashed; then exact again once the pass has passed
  // it.
  expect(frames[0][0]).toBeGreaterThan(0);
  const provisional = frames.findIndex(([whole, pale, paintWhole, paintPale]) => whole === 0 && pale > 0 && paintWhole === 0 && paintPale > 0);
  expect(provisional, JSON.stringify(frames.slice(0, 40))).toBeGreaterThan(0);
  const last = frames.at(-1)!;
  expect([last[0] > 0, last[2] > 0], JSON.stringify(last)).toEqual([true, true]);
  // SWDIO's pale paint is dashed: the stretches that draw as one run of columns each once exact
  // are cut into several runs with gaps between them.
  expect(frames[provisional][5], JSON.stringify([frames[provisional], last])).toBeGreaterThan(2 * last[4]);
});

test("settled waits for the same window decoded with the new settings", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { hold: boolean; release?: () => void };
    window.Worker = class extends Worker {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        this.addEventListener("message", (e) => {
          if (!w.hold || e.data.push !== "window") return;
          e.stopImmediatePropagation();
          w.release = () => {
            w.hold = false;
            this.dispatchEvent(new MessageEvent("message", { data: e.data }));
          };
        });
      }
    };
  });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const text = withTurnaround(await recipe(view), 2);
  await view.evaluate((v, text) => {
    const w = window as unknown as { hold: boolean; done: boolean };
    const el = v as unknown as { recipe: string; settled(): Promise<void> };
    w.hold = true;
    el.recipe = text;
    void el.settled().then(() => (w.done = true));
  }, text);
  await page.waitForFunction(() => "release" in window);
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  expect(await page.evaluate(() => "done" in window)).toBe(false);
  await page.evaluate(() => (window as unknown as { release(): void }).release());
  await page.waitForFunction(() => "done" in window);
});
