// The view's shaping, as the convert flow uses it: a channel moved by its grip or its keys, trimmed by
// the handles at its data's ends, and rows reordered; and the Open page's table that follows it. A
// shape goes by the channel's name; the Open page shapes a capture converted under its own names,
// so there SWDIO is digital_3_1, as the capture names it.
// identify-swd's SWDIO rises at 376,846,682 ns and falls at 376,851,176 (e2e/probe.spec.ts); its
// SWCLK falls at 376,719,436, rises at 376,720,063 and falls at 376,720,710.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { rowMiddle, unfold } from "./rows.ts";
import { about, entry, factsSay } from "./corner.ts";
import { openTimes, rowOrder } from "./menus.ts";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";
import { flag, openMeasure, row } from "./measures.ts";
import { details, noted, tool } from "./shelf.ts";

const VIEW = "/e2e/pages/view.html?open&shaping";
const REPO = new URL("../..", import.meta.url).pathname;
const DATA = join(REPO, "testdata");

function cli(args: string[]): Buffer {
  const dir = mkdtempSync(join(tmpdir(), "escapement-tickwave-cli-"));
  try {
    const out = join(dir, "out.tickwave");
    execFileSync(...tickwaveCommand("convert", ...args, "-o", out), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
    return readFileSync(out);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

type Shape = Record<string, { offset: number; keep: { from: number; to: number } | null }>;
const shape = (view: Locator) => view.evaluate((v) => (v as unknown as { shape: Shape }).shape);
const setShape = (view: Locator, s: Shape) => view.evaluate((v, s) => ((v as unknown as { shape: Shape }).shape = s), s);

async function ready(page: Page, query = ""): Promise<Locator> {
  await page.goto(VIEW + query);
  const view = page.locator("#v");
  await view.evaluate((v) => new Promise<void>((r) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? r() : v.addEventListener("tickwave-ready", () => r(), { once: true }))));
  return view;
}

/** Once `view` has its recording and has drawn it: a shape read before then is the empty one. */
const settled = (view: Locator) => view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());

async function show(view: Locator, start: number, end: number): Promise<void> {
  await view.evaluate((v, [s, e]) => (v as HTMLElement & { setWindow(s: number, e: number): void }).setWindow(s, e), [start, end]);
  await settled(view);
}

/** The viewport x of a tick, from the view's own tickAt. */
async function xOf(view: Locator, tick: number): Promise<number> {
  const box = (await view.locator(".plot").boundingBox())!;
  const [xa, xb] = [box.x + box.width * 0.3, box.x + box.width * 0.7];
  const [ta, tb] = await view.evaluate((v, xs) => xs.map((x) => (v as HTMLElement & { tickAt(x: number): number }).tickAt(x)), [xa, xb]);
  return xa + ((tick + 0.5 - ta) * (xb - xa)) / (tb - ta);
}

/** The pointer's reading over the row at `row` (0 the top) at tick `tick`. */
async function readingAt(page: Page, view: Locator, row: number, tick: number): Promise<string> {
  const grip = (await view.locator(".grip").nth(row).boundingBox())!;
  await page.mouse.move(await xOf(view, tick), grip.y + grip.height / 2);
  const reading = view.locator('[part="reading"]');
  await expect(reading).toBeVisible();
  return (await reading.innerText()).replace(/\s+/g, " ");
}

async function drag(page: Page, el: Locator, dx: number, dy = 0): Promise<void> {
  const b = (await el.boundingBox())!;
  const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 8 });
  await page.mouse.up();
}

test("names shows a channel under the page's name in the names column, the list A to B and its controls' names, without a new shape; every key, the shape's and the events', stays on the recorded name, and a shape set keeps the names", async ({ page }) => {
  // The names the frames draw in the names column, at its left past the grip, in the order drawn.
  await page.addInitScript(() => {
    const w = window as unknown as { drawn: string[]; shapes: number; selects: { edges: Record<string, number>; periods: { channel: string } }[] };
    [w.drawn, w.shapes, w.selects] = [[], 0, []];
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
      if (this.textAlign === "left") w.drawn.push(text);
      return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
    };
    document.addEventListener("DOMContentLoaded", () => {
      const v = document.querySelector("#v")!;
      v.addEventListener("tickwave-shape", () => w.shapes++);
      v.addEventListener("tickwave-select", (e) => w.selects.push((e as CustomEvent).detail));
    });
  });
  const view = await ready(page);
  await settled(view);
  const drawn = () => page.evaluate(() => (window as unknown as { drawn: string[] }).drawn);
  const names = (n: Record<string, string>) => view.evaluate((v, n) => void ((v as unknown as { names: Record<string, string> }).names = n), n);
  const read = () => view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names);
  await page.evaluate(() => ((window as unknown as { drawn: string[] }).drawn = []));
  // An empty name, or the recorded one, renames nothing.
  await names({ SWCLK: "the clock", SWDIO: "", nothing: "here" });
  await expect.poll(drawn).toContain("the clock");
  expect(await read()).toEqual({ SWCLK: "the clock", nothing: "here" });
  // A frame queued before the rename may still draw the recorded name; none after it does.
  const after = await drawn();
  expect(after.slice(after.indexOf("the clock"))).not.toContain("SWCLK");
  expect((await view.evaluate((v) => (v as unknown as { summary: { facts: string } }).summary)).facts).toContain("2 channels: the clock, SWDIO");
  // The list A to B, and the grip's and the handle's names.
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.45, box.y + 12);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.8, box.y + 12, { steps: 6 });
  await page.mouse.up();
  await openMeasure(view);
  await expect(row(view, "the clock")).toBeVisible();
  await expect(view.locator(".grip").first()).toHaveAttribute("aria-label", /^Move the clock,/);
  await expect(view.locator(".trim").nth(0)).toHaveAccessibleName("Start of what is kept of the clock");
  await expect(view.locator(".trim").nth(1)).toHaveAccessibleName("End of what is kept of the clock");
  await expect(view.locator('[part="row-handle"]').first()).toHaveAttribute("aria-label", "Height of the clock");
  // tickwave-select and the shape keep the recorded names; no shape fired.
  const selects = () => page.evaluate(() => (window as unknown as { selects: { edges: Record<string, number>; periods: { channel: string } }[] }).selects);
  await expect.poll(async () => (await selects()).length).toBeGreaterThan(0);
  const selected = (await selects()).at(-1)!;
  expect([Object.keys(selected.edges), selected.periods.channel]).toEqual([["SWCLK", "SWDIO"], "SWCLK"]);
  expect(Object.keys(await shape(view))).toEqual(["SWCLK", "SWDIO"]);
  expect(await page.evaluate(() => (window as unknown as { shapes: number }).shapes)).toBe(0);
  // A shape set leaves the names.
  await setShape(view, {});
  await settled(view);
  expect(await read()).toEqual({ SWCLK: "the clock", nothing: "here" });
  await page.evaluate(() => ((window as unknown as { drawn: string[] }).drawn = []));
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 1_000_000));
  await settled(view);
  expect(await drawn()).toContain("the clock");
  // Taken back: the recorded name.
  await names({});
  await expect.poll(drawn).toContain("SWCLK");
});

test("a grip moves its channel in time by the drag, in whole ticks, and its keys by a pixel's worth", async ({ page }) => {
  const view = await ready(page);
  await show(view, 376_840_000, 376_860_000);
  const event = view.evaluate((v) => new Promise((r) => v.addEventListener("tickwave-shape", (e) => r((e as CustomEvent).detail), { once: true })));
  const grip = view.locator(".grip").nth(1);
  const x = (await grip.boundingBox())!.x;
  const perPx = await view.evaluate((v, x) => {
    const t = v as HTMLElement & { tickAt(x: number): number };
    return t.tickAt(x + 101) - t.tickAt(x + 1);
  }, x + 200);
  // Alt: the drag's own ticks, with no snap to SWCLK's edges.
  await page.keyboard.down("Alt");
  await drag(page, grip, 100);
  await page.keyboard.up("Alt");
  const moved = (await shape(view)).SWDIO.offset;
  expect(Number.isInteger(moved)).toBe(true);
  expect(Math.abs(moved - perPx)).toBeLessThanOrEqual(Math.ceil(perPx / 100) + 1);
  const first = (await event) as { shape: Shape; change: string; channel: string };
  expect([first.change, first.channel, first.shape.SWDIO.keep]).toEqual(["move", "SWDIO", null]);
  await grip.focus();
  await page.keyboard.press("ArrowLeft");
  expect((await shape(view)).SWDIO.offset).toBe(moved - Math.max(1, Math.round(perPx / 100)));
  await page.keyboard.press("Shift+ArrowRight");
  expect((await shape(view)).SWDIO.offset).toBe(moved + 9 * Math.max(1, Math.round(perPx / 100)));
  await expect(grip).toHaveAttribute("aria-label", /^Move SWDIO, now .* later than recorded\./);
  // The other channel stays where it was.
  expect((await shape(view)).SWCLK.offset).toBe(0);
});

test("a moved channel reads where it is drawn, and a channel moved before the capture's start widens the view", async ({ page }) => {
  const view = await ready(page);
  await setShape(view, { SWDIO: { offset: 10_000, keep: null } });
  await show(view, 376_840_000, 376_870_000);
  // SWDIO falls at 376,845,415 and rises at 376,846,682 as recorded; moved, its 1.267 µs low pulse is
  // at 376,855,415, where it was high, and its 4.494 µs high pulse follows.
  expect(await readingAt(page, view, 1, 376_856_000)).toMatch(/^low 1\.267 µs/);
  expect(await readingAt(page, view, 1, 376_858_682)).toMatch(/^high 4\.494 µs/);
  // Moved 400 ms earlier, SWCLK's data starts before tick 0, and Fit shows it.
  await setShape(view, { SWCLK: { offset: -400_000_000, keep: null } });
  await view.getByRole("button", { name: "The whole capture" }).click();
  expect((await view.evaluate((v) => (v as unknown as { window: { start: number } }).window)).start).toBe(-400_000_000);
});

test("the trim handles keep part of a channel, snapping to its edges, and Home and End keep all of it again", async ({ page }) => {
  const view = await ready(page);
  await show(view, 376_715_000, 376_725_000);
  await setShape(view, { SWCLK: { offset: 0, keep: { from: 376_716_000, to: 376_724_000 } } });
  const [start, end] = [view.locator(".trim").nth(0), view.locator(".trim").nth(1)];
  await expect(start).toBeVisible();
  await expect(start).toHaveAttribute("aria-valuetext", "376.716000 ms");
  // Dragged to within a few pixels of SWCLK's fall at 376,719,436, the start snaps to it.
  const b = (await start.boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move((await xOf(view, 376_719_436)) + 2, b.y + b.height / 2, { steps: 8 });
  await page.mouse.up();
  expect((await shape(view)).SWCLK.keep).toEqual({ from: 376_719_436, to: 376_724_000 });
  await start.focus();
  await page.keyboard.press("Home");
  await end.focus();
  await page.keyboard.press("End");
  expect((await shape(view)).SWCLK.keep).toBeNull();
});

test("the first and last pixels of a row's data are the plot's: a click there places a cursor, a Shift-drag from there sets both, and neither trims", async ({ page }) => {
  const view = await ready(page);
  await settled(view);
  const [start, end] = [view.locator(".trim").nth(0), view.locator(".trim").nth(1)];
  // The whole recording shown, so both handles stand at the plot's ends.
  const s = (await start.boundingBox())!, e = (await end.boundingBox())!;
  const y = s.y + s.height / 2;
  const [first, last] = [s.x + s.width + 1, e.x - 1];
  const marks = () => view.evaluate((v) => { const { a, b } = (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors; return [a !== null, b !== null]; });
  await page.mouse.click(first, y);
  await page.mouse.click(last, y);
  expect(await marks()).toEqual([true, true]);
  await page.keyboard.press("Escape");
  expect(await marks()).toEqual([false, false]);
  await page.keyboard.down("Shift");
  await page.mouse.move(last, y);
  await page.mouse.down();
  await page.mouse.move(last - 200, y, { steps: 8 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  expect(await marks()).toEqual([true, true]);
  expect((await shape(view)).SWCLK.keep).toBeNull();
});

test("a trim handle held or with the focus says beside it what its channel keeps, clear of that, and nothing once it's let go", async ({ page }) => {
  const view = await ready(page);
  await show(view, 376_715_000, 376_725_000);
  await setShape(view, { SWCLK: { offset: 0, keep: { from: 376_719_000, to: 376_721_000 } } });
  const says = view.locator(".align-says");
  await expect(view.locator(".trim").nth(0)).toBeVisible();
  await expect(says).toHaveCount(0);
  // Each end's stands on its own side of what is kept.
  for (const [i, side] of [[0, "before"], [1, "after"]] as const) {
    const handle = view.locator(".trim").nth(i);
    const b = (await handle.boundingBox())!;
    const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await expect(says).toHaveText(/^376\.719000\sms to 376\.721000\sms$/);
    await page.mouse.move(x - 40, y, { steps: 4 });
    const { from, to } = (await shape(view)).SWCLK.keep!;
    const ms = (t: number) => `${(t / 1e6).toFixed(6)}\u00a0ms`;
    await expect(says).toHaveText(`${ms(from)} to ${ms(to)}`);
    const [label, at] = [(await says.boundingBox())!, (await handle.boundingBox())!];
    if (side === "before") expect(label.x + label.width).toBeLessThanOrEqual(at.x);
    else expect(label.x).toBeGreaterThanOrEqual(at.x + at.width);
    await page.keyboard.press("Escape");
    await page.mouse.up();
    // By key: the focus alone has it say so, and leaving takes it away.
    await handle.focus();
    await expect(says).toHaveText(/^376\.719000\sms to 376\.721000\sms$/);
    await view.locator(".plot").focus();
    await expect(says).toHaveCount(0);
  }
});

test("under a finger, the bar at the plot's right end stays on the page, its line on the data's end, and trims", async ({ browser }) => {
  const context = await browser.newContext({ hasTouch: true, viewport: { width: 390, height: 844 } });
  const page = await context.newPage();
  const view = await ready(page);
  await page.addStyleTag({ content: "body { margin: 0; }" });
  await settled(view);
  test.skip(!(await page.evaluate(() => matchMedia("(pointer: coarse)").matches)), "a browser that tells no finger");
  const end = view.locator(".trim.end").first();
  const at = () =>
    end.evaluate((e) => {
      const b = e.getBoundingClientRect();
      return { left: b.left, right: b.right, line: b.left + parseFloat(getComputedStyle(e, "::after").left) };
    });
  const bar = await at();
  expect(bar.right - bar.left).toBe(24);
  expect(bar.right).toBeLessThanOrEqual(390);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
  const length = 523_583_100;
  expect(Math.abs(bar.line - (await xOf(view, length)))).toBeLessThan(1);
  const box = (await end.boundingBox())!;
  await page.mouse.move(box.x + 12, box.y + 10);
  await page.mouse.down();
  await page.mouse.move(box.x - 60, box.y + 10, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => Object.values(await shape(view))[0]?.keep?.to ?? length).toBeLessThan(length);
  // Away from the plot's end it lies outside what its channel keeps, as it does under a mouse.
  const inside = await at();
  expect(inside.line).toBe(inside.left);
  await context.close();
});

test("Escape takes back the trim just made, by a drag let go of or still held or a run of keys, and a trim before it stays; once a cursor is placed it clears the marks instead", async ({ page }) => {
  const view = await ready(page);
  await show(view, 376_715_000, 376_725_000);
  const before = { from: 376_716_000, to: 376_724_000 };
  await setShape(view, { SWCLK: { offset: 0, keep: before } });
  const start = view.locator(".trim").nth(0);
  const keep = async () => (await shape(view)).SWCLK.keep;
  // A drag, and Escape on the plot.
  await drag(page, start, 150);
  expect((await keep())!.from).toBeGreaterThan(before.from);
  await view.locator(".plot").focus();
  await page.keyboard.press("Escape");
  expect(await keep()).toEqual(before);
  // A run of keys, and Escape on the handle.
  await start.focus();
  for (const key of ["ArrowRight", "ArrowRight", "ArrowRight"]) await page.keyboard.press(key);
  expect((await keep())!.from).toBeGreaterThan(before.from);
  await page.keyboard.press("Escape");
  expect(await keep()).toEqual(before);
  // Escape with the drag held: the moves after it do nothing.
  const b = (await start.boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + 100, b.y + b.height / 2, { steps: 4 });
  expect((await keep())!.from).toBeGreaterThan(before.from);
  await page.keyboard.press("Escape");
  await page.mouse.move(b.x + 200, b.y + b.height / 2, { steps: 4 });
  await page.mouse.up();
  expect(await keep()).toEqual(before);
  // A cursor placed after a trim: Escape is the cursor's, and the trim stays.
  await drag(page, start, 150);
  await page.mouse.click(b.x + 400, b.y + b.height / 2);
  await expect(flag(view, "a")).toBeVisible();
  await expect(view.locator('[part~="foot"]')).not.toContainText(/Trim|A to B|At A/);
  await page.keyboard.press("Escape");
  expect((await keep())!.from).toBeGreaterThan(before.from);
  await expect(flag(view, "a")).toBeHidden();
});

test("a grip dragged slowly over seven rows takes its row to the last place, and the Tab order follows", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  const view = page.locator("#stage tickwave-view");
  await settled(view);
  const names = () => view.evaluate((v) => [...v.shadowRoot!.querySelectorAll(".grip")].map((g) => /D\d/.exec(g.getAttribute("aria-label")!)![0]));
  expect(await names()).toEqual(["D0", "D1", "D2", "D3", "D4", "D5", "D6", "D7"]);
  // Every row on screen: Firefox sends no moves from past the window's edge.
  await view.locator(".grip").nth(4).evaluate((g) => g.scrollIntoView({ block: "center" }));
  const [first, last] = [(await view.locator(".grip").first().boundingBox())!, (await view.locator(".grip").last().boundingBox())!];
  const x = first.x + first.width / 2;
  await page.mouse.move(x, first.y + first.height / 2);
  await page.mouse.down();
  for (let k = 1; k <= 40; k++) {
    await page.mouse.move(x, first.y + first.height / 2 + ((last.y - first.y) * k) / 40);
    await page.waitForTimeout(8);
  }
  await page.mouse.up();
  await expect.poll(names).toEqual(["D1", "D2", "D3", "D4", "D5", "D6", "D7", "D0"]);
  expect((await shape(view))["libsigrok.D0"].offset).toBe(0);
});

test("a shape's kept span is held to whole ticks, inside its channel and a tick long at least, and one that keeps all of it is none", async ({ page }) => {
  const view = await ready(page);
  await settled(view);
  const keep = async (from: number, to: number) => {
    await setShape(view, { SWDIO: { offset: 0, keep: { from, to } } });
    return (await shape(view)).SWDIO.keep;
  };
  expect(await keep(-1e12, 1e15)).toBeNull();
  // From inside SWDIO's data to past its end: kept to its end.
  const end = (await keep(376_800_000, 1e15))!.to;
  expect(end).toBeLessThan(1e15);
  expect(await keep(376_800_000, 376_800_000)).toEqual({ from: 376_800_000, to: 376_800_001 });
  // Starting past its end: its last tick.
  expect(await keep(1e15, 1e15 + 5)).toEqual({ from: end - 1, to: end });
  expect(await keep(376_800_000.6, 376_850_000.3)).toEqual({ from: 376_800_001, to: 376_850_000 });
});

/** The view's tick at viewport x `x`. */
const tickAt = (view: Locator, x: number) => view.evaluate((v, x) => (v as HTMLElement & { tickAt(x: number): number }).tickAt(x), x);

test("a trim handle dropped away from any edge keeps the whole tick nearest the pointer", async ({ page }) => {
  const view = await ready(page);
  // A hundred ticks across the plot, so a pixel is a part of a tick.
  await show(view, 376_716_000, 376_716_100);
  await setShape(view, { SWCLK: { offset: 0, keep: { from: 376_716_010, to: 376_724_000 } } });
  const start = view.locator(".trim").nth(0);
  await expect(start).toBeVisible();
  const plot = (await view.locator(".plot").boundingBox())!;
  let x = Math.round(plot.x + plot.width / 2);
  expect((await tickAt(view, x + 1)) - (await tickAt(view, x))).toBeLessThan(0.5);
  // A whole pixel whose tick lies well past a half, where rounding and cutting down part ways.
  const past = async (x: number) => {
    const f = (await tickAt(view, x)) % 1;
    return f >= 0.6 && f < 0.9;
  };
  for (let i = 0; i < 40 && !(await past(x)); i++) x++;
  expect(await past(x)).toBe(true);
  const at = await tickAt(view, x);
  const b = (await start.boundingBox())!;
  const y = Math.round(b.y + b.height / 2);
  await page.mouse.move(Math.round(b.x + b.width / 2), y);
  await page.mouse.down();
  await page.mouse.move(x, y, { steps: 8 });
  await page.mouse.up();
  expect((await shape(view)).SWCLK.keep).toEqual({ from: Math.round(at), to: 376_724_000 });
});

test("a grip's drag snaps an edge it brings onto the view's last whole tick", async ({ page }) => {
  const view = await ready(page);
  // SWDIO rises at 376,846,682 and SWCLK at 376,846,704. The drag brings SWDIO's rise a few ticks
  // short of SWCLK's, onto the last whole tick of a view that ends half a tick on and starts
  // after SWDIO's fall, moved, so the rise is the one edge of SWDIO the view shows.
  const width = 1200.5;
  await show(view, 376_846_700.5 - width, 376_846_700.5);
  const plot = (await view.locator(".plot").boundingBox())!;
  const x0 = Math.round(plot.x + plot.width / 2);
  const perPx = ((await tickAt(view, x0 + 100)) - (await tickAt(view, x0))) / 100;
  const reach = 6 * perPx;
  let dx = 1;
  while (dx < 200 && !(Math.round(dx * perPx) >= 22 - Math.floor(reach) && Math.round(dx * perPx) < 22)) dx++;
  const by = Math.round(dx * perPx);
  expect(22 - by).toBeGreaterThan(0);
  expect(22 - by).toBeLessThanOrEqual(reach);
  const end = 376_846_682 + by + 0.5;
  await show(view, end - width, end);
  expect((await view.evaluate((v) => (v as unknown as { window: { end: number } }).window)).end).toBe(end);
  const grip = view.locator(".grip").nth(1);
  const b = (await grip.boundingBox())!;
  const [gx, gy] = [Math.round(b.x + b.width / 2), Math.round(b.y + b.height / 2)];
  const dragBy = async (alt: boolean) => {
    if (alt) await page.keyboard.down("Alt");
    await page.mouse.move(gx, gy);
    await page.mouse.down();
    await page.mouse.move(gx + dx, gy, { steps: 8 });
    await page.mouse.up();
    if (alt) await page.keyboard.up("Alt");
    return (await shape(view)).SWDIO.offset;
  };
  // Free, the drag puts the rise on the view's last whole tick.
  expect(await dragBy(true)).toBe(by);
  await setShape(view, { SWDIO: { offset: 0, keep: null } });
  // From there, it lands on SWCLK's rise.
  expect(await dragBy(false)).toBe(22);
});

test("a group aligned moves a channel derived inside it once, with its operand", async ({ page }) => {
  // energy's P is derived from I and V, and sits on I's samples.
  const view = await ready(page, "&src=fixtures/energy.tickwave");
  await settled(view);
  await view.evaluate((v) => ((v as unknown as { groups: { name: string; channels: string[] }[] }).groups = [{ name: "probe", channels: ["V", "I", "P"] }]));
  await view.evaluate((v) => ((v as unknown as { aligns: Record<string, number> }).aligns = { probe: 1000 }));
  const s = await shape(view);
  expect([s.V.offset, s.I.offset, s.P.offset]).toEqual([0, 0, 0]);
  expect(await view.evaluate((v) => (v as unknown as { aligns: Record<string, number> }).aligns)).toEqual({ probe: 1000 });
});

test("a grip dragged over the row above trades places with it, whose data stays where it is, and the view keeps its place", async ({ page }) => {
  const view = await ready(page);
  await show(view, 376_840_000, 376_860_000);
  const before = await view.evaluate((v) => (v as unknown as { window: unknown }).window);
  await view.evaluate((v) => {
    const w = window as unknown as { orders: string[][] };
    w.orders = [];
    v.addEventListener("tickwave-shape", (e) => w.orders.push((e as CustomEvent<{ channels: string[] }>).detail.channels));
  });
  // Sideways too, by less, over edges that a channel moved in time would land on.
  await drag(page, view.locator(".grip").nth(1), 12, -30);
  expect((await shape(view)).SWDIO.offset).toBe(0);
  // The drag reports as it goes; the last report has the rows' new order.
  expect(await page.evaluate(() => (window as unknown as { orders: string[][] }).orders.at(-1))).toEqual(["SWDIO", "SWCLK"]);
  await expect(view).toHaveAttribute("channels", "SWDIO SWCLK");
  expect(await view.evaluate((v) => (v as unknown as { window: unknown }).window)).toEqual(before);
  // The keys go from grip to grip in the rows' new order.
  await expect(view.locator(".grip").first()).toHaveAttribute("aria-label", /^Move SWDIO/);
  // With the focus on a grip, Down moves its row back.
  const swdio = view.locator('.grip[aria-label^="Move SWDIO"]');
  await swdio.focus();
  await page.keyboard.press("ArrowDown");
  await expect(view).toHaveAttribute("channels", "SWCLK SWDIO");
  // The grip keeps the focus as its row moves, and the keys go from grip to grip in the rows' order.
  await expect(swdio).toBeFocused();
  await expect(view.locator(".grip").first()).toHaveAttribute("aria-label", /^Move SWCLK/);
  // One that sets off sideways moves its channel in time, and its row stays.
  await drag(page, swdio, 40, -30);
  expect((await shape(view)).SWDIO.offset).toBeGreaterThan(0);
  await expect(view).toHaveAttribute("channels", "SWCLK SWDIO");
});

test("a channel whose gaps are in pages takes them with it as it moves", async ({ page }) => {
  // crates/format/examples/gaps.rs: paged-gaps' A is not known from 12,500 to 13,500, in its cycle
  // from 12,000 to 16,000, where it is high from 12,000 to 14,000.
  const view = await ready(page, "&src=fixtures/paged-gaps.tickwave");
  await show(view, 10_000, 18_000);
  expect(await readingAt(page, view, 0, 13_000)).toBe("edges lost");
  await setShape(view, { A: { offset: 2_000, keep: null } });
  await settled(view);
  expect(await readingAt(page, view, 0, 15_000)).toBe("edges lost");
  expect(await readingAt(page, view, 0, 13_000)).toMatch(/^low 2\.000 µs/);
});

test("without shaping, the view has no grips or trim handles, its names column as wide as with them, and draws the recording where it was recorded", async ({ page }) => {
  // The names column's width, which each row's height handle spans, in a view that never shaped.
  await page.goto("/e2e/pages/view.html?open&editor");
  const plain = page.locator("#v");
  await plain.evaluate((v) => new Promise<void>((r) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? r() : v.addEventListener("tickwave-ready", () => r(), { once: true }))));
  const names = (v: Locator) => v.locator(".row-handle").first().evaluate((h) => (h as HTMLElement).style.width);
  const never = await names(plain);
  const view = await ready(page);
  expect(await names(view)).toBe(never);
  await setShape(view, { SWDIO: { offset: 10_000, keep: null } });
  await view.evaluate((v) => ((v as unknown as { shaping: boolean }).shaping = false));
  await expect(view.locator(".grip")).toHaveCount(0);
  await expect(view.locator(".trim")).toHaveCount(0);
  expect(await names(view)).toBe(never);
  await show(view, 376_840_000, 376_870_000);
  expect(await view.evaluate((v) => v.shadowRoot!.querySelectorAll(".grip").length)).toBe(0);
  await view.locator(".plot").hover();
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.move(await xOf(view, 376_848_682), box.y + (await rowMiddle(view, "SWDIO")));
  await expect(view.locator('[part="reading"]')).toContainText(/^high 4\.494\s?µs/);
});

test("the Open page's table follows the view's moves, trims and order, the view its fields, and Save writes them as the CLI does", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#folder").setInputFiles(join(DATA, "saleae/identify-swd"));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await expect(view).toHaveAttribute("shaping", "");
  await view.evaluate((v) => new Promise<void>((r) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? r() : v.addEventListener("tickwave-ready", () => r(), { once: true }))));
  // A time typed in the table moves the channel in the view.
  const moved = page.getByLabel("Move digital_3_1 by");
  await openTimes(page, "digital_3_1");
  await moved.fill("-40 ns");
  await moved.press("Tab");
  expect((await shape(view)).digital_3_1.offset).toBe(-40);
  // A grip's keys move it, and the table shows where to.
  await view.locator(".grip").nth(1).focus();
  await page.keyboard.press("ArrowUp");
  await expect.poll(async () => (await rowOrder(page))[0]).toBe("digital_3_1");
  // Every channel to A to B, each in its own time.
  await show(view, 376_700_000, 376_760_000);
  const box = (await view.locator(".plot canvas").boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.3, box.y + 12);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + 12, { steps: 6 });
  await page.mouse.up();
  const sel = (await view.evaluate((v) => (v as unknown as { selection: { start: number; end: number } }).selection))!;
  await view.getByRole("button", { name: "Keep only A to B of every channel" }).click();
  const order = ["digital_3_1", "digital_3_0", "digital_3_2"];
  const flags = order.flatMap((c) => ["--channel", `${c}=${c}`]);
  const s = await shape(view);
  expect(s.digital_3_0.keep).toEqual({ from: sel.start, to: sel.end });
  expect(s.digital_3_1.keep).toEqual({ from: sel.start + 40, to: sel.end + 40 });
  await openTimes(page, "digital_3_1");
  await expect(page.getByLabel("Keep digital_3_1 from")).toHaveValue(`${((sel.start + 40) / 1e6).toFixed(6)} ms`);
  flags.push("--offset", `digital_3_1=${await moved.inputValue()}`);
  // Over the table, how much of the capture that leaves, in the place of its size.
  await expect(page.locator("#took")).toHaveText(new RegExp(`^Save writes ${((sel.end - sel.start) / 1e3).toFixed(3)} µs of 523\\.\\d+ ms$`));
  // Save converts with the moves, the trims and the order, as the CLI does with the same times.
  for (const c of order) {
    await openTimes(page, c);
    flags.push("--keep", `${c}=${await page.getByLabel(`Keep ${c} from`).inputValue()}..${await page.getByLabel(`Keep ${c} to`).inputValue()}`);
  }
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), page.locator("#save").click()]);
  const saved = readFileSync((await download.path())!);
  expect(saved.equals(cli(["saleae", join(DATA, "saleae/identify-swd"), ...flags])), `the saved recording is the CLI's with ${flags.join(" ")}`).toBe(true);
  // The recording saved opens: moved and trimmed as stated, and no longer shaped.
  await expect(view).not.toHaveAttribute("shaping");
  // Its ticks start at the cut: every channel was cut to the same span, after SWDIO's move.
  await factsSay(page, "Channels", /digital_3_1 \(moved 40\sns earlier for a known delay, source data from 0\sns to [\d.]+\sµs\), digital_3_0 \(source data from 0\sns to /);
  await factsSay(page, "Starts", new RegExp(`^${(sel.start / 1e6).toFixed(6)}\\sms into the capture`));
  await about(page);
  await expect(entry(page, "Shape again")).toBeVisible();
});

// Decoders on a shaped view read the recording moved and trimmed as the view shows it, as the
// recording Save writes with the same shape decodes it: testdata/view/decode-moved.json's rows for
// this capture, SWCLK and SWDIO, give the first transfer's tick.
const SWD = '[[decode]]\nid = "swd"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
const CLOCK = '[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "SWCLK" }\n';
const GONE = "The change leaves no such item here.";
type Item = { citation: string; start: number } | null;
const selectedItem = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: Item }).selectedItem);
const select = (view: Locator, citation: string) => view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
const setRecipe = (view: Locator, text: string) => view.evaluate((v, t) => void ((v as unknown as { recipe: string }).recipe = t), text);
const recipeOf = (view: Locator) => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe);
const decoderIds = (view: Locator) => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id));
/** Counts the shapes the page hands the decode worker from now: each one binds the decode again in
 * place over the recording shaped. Set up before the page loads. */
const countShapes = (page: Page) =>
  page.addInitScript(() => {
    const w = window as unknown as { shapesSent: number };
    w.shapesSent = 0;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: never[]) {
      if ((m as { op?: string } | null)?.op === "shape") w.shapesSent++;
      return (post as (m: unknown, ...rest: never[]) => void).call(this, m, ...rest);
    } as typeof post;
  });
const restarts = (page: Page) => page.evaluate(() => (window as unknown as { shapesSent: number }).shapesSent);

/** The item `citation` names, selected once the decode finds it. */
async function selectOn(view: Locator, citation: string): Promise<{ citation: string; start: number }> {
  await select(view, citation);
  await expect.poll(async () => (await selectedItem(view))?.citation ?? null).toBe(citation);
  return (await selectedItem(view))!;
}

/** `view` with `recipe` bound and decoding. */
async function decoding(page: Page, recipe: string, ids: string[]): Promise<Locator> {
  await countShapes(page);
  const view = await ready(page, `&window=${377_000_000}%20${377_300_000}`);
  await settled(view);
  await setRecipe(view, recipe);
  await expect.poll(() => decoderIds(view)).toEqual(ids);
  return view;
}

test("decoders on a shaped view read it moved as it is drawn, as Save's recording decodes: the first transfer's citation follows a move of both its channels, and SWCLK moved alone gives Save's first item; the item selected goes as its tick moves, and the shelf says so", async ({ page }) => {
  const view = await decoding(page, SWD, ["swd"]);
  const first = await selectOn(view, "swd/transfer/377095057");
  // Its span starts a little before its tick, the same way for each transfer.
  const lead = 377_095_057 - first.start;
  await setShape(view, { SWCLK: { offset: 1000, keep: null }, SWDIO: { offset: 1000, keep: null } });
  await expect.poll(() => selectedItem(view)).toBeNull();
  await expect(details(view).locator(".why")).toHaveText(GONE);
  expect((await selectOn(view, "swd/transfer/377096057")).start).toBe(377_096_057 - lead);
  await setShape(view, { SWDIO: { offset: 0, keep: null } });
  await expect.poll(() => selectedItem(view)).toBeNull();
  expect((await selectOn(view, "swd/transfer/377141060")).start).toBe(377_141_060 - lead);
  // Moved, what its name says of the record is the decode's own, as unmoved.
  await expect(view.getByRole("button", { name: "SWD", exact: true })).toHaveAttribute("title", /\nFrom the pass, as the recording has no decode record\.\ndecod(ed|ing)/);
  // Unmoved again: the first transfer is where the recording has it.
  await setShape(view, { SWCLK: { offset: 0, keep: null } });
  expect((await selectOn(view, "swd/transfer/377095057")).start).toBe(first.start);
});

test("a sidecar's text and a shape set together, either first, both hold: its decoder binds over the recording moved, its annotations in the lane", async ({ page }) => {
  const own = readFileSync("fixtures/identify-swd.annotations.toml", "utf8").match(/^recording_id = .*$/m)![0];
  const text = `format = "tickwave-annotations/1.1"\n${own}\n\n${SWD}\n[[annotation]]\nid = "one"\nstart = "377.1 ms"\nend = "377.2 ms"\nkind = "mark"\nlabel = "One"\n`;
  for (const first of ["text", "shape"]) {
    const view = await ready(page, `&window=${377_000_000}%20${377_300_000}`);
    await settled(view);
    await view.evaluate(
      (v, [text, first]) => {
        const e = v as unknown as { annotationsText: string; shape: Shape };
        const give = () => (e.annotationsText = text);
        if (first === "text") give();
        e.shape = { SWDIO: { offset: 1000, keep: null } };
        if (first === "shape") give();
      },
      [text, first],
    );
    await expect.poll(() => decoderIds(view), first).toEqual(["swd"]);
    expect((await shape(view)).SWDIO.offset).toBe(1000);
    await expect(view.locator(".track-name")).toHaveCount(1);
    await expect(noted(view)).toHaveText("1");
  }
});

test("a decoder added to a view already moved binds over the recording moved, and needs no restart", async ({ page }) => {
  await countShapes(page);
  const view = await ready(page, `&window=${377_000_000}%20${377_300_000}`);
  await settled(view);
  await setShape(view, { SWCLK: { offset: 1000, keep: null } });
  await setRecipe(view, SWD);
  await expect.poll(() => decoderIds(view)).toEqual(["swd"]);
  await selectOn(view, "swd/transfer/377141060");
  expect(await restarts(page)).toBe(0);
});

test("a grip's drag starts the decode again once, at its let-go, and its arrow key held once, at its release", async ({ page }) => {
  const view = await decoding(page, SWD, ["swd"]);
  await selectOn(view, "swd/transfer/377095057");
  await unfold(view, "SWD");
  const grip = view.locator(".grip").nth(1);
  const b = (await grip.boundingBox())!;
  const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  const seen = new Set<number>();
  for (let k = 1; k <= 6; k++) {
    await page.mouse.move(x + 20 * k, y);
    seen.add((await shape(view)).SWDIO.offset);
  }
  expect(seen.size, "the view follows the drag").toBeGreaterThan(3);
  await settled(view);
  expect(await restarts(page), "while the drag holds").toBe(0);
  await page.mouse.up();
  await expect.poll(() => restarts(page)).toBe(1);
  await settled(view);
  expect(await restarts(page), "once").toBe(1);
  // The arrow key held repeats: each repeat moves the channel, and the decode waits for the release.
  await grip.focus();
  const before = (await shape(view)).SWDIO.offset;
  for (let k = 0; k < 4; k++) await page.keyboard.down("ArrowRight");
  const held = (await shape(view)).SWDIO.offset;
  expect(held).toBeGreaterThan(before);
  await settled(view);
  expect(await restarts(page), "while the key is held").toBe(1);
  await page.keyboard.up("ArrowRight");
  await expect.poll(() => restarts(page)).toBe(2);
  await settled(view);
  expect(await restarts(page), "once").toBe(2);
  expect((await shape(view)).SWDIO.offset).toBe(held);
});

test("a trim handle's drag starts the decode again once, at its let-go, and its keys held once, at their release: a transfer the trim leaves out goes and the shelf says so, and one it keeps stays selected", async ({ page }) => {
  const view = await decoding(page, SWD, ["swd"]);
  await setShape(view, { SWCLK: { offset: 0, keep: { from: 377_050_000, to: 1e15 } } });
  await expect.poll(() => restarts(page)).toBe(1);
  await selectOn(view, "swd/transfer/377095057");
  await unfold(view, "SWD");
  // SWCLK's start bar, dragged past the first transfers.
  const bar = view.locator(".trim").nth(0);
  const b = (await bar.boundingBox())!;
  const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
  const to = await xOf(view, 377_145_057);
  await page.mouse.move(x, y);
  await page.mouse.down();
  const seen = new Set<number>();
  for (let k = 1; k <= 6; k++) {
    await page.mouse.move(x + ((to - x) * k) / 6, y);
    seen.add((await shape(view)).SWCLK.keep!.from);
  }
  expect(seen.size, "the view follows the drag").toBeGreaterThan(3);
  await settled(view);
  expect(await restarts(page), "while the drag holds").toBe(1);
  expect((await selectedItem(view))?.citation).toBe("swd/transfer/377095057");
  await page.mouse.up();
  await expect.poll(() => restarts(page)).toBe(2);
  await expect.poll(() => selectedItem(view)).toBeNull();
  await expect(details(view).locator(".why")).toHaveText(GONE);
  await settled(view);
  expect(await restarts(page), "once").toBe(2);
  // The arrow key held repeats, each repeat trimming on: the transfers after stay.
  await selectOn(view, "swd/transfer/377230978");
  // The select brought the transfer to the middle: back to where the bar shows.
  await show(view, 377_100_000, 377_300_000);
  await bar.focus();
  const before = (await shape(view)).SWCLK.keep!.from;
  for (let k = 0; k < 4; k++) await page.keyboard.down("ArrowRight");
  const held = (await shape(view)).SWCLK.keep!.from;
  expect(held).toBeGreaterThan(before);
  await settled(view);
  expect(await restarts(page), "while the key is held").toBe(2);
  await page.keyboard.up("ArrowRight");
  await expect.poll(() => restarts(page)).toBe(3);
  await settled(view);
  expect(await restarts(page), "once").toBe(3);
  expect((await shape(view)).SWCLK.keep!.from).toBe(held);
  expect((await selectedItem(view))?.citation).toBe("swd/transfer/377230978");
  await expect(details(view).locator(".why")).toHaveCount(0);
  // Home keeps the start again, which takes the bar out of view, and the focus with it.
  await page.keyboard.down("Home");
  await expect(bar).toBeHidden();
  await settled(view);
  expect(await restarts(page), "while Home is held").toBe(3);
  await page.keyboard.up("Home");
  await expect.poll(() => restarts(page)).toBe(4);
  await selectOn(view, "swd/transfer/377095057");
  expect(await restarts(page), "once").toBe(4);
});

test("on the Open page, a kept span typed, trimming to A to B, and the span's fields emptied each start the decode again once", async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  await countShapes(page);
  await page.goto("/dist/site/open.html");
  await page.locator("#folder").setInputFiles(join(DATA, "saleae/identify-swd"));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await view.evaluate((v) => new Promise<void>((r) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? r() : v.addEventListener("tickwave-ready", () => r(), { once: true }))));
  await settled(view);
  await setRecipe(view, SWD.replace('SWCLK = "SWCLK", SWDIO = "SWDIO"', 'SWCLK = "digital_3_0", SWDIO = "digital_3_1"'));
  await expect.poll(() => decoderIds(view)).toEqual(["swd"]);
  await show(view, 377_000_000, 377_300_000);
  await selectOn(view, "swd/transfer/377095057");
  // SWCLK kept from inside the first transfers: decode-moved.json's first trimmed row.
  const from = page.getByLabel("Keep digital_3_0 from");
  await openTimes(page, "digital_3_0");
  await from.fill("377.145057 ms");
  await settled(view);
  expect(await restarts(page), "as typed").toBe(0);
  await from.press("Tab");
  await expect.poll(() => restarts(page)).toBe(1);
  await expect.poll(() => selectedItem(view)).toBeNull();
  await selectOn(view, "swd/transfer/377230978");
  // Emptied: all of it again.
  await from.fill("");
  await from.press("Tab");
  await expect.poll(() => restarts(page)).toBe(2);
  await selectOn(view, "swd/transfer/377095057");
  // Every channel to a stretch past the first transfers.
  await show(view, 377_000_000, 377_300_000);
  await view.locator(".plot").scrollIntoViewIfNeeded();
  const box = (await view.locator(".plot").boundingBox())!;
  const axis = box.y + 12;
  await page.mouse.move(await xOf(view, 377_150_000), axis);
  await page.mouse.down();
  await page.mouse.move(await xOf(view, 377_290_000), axis, { steps: 6 });
  await page.mouse.up();
  await tool(view, "trim").click();
  await expect.poll(() => restarts(page)).toBe(3);
  await expect.poll(() => selectedItem(view)).toBeNull();
  await selectOn(view, "swd/transfer/377230978");
  await settled(view);
  expect(await restarts(page), "once each").toBe(3);
});

test("a move starts the decode again in place: the shelf keeps an item no moved channel decodes selected, and the recipe stays as it was", async ({ page }) => {
  const view = await decoding(page, SWD + "\n" + CLOCK, ["swd", "clock"]);
  const recipe = await recipeOf(view);
  const shown = details(view);
  await selectOn(view, "clock/clock/377095057");
  const heading = await shown.locator(".heading").innerText();
  await page.evaluate(() => {
    const w = window as unknown as { recipes: number };
    w.recipes = 0;
    document.addEventListener("tickwave-recipe", () => w.recipes++);
  });
  // SWDIO moves: SWD decodes again, the clock on SWCLK decodes the same items.
  await setShape(view, { SWDIO: { offset: 500, keep: null } });
  await expect.poll(() => restarts(page)).toBe(1);
  await settled(view);
  await expect(shown.locator(".heading")).toHaveText(heading);
  expect((await selectedItem(view))?.citation).toBe("clock/clock/377095057");
  await expect(shown.getByText(GONE)).toHaveCount(0);
  expect(await recipeOf(view)).toBe(recipe);
  expect(await page.evaluate(() => (window as unknown as { recipes: number }).recipes), "no recipe change").toBe(0);
});

test("on the Open page, a Time typed starts the decode again with the move once it lands, and a name typed for the channel keeps its move, which goes to the decode by the recorded name", async ({ page }) => {
  await countShapes(page);
  await page.goto("/dist/site/open.html");
  await page.locator("#folder").setInputFiles(join(DATA, "saleae/identify-swd"));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await view.evaluate((v) => new Promise<void>((r) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? r() : v.addEventListener("tickwave-ready", () => r(), { once: true }))));
  await settled(view);
  const recipe = SWD.replace('SWCLK = "SWCLK", SWDIO = "SWDIO"', 'SWCLK = "digital_3_0", SWDIO = "digital_3_1"');
  await setRecipe(view, recipe);
  await expect.poll(() => decoderIds(view)).toEqual(["swd"]);
  await show(view, 377_000_000, 377_300_000);
  await selectOn(view, "swd/transfer/377095057");
  const moved = page.getByLabel("Move digital_3_0 by");
  await openTimes(page, "digital_3_0");
  await moved.fill("1 µs");
  await settled(view);
  expect(await restarts(page), "as typed").toBe(0);
  await moved.press("Tab");
  await expect.poll(() => restarts(page)).toBe(1);
  await selectOn(view, "swd/transfer/377141060");
  // The name shows in the view; the decode reads the recording by its recorded names.
  const name = page.getByLabel("Name for digital_3_0");
  await name.fill("SWCLK");
  await name.press("Tab");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names)).toEqual({ digital_3_0: "SWCLK" });
  await settled(view);
  expect(await restarts(page), "renamed, not started again").toBe(1);
  expect((await shape(view)).digital_3_0.offset).toBe(1000);
  expect((await selectedItem(view))?.citation).toBe("swd/transfer/377141060");
  // SWDIO moved with it: the renamed channel's move goes to the decode by its recorded name.
  const dio = page.getByLabel("Move digital_3_1 by");
  await openTimes(page, "digital_3_1");
  await dio.fill("1 µs");
  await dio.press("Tab");
  await expect.poll(() => restarts(page)).toBe(2);
  await selectOn(view, "swd/transfer/377096057");
});
