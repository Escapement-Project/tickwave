// Cursors that move: dragged by their rule or their flag, stepped from edge to edge by key, and sent
// to a time typed at the flag. The recording is made here, so where its edges lie is known.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import { fromMenu, menuButton, menuItems } from "./menus.ts";
import { measure as measures, openMeasure, quiet } from "./measures.ts";
import { beside, tool } from "./shelf.ts";

type View = HTMLElement & {
  settled(): Promise<void>;
  setWindow(a: number | string, b: number | string): void;
  cursors: { a: number | null; b: number | null };
  selection: { start: number; end: number } | null;
  window: { start: number; end: number };
};

/** Where each channel changes level, µs: two bursts seconds apart. */
const EDGES = { CLK: [1000, 1010, 1020, 1030, 5_000_000, 5_000_010, 5_000_020], DAT: [1005, 1025, 1200, 2_000_000, 5_000_007] };
const END = 8_000_000;

/** A view of the recording, open on `window` in µs, with an analog-free pair of rows, CLK first. */
async function open(page: Page, info: TestInfo, [from, to]: [number, number] = [980, 1040]): Promise<{ view: Locator; plot: Locator }> {
  const [vcd, file] = ["vcd", "tickwave"].map((ext) => info.outputPath(`bursts.${ext}`));
  const changes = Object.entries(EDGES).flatMap(([name, at]) => at.map((t, i) => ({ t, line: `${1 - (i % 2)}${name === "CLK" ? "!" : '"'}` })));
  const body = changes.sort((x, y) => x.t - y.t).map(({ t, line }) => `#${t}\n${line}`);
  writeFileSync(vcd, ["$timescale 1us $end", "$var wire 1 ! CLK $end", '$var wire 1 " DAT $end', "$enddefinitions $end", '#0\n0!\n0"', ...body, `#${END}\n`].join("\n"));
  execFileSync("../target/release/tickwave", ["convert", "vcd", vcd, "-o", file], { stdio: "ignore" });
  await page.route("**/fixtures/bursts.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/bursts.tickwave");
  const view = page.locator("#v");
  await settled(view);
  await view.evaluate((v, w) => (v as View).setWindow(...w), [from, to] as [number, number]);
  await settled(view);
  return { view, plot: view.locator(".plot") };
}

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const cursors = (view: Locator) => view.evaluate((v) => (v as View).cursors);
const shown = (view: Locator) => view.evaluate((v) => (v as View).window);

/** The viewport's x of `tick`, and the y of a row's middle or the axis band's. */
async function at(view: Locator, tick: number, on: "CLK" | "DAT" | "axis"): Promise<[number, number]> {
  return view.evaluate(
    (v, [tick, on]) => {
      const box = v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect();
      const t = v as unknown as { tickAt(x: number): number };
      const [a, b] = [t.tickAt(box.left + 200), t.tickAt(box.left + 400)];
      const rows = [...v.shadowRoot!.querySelectorAll(".row-handle")].map((h) => h.getBoundingClientRect());
      const foot = (i: number) => rows[i].top + rows[i].height / 2;
      const y = on === "axis" ? box.top + 12 : foot(on === "CLK" ? 0 : 1) - 12;
      return [box.left + 200 + ((tick - a) / (b - a)) * 200, y] as [number, number];
    },
    [tick, on] as const,
  );
}

/** The middle of a cursor's flag, in the viewport. */
async function flagAt(view: Locator, which: "a" | "b"): Promise<[number, number]> {
  const flag = view.locator(`[data-cursor=${which}]`);
  await expect(flag).toBeVisible();
  const box = (await flag.boundingBox())!;
  return [box.x + box.width / 2, box.y + box.height / 2];
}

async function drag(page: Page, from: [number, number], to: [number, number], end = true): Promise<void> {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move((from[0] + to[0]) / 2, to[1], { steps: 4 });
  await page.mouse.move(...to, { steps: 4 });
  if (end) await page.mouse.up();
}

test("a cursor is dragged by its rule to an edge of the row under the pointer, and by its flag to any row's", async ({ page }, info) => {
  // About a tick a pixel, so an edge a few pixels off is another tick.
  const { view, plot } = await open(page, info, [900, 1900]);
  await page.mouse.click(...(await at(view, 1010, "CLK")));
  await page.mouse.click(...(await at(view, 1020, "CLK")));
  expect(await cursors(view)).toEqual({ a: 1010, b: 1020 });
  await openMeasure(view);
  const window = await shown(view);
  // A's rule, held 2 px beside it, taken onto DAT near its edge at 1200: past B, which stays.
  const a = await at(view, 1010, "CLK");
  await page.mouse.move(a[0] - 2, a[1]);
  await expect(plot).toHaveCSS("cursor", "ew-resize");
  const dat = await at(view, 1200, "DAT");
  await drag(page, [a[0] - 2, a[1]], [dat[0] + 3, dat[1]]);
  expect(await cursors(view)).toEqual({ a: 1200, b: 1020 });
  await expect(quiet(view)).toHaveText(/^180\sµs, 5\.\d+\skHz$/);
  // On CLK's row no edge of CLK's is near that place: a cursor goes where it's put.
  const [x, y] = await at(view, 1200, "CLK");
  await drag(page, dat, [x + 4, y]);
  const free = (await cursors(view)).a!;
  expect(free).toBeGreaterThan(1201);
  expect(free).toBeLessThan(1207);
  // B by its flag, which stands left of its rule where A's is right of it, to that edge of DAT's.
  const flag = await flagAt(view, "b");
  const [from, to] = [await at(view, 1020, "axis"), await at(view, 1200, "axis")];
  await drag(page, flag, [flag[0] + to[0] - from[0] + 4, flag[1]]);
  expect(await cursors(view)).toEqual({ a: free, b: 1200 });
  // A onto it too: the one on top, B, is the one taken from there.
  const aside = await at(view, 1300, "CLK");
  await drag(page, [(await at(view, free, "CLK"))[0], y], aside);
  await drag(page, aside, [dat[0] + 3, dat[1]]);
  expect(await cursors(view)).toEqual({ a: 1200, b: 1200 });
  const far = await at(view, 1500, "CLK");
  await drag(page, [x, y], far);
  expect((await cursors(view)).a).toBe(1200);
  expect(Math.abs((await cursors(view)).b! - 1500)).toBeLessThanOrEqual(1);
  // None of it panned the view. Shift and a drag from a cursor set both, that cursor or not.
  expect(await shown(view)).toEqual(window);
  await page.keyboard.down("Shift");
  await drag(page, far, await at(view, 1700, "CLK"));
  await page.keyboard.up("Shift");
  const { a: first, b: last } = await cursors(view);
  expect([Math.round(first! / 10), Math.round(last! / 10)]).toEqual([150, 170]);
});

test("a drag along the axis sets A where it began and B where it goes, each on an edge near it, of any row's there and with Shift of the row it's on", async ({ page }, info) => {
  const { view } = await open(page, info, [900, 1900]);
  const near = async (tick: number, on: "CLK" | "DAT" | "axis", px: number): Promise<[number, number]> => {
    const [x, y] = await at(view, tick, on);
    return [x + px, y];
  };
  // Away from the flags of the drag before, which one that starts on a flag moves.
  const again = async (from: [number, number], to: [number, number]) => {
    await view.evaluate((v) => ((v as View).selection = null));
    await drag(page, from, to);
    return cursors(view);
  };
  expect(await again(await near(1010, "axis", -2), await near(1200, "axis", 4))).toEqual({ a: 1010, b: 1200 });
  // Backwards, A is still where it began.
  expect(await again(await near(1200, "axis", 4), await near(1010, "axis", -2))).toEqual({ a: 1200, b: 1010 });
  expect(await view.evaluate((v) => (v as View).selection)).toEqual({ start: 1010, end: 1200 });
  await page.keyboard.down("Shift");
  expect(await again(await near(1000, "CLK", -3), await near(1020, "CLK", 3))).toEqual({ a: 1000, b: 1020 });
  // DAT's edge is no edge of CLK's row, and an edge at the start makes no stretch of a short drag.
  const near1200 = await again(await near(1200, "CLK", 0), await near(1196, "CLK", 0));
  expect(Math.abs(near1200.a! - 1200)).toBeLessThanOrEqual(1);
  expect(Math.abs(near1200.b! - 1196)).toBeLessThanOrEqual(1);
  const short = await again(await near(1200, "DAT", 0), await near(1200, "DAT", 5));
  expect(short.a).toBe(1200);
  expect(Math.abs(short.b! - 1205)).toBeLessThanOrEqual(1);
  await page.keyboard.up("Shift");
});

test("a drag along the axis shows as it goes, and Escape or coming back to where it began puts back what was there", async ({ page }, info) => {
  const { view } = await open(page, info, [900, 1900]);
  await page.mouse.click(...(await at(view, 1500, "CLK")));
  await page.mouse.click(...(await at(view, 1600, "CLK")));
  const before = await cursors(view);
  await view.evaluate((v) => {
    const w = window as unknown as { selects: unknown[]; moves: unknown[] };
    [w.selects, w.moves] = [[], []];
    v.addEventListener("tickwave-select", (e) => w.selects.push((e as CustomEvent<{ start: number }>).detail.start));
    v.addEventListener("tickwave-cursor", (e) => w.moves.push((e as CustomEvent).detail));
  });
  const heard = () => page.evaluate(() => { const w = window as unknown as { selects: unknown[]; moves: unknown[] }; return [w.selects.length, w.moves.length > 1]; });
  const [from, to] = [await at(view, 1010, "axis"), await at(view, 1200, "axis")];
  await drag(page, from, to, false);
  expect(await cursors(view)).toEqual({ a: 1010, b: 1200 });
  await expect(view.locator('[part="cursor-tools"]')).toContainText("Δ");
  expect(await heard()).toEqual([0, true]);
  await page.keyboard.press("Escape");
  expect(await cursors(view)).toEqual(before);
  // The rest of the drag moves nothing.
  await page.mouse.move(to[0] + 40, to[1]);
  await page.mouse.up();
  expect(await cursors(view)).toEqual(before);
  await drag(page, from, to, false);
  await page.mouse.move(...from, { steps: 4 });
  await page.mouse.up();
  expect(await cursors(view)).toEqual(before);
  expect((await heard())[0]).toBe(0);
  await drag(page, from, to);
  expect(await cursors(view)).toEqual({ a: 1010, b: 1200 });
  await expect.poll(async () => (await heard())[0]).toBe(1);
});

test("a second finger puts back what a drag along the axis replaced, and the two zoom", async ({ browser, browserName }, info) => {
  test.skip(browserName !== "chromium", "touches are sent through Chromium's own protocol");
  const context = await browser.newContext({ hasTouch: true, viewport: { width: 1000, height: 700 } });
  const page = await context.newPage();
  const { view } = await open(page, info, [900, 1900]);
  await view.evaluate((v) => ((v as View).selection = { start: 1500, end: 1600 }));
  const [[x0, y], [x1]] = [await at(view, 1010, "axis"), await at(view, 1200, "axis")];
  const cdp = await context.newCDPSession(page);
  const touch = (type: "touchStart" | "touchMove" | "touchEnd", ...xs: number[]) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: xs.map((x, id) => ({ x, y, id })) });
  await touch("touchStart", x0);
  for (let i = 1; i <= 4; i++) await touch("touchMove", x0 + ((x1 - x0) * i) / 4);
  await expect.poll(() => cursors(view)).toEqual({ a: 1010, b: 1200 });
  await touch("touchStart", x1, x1 + 60);
  await expect.poll(() => cursors(view)).toEqual({ a: 1500, b: 1600 });
  const before = await shown(view);
  for (let i = 1; i <= 4; i++) await touch("touchMove", x1 - 20 * i, x1 + 60 + 20 * i);
  await touch("touchEnd");
  await expect.poll(async () => { const w = await shown(view); return w.end - w.start; }).toBeLessThan(before.end - before.start);
  expect(await cursors(view)).toEqual({ a: 1500, b: 1600 });
  await context.close();
});

test("a page sets A and B by selection or as cursors, held to the capture, before the recording is in as after, and hears each stretch once", async ({ page }, info) => {
  const { view } = await open(page, info);
  await view.evaluate((v) => {
    const w = window as unknown as { selects: { start: number; end: number }[] };
    w.selects = [];
    v.addEventListener("tickwave-select", (e) => {
      const { start, end } = (e as CustomEvent<{ start: number; end: number }>).detail;
      w.selects.push({ start, end });
    });
  });
  const heard = () => page.evaluate(() => (window as unknown as { selects: unknown[] }).selects);
  const set = (s: { start: number; end: number } | null) => view.evaluate((v, s) => ((v as View).selection = s), s);
  const held = () => view.evaluate((v) => [(v as View).cursors, (v as View).selection]);
  await set({ start: 1200, end: 1010 });
  expect(await held()).toEqual([{ a: 1010, b: 1200 }, { start: 1010, end: 1200 }]);
  await expect.poll(heard).toEqual([{ start: 1010, end: 1200 }]);
  await set({ start: -50, end: 2 * END });
  expect(await held()).toEqual([{ a: 0, b: END }, { start: 0, end: END }]);
  await expect.poll(heard).toHaveLength(2);
  // With neither a span nor a length there is none, and the page isn't told of it.
  for (const none of [null, { start: 1010, end: 1010 }]) {
    await set({ start: 1000, end: 1010 });
    await set(none);
    expect(await held()).toEqual([{ a: null, b: null }, null]);
  }
  expect(await view.evaluate((v) => { try { (v as View).selection = { start: NaN, end: 5 }; return null; } catch (e) { return (e as Error).name; } })).toBe("TypeError");
  // As cursors they stand in either order, on one tick too, and are no stretch the page is told of.
  await settled(view);
  const told = (await heard()).length;
  const place = (c: { a: number | null; b: number | null } | null) => view.evaluate((v, c) => void ((v as unknown as { cursors: typeof c }).cursors = c), c);
  for (const [given, stands] of [
    [{ a: 1200, b: 1010 }, { a: 1200, b: 1010 }],
    [{ a: 1200, b: 1200 }, { a: 1200, b: 1200 }],
    [{ a: -50, b: 2 * END }, { a: 0, b: END }],
    [{ a: 1010, b: null }, { a: 1010, b: null }],
    [null, { a: null, b: null }],
  ] as const) {
    await place(given);
    expect((await held())[0]).toEqual(stands);
  }
  await settled(view);
  expect(await heard()).toHaveLength(told);
  expect(await view.evaluate((v) => { try { (v as View).cursors = { a: NaN, b: null }; return null; } catch (e) { return (e as Error).name; } })).toBe("TypeError");
  // One press sets A alone: no stretch yet.
  await page.mouse.click(...(await at(view, 1010, "CLK")));
  expect(await held()).toEqual([{ a: 1010, b: null }, null]);
  // On a view whose recording is still to come.
  await view.evaluate((v) => {
    const next = document.createElement("tickwave-view");
    next.id = "v";
    next.setAttribute("open", "");
    next.setAttribute("src", v.getAttribute("src")!);
    (next as unknown as View).selection = { start: 1020, end: 1030 };
    v.replaceWith(next);
  });
  await settled(view);
  await expect.poll(held).toEqual([{ a: 1020, b: 1030 }, { start: 1020, end: 1030 }]);
});

test("the tools between the flags give up their words, then all but their menu, as the room goes, and each undoes itself", async ({ page }, info) => {
  const { view } = await open(page, info, [900, 1900]);
  await view.evaluate((v) => ((v as View).selection = { start: 1000, end: 1200 }));
  const widen = async (from: number, to: number) => {
    await view.evaluate((v, w) => (v as View).setWindow(...w), [from, to] as [number, number]);
    await settled(view);
  };
  const [measure, words, more] = [tool(view, "measure"), beside(view).getByText("Measure"), menuButton(view, "cursor-tools")];
  const seen = () => Promise.all([measure, words, more].map((e) => e.isVisible()));
  /** They keep off both flags. */
  const between = async () => {
    const [a, b, tools] = await Promise.all([view.locator("[data-cursor=a]"), view.locator("[data-cursor=b]"), beside(view)].map((e) => e.boundingBox()));
    return a!.x + a!.width <= tools!.x && tools!.x + tools!.width <= b!.x;
  };
  await widen(980, 1220);
  await expect.poll(seen).toEqual([true, true, false]);
  expect(await between()).toBe(true);
  await expect(beside(view).locator(".apart")).toHaveText(/^Δ 200\sµs$/);
  await measure.click();
  await expect(measure).toHaveAttribute("aria-pressed", "true");
  await expect(measures(view)).toBeVisible();
  await measure.click();
  await expect(measure).toHaveAttribute("aria-pressed", "false");
  await expect(measures(view)).toBeHidden();
  await view.locator(".plot").press("m");
  await expect(measure).toHaveAttribute("aria-pressed", "true");
  await view.locator(".plot").press("m");
  await expect(measure).toHaveAttribute("aria-pressed", "false");
  await widen(700, 1500);
  await expect.poll(seen).toEqual([true, false, false]);
  expect(await between()).toBe(true);
  await page.setViewportSize({ width: 390, height: 844 });
  await widen(700, 1500);
  await expect.poll(seen).toEqual([false, false, true]);
  // Behind the one the same tools, under what they are about.
  await more.click();
  await expect(menuItems(view, "cursor-tools")).toContainText(["What each channel does from A to B", "Every pair of edges like these two", "Take A and B away"]);
  await expect(view.locator('[part~="cursor-tools-menu"] .of')).toHaveText(/^A to B, 200\sµs$/);
  await page.keyboard.press("Escape");
  await fromMenu(view, "cursor-tools", "Take A and B away");
  expect(await cursors(view)).toEqual({ a: null, b: null });
  await expect(beside(view)).toBeHidden();
});

test("a right click between A and B has a menu of the stretch and of the row, which writes a page's markup for it, and beside them of the row alone", async ({ page, browserName }, info) => {
  await page.addInitScript(() => {
    const w = window as unknown as { copied: string[] };
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void w.copied.push(t) } });
  });
  const { view } = await open(page, info, [900, 1900]);
  await view.evaluate((v) => ((v as View).selection = { start: 1200, end: 1600 }));
  const menu = view.getByRole("menu");
  const ask = async (tick: number) => page.mouse.click(...(await at(view, tick, "CLK")), { button: "right" });
  const items = menu.getByRole("menuitem");
  await ask(1100);
  await expect(menu.locator(".of")).toHaveText("CLK");
  await expect(items).toHaveText(["A row of how long each pulse lasts", "Move up", "Move down", "Keep it at the top", "Hide it"]);
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
  await ask(1400);
  await expect(menu.locator(".of")).toHaveText([/^A to B, 400\sµs$/, "CLK"]);
  await expect(items.last()).toHaveText("Hide it");
  await menu.getByRole("menuitem", { name: "Copy for a page" }).click();
  expect(await page.evaluate(() => (window as unknown as { copied: string[] }).copied)).toEqual([`<tickwave-view src="${new URL("/fixtures/bursts.tickwave", page.url()).href}" window="1200 1600" channels="CLK DAT"></tickwave-view>`]);
  await ask(1400);
  await menu.getByRole("menuitem", { name: "Zoom to it" }).click();
  await settled(view);
  await expect.poll(() => shown(view)).toEqual({ start: 1100, end: 1700 });
  expect(await cursors(view)).toEqual({ a: 1200, b: 1600 });
  // By key too, where nothing else is selected.
  const plot = view.locator(".plot");
  await plot.focus();
  // Playwright's Firefox sends the key alone, not the event the browser makes of it.
  if (browserName === "firefox") await plot.dispatchEvent("contextmenu", { button: 0 });
  else await page.keyboard.press("ContextMenu");
  await expect(menu.locator(".of")).toHaveText([/^A to B/]);
});

test("Escape puts a cursor being dragged back, and a drag beside a cursor pans as before", async ({ page }, info) => {
  const { view } = await open(page, info);
  await page.mouse.click(...(await at(view, 1010, "CLK")));
  await openMeasure(view);
  const [a, to] = [await at(view, 1010, "CLK"), await at(view, 1030, "CLK")];
  await drag(page, a, to, false);
  expect((await cursors(view)).a).toBe(1030);
  await page.keyboard.press("Escape");
  expect((await cursors(view)).a).toBe(1010);
  await page.mouse.up();
  expect(await cursors(view)).toEqual({ a: 1010, b: null });
  await expect(quiet(view)).toHaveText(/^1\.010\sms$/);
  const before = await shown(view);
  await drag(page, [a[0] + 20, a[1]], [a[0] + 80, a[1]]);
  expect((await cursors(view)).a).toBe(1010);
  expect((await shown(view)).start).toBeLessThan(before.start);
});

test("full stop and comma step cursor A along the edges of the row it's on, and with Shift, cursor B, the view following", async ({ page }, info) => {
  const { view, plot } = await open(page, info);
  const hint = view.locator(".hint");
  // With none placed, from the middle of the view, 1010, along the first row.
  await plot.focus();
  await page.keyboard.press(".");
  await expect.poll(() => cursors(view)).toEqual({ a: 1020, b: null });
  await expect(hint).toHaveText("Along CLK");
  // B starts from A.
  await page.keyboard.press(">");
  await expect.poll(() => cursors(view)).toEqual({ a: 1020, b: 1030 });
  await page.keyboard.press(",");
  await expect.poll(() => cursors(view)).toEqual({ a: 1010, b: 1030 });
  // Quick presses each take a step, and past the window's end the view goes along.
  for (const _ of [1, 2]) await page.keyboard.press(">");
  await expect.poll(async () => (await cursors(view)).b).toBe(5_000_010);
  await settled(view);
  const w = await shown(view);
  expect([w.start < 5_000_010 && 5_000_010 < w.end, w.end - w.start]).toEqual([true, 60]);
  await page.keyboard.press("<");
  await expect.poll(async () => (await cursors(view)).b).toBe(5_000_000);
  // A is out of view, so it steps from the view's middle, which the last pan put at 5,000,000.
  await page.keyboard.press(".");
  await expect.poll(async () => (await cursors(view)).a).toBe(5_000_010);
  // From a row's lower edge, along that row.
  await view.locator(".row-handle").nth(1).focus();
  await page.keyboard.press(",");
  await expect.poll(async () => (await cursors(view)).a).toBe(5_000_007);
  await expect(hint).toHaveText("Along DAT");
  await page.keyboard.press(".");
  await expect(hint).toHaveText("No edge of DAT after this");
  expect((await cursors(view)).a).toBe(5_000_007);
  // And along the row of the last click.
  await page.mouse.click(...(await at(view, 5_000_010, "CLK")));
  await page.keyboard.press(".");
  await expect.poll(async () => (await cursors(view)).a).toBe(5_000_020);
  // Or the row a cursor was let go on, though near no edge of it.
  await drag(page, await at(view, 5_000_020, "CLK"), await at(view, 5_000_013, "DAT"));
  expect(Math.abs((await cursors(view)).a! - 5_000_013)).toBeLessThanOrEqual(1);
  await page.keyboard.press(",");
  await expect.poll(async () => (await cursors(view)).a).toBe(5_000_007);
});

/** Has each message to a worker wait `ms`, as over a slow network. What it gives resolves once none
 * has been sent for a while. */
async function slow(page: Page, ms: number): Promise<() => Promise<void>> {
  await page.evaluate((ms) => {
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, ...m: unknown[]) {
      document.documentElement.dataset.sent = String(performance.now());
      setTimeout(() => (post as (...a: unknown[]) => void).apply(this, m), ms);
    };
  }, ms);
  return async () => {
    await page.waitForFunction((ms) => performance.now() - Number(document.documentElement.dataset.sent) > ms, ms * 10);
  };
}

test("Escape drops the steps still to come, and one still to come leaves a time being typed alone", async ({ page }, info) => {
  const { view, plot } = await open(page, info);
  await plot.focus();
  await page.keyboard.press(".");
  const box = view.getByRole("textbox", { name: "Time of cursor A" });
  await expect(box).toHaveValue(/^1\.020\sms$/);
  const quiet = await slow(page, 50);
  await page.keyboard.press(".");
  await box.click();
  await page.keyboard.type("1.0");
  await expect.poll(async () => (await cursors(view)).a).toBe(1030);
  await quiet();
  await expect(box).toBeFocused();
  await expect(box).toHaveValue("1.0");
  await page.keyboard.press("Escape");
  await expect(box).toHaveValue(/^1\.030\sms$/);
  for (const _ of [1, 2, 3]) await page.keyboard.press(",");
  await page.keyboard.press("Escape");
  await quiet();
  expect(await cursors(view)).toEqual({ a: null, b: null });
});

test("a time typed over a cursor's moves it there and brings it into view", async ({ page }, info) => {
  const { view, plot } = await open(page, info);
  await page.mouse.click(...(await at(view, 1010, "CLK")));
  const box = view.getByRole("textbox", { name: "Time of cursor A" });
  await expect(box).toHaveValue(/^1\.010\sms$/);
  await box.click();
  await expect(box).toBeFocused();
  // Not a time, and one the capture doesn't reach: it says so at the flag, and the cursor stays.
  await page.keyboard.type("soon");
  await page.keyboard.press("Enter");
  const why = view.getByRole("alert");
  await expect(why).toHaveText('Write a time as "12.4 ms"');
  await expect(box).toHaveAttribute("aria-invalid", "true");
  const [says, flag] = [(await why.boundingBox())!, (await view.locator("[data-cursor=a]").boundingBox())!];
  expect(Math.abs(says.x - flag.x)).toBeLessThan(1);
  expect(says.y - (flag.y + flag.height)).toBeLessThan(10);
  await box.fill("9 s");
  await page.keyboard.press("Enter");
  await expect(why).toHaveText(/^The capture goes from 0\s?\S* to 8\.000000\ss$/);
  expect((await cursors(view)).a).toBe(1010);
  await box.fill("5.000007 s");
  await page.keyboard.press("Enter");
  expect((await cursors(view)).a).toBe(5_000_007);
  await expect(plot).toBeFocused();
  await settled(view);
  const w = await shown(view);
  expect(w.start < 5_000_007 && 5_000_007 < w.end).toBe(true);
  // A number alone is in the unit shown, ticks say so, and Escape changes nothing.
  await box.click();
  await page.keyboard.type("2");
  await page.keyboard.press("Escape");
  expect((await cursors(view)).a).toBe(5_000_007);
  await expect(box).toHaveValue(/^5\.000007\ss$/);
  await box.click();
  await page.keyboard.type("5000003 ticks");
  await page.keyboard.press("Enter");
  expect((await cursors(view)).a).toBe(5_000_003);
  await box.click();
  await page.keyboard.type("2");
  await page.keyboard.press("Enter");
  expect((await cursors(view)).a).toBe(2_000_000);
  // The next step goes on from there.
  await page.keyboard.press(".");
  await expect.poll(async () => (await cursors(view)).a).toBe(5_000_000);
  // A phone's keyboard put away takes what was typed. A press elsewhere in the view leaves the cursor.
  await settled(view);
  await expect(box).toHaveValue(/^5\.000000\ss$/);
  await box.click();
  await page.keyboard.type("5.00001");
  await page.evaluate(() => (document.querySelector("#v")!.shadowRoot!.activeElement as HTMLElement).blur());
  expect((await cursors(view)).a).toBe(5_000_010);
  await box.click();
  await page.keyboard.type("2");
  await page.mouse.click(...(await at(view, 5_000_020, "CLK")));
  expect(await cursors(view)).toEqual({ a: 5_000_010, b: 5_000_020 });
});

test("a finger takes a cursor by its flag, and pans by its rule", async ({ browser }, info) => {
  test.skip(info.project.name !== "chromium", "touch is driven through Chromium's protocol");
  const context = await browser.newContext({ hasTouch: true, viewport: { width: 390, height: 800 } });
  const page = await context.newPage();
  const { view } = await open(page, info);
  await page.touchscreen.tap(...(await at(view, 1010, "CLK")));
  expect((await cursors(view)).a).toBe(1010);
  const client = await context.newCDPSession(page);
  const swipe = async (from: [number, number], to: [number, number]) => {
    const points = (x: number, y: number) => [{ x, y }];
    await client.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: points(...from) });
    for (let i = 1; i <= 6; i++) await client.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: points(from[0] + ((to[0] - from[0]) * i) / 6, from[1]) });
    await client.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  };
  const [flag, from, to] = [await flagAt(view, "a"), await at(view, 1010, "axis"), await at(view, 1020, "axis")];
  await swipe(flag, [flag[0] + to[0] - from[0], flag[1]]);
  expect((await cursors(view)).a).toBe(1020);
  const before = await shown(view);
  const rule = await at(view, 1020, "CLK");
  await swipe(rule, [rule[0] - 60, rule[1]]);
  expect((await cursors(view)).a).toBe(1020);
  expect((await shown(view)).start).toBeGreaterThan(before.start);
  await context.close();
});

test("a cursor out of sight leaves its flag at that edge, which a press brings it into sight by, and a drag takes it from", async ({ page }, info) => {
  const { view } = await open(page, info, [900, 1900]);
  await page.mouse.click(...(await at(view, 1000, "CLK")));
  await page.mouse.click(...(await at(view, 1800, "CLK")));
  await expect(view.locator('[part="cursor-tools"] .apart')).toHaveText(/^Δ \d{3}\sµs$/);
  await view.evaluate((v) => (v as View).setWindow(1100, 2100));
  await settled(view);
  const [flag, strip] = [(await view.locator("[data-cursor=a]").boundingBox())!, (await view.locator(".strip").boundingBox())!];
  expect(Math.abs(flag.x - strip.x)).toBeLessThan(1);
  const { b } = await cursors(view);
  // Dragged, it comes from the edge it stands at rather than from where the cursor is.
  await drag(page, await flagAt(view, "a"), [(await flagAt(view, "a"))[0] + (await at(view, 1400, "axis"))[0] - strip.x, flag.y + 8]);
  const { a } = await cursors(view);
  expect(Math.abs(a! - 1400)).toBeLessThanOrEqual(3);
  expect((await cursors(view)).b).toBe(b);
  await view.evaluate((v) => (v as View).setWindow(3000, 4000));
  await settled(view);
  await page.mouse.click(...(await flagAt(view, "b")));
  await settled(view);
  const w = await shown(view);
  expect(Math.abs((w.start + w.end) / 2 - b!)).toBeLessThan(2);
  expect(await cursors(view)).toEqual({ a, b });
});

test("on the narrowest phone both flags show their times whole, side by side", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 800 });
  // Margins that leave two times of nine figures no room at their full size in this page's font.
  await page.goto("/e2e/pages/view.html?open&editor&window=377000000%20377150000&style=margin:0%2024px");
  const view = page.locator("#v");
  await settled(view);
  const box = (await view.locator(".strip").boundingBox())!;
  const plot = (await view.locator(".plot").boundingBox())!;
  for (const at of [0.45, 0.55]) await page.mouse.click(box.x + box.width * at, plot.y + 110);
  await expect(view.locator("[data-cursor=b]")).toBeVisible();
  const flags = await view.evaluate((v) =>
    ["a", "b"].map((which) => {
      const flag = v.shadowRoot!.querySelector(`[data-cursor=${which}]`)!;
      const { left, right } = flag.getBoundingClientRect();
      const time = flag.querySelector("input")!;
      return { said: time.value, cut: time.scrollWidth - time.clientWidth, left, right };
    }));
  for (const f of flags) expect(f.cut, `${f.said} is cut`).toBeLessThanOrEqual(0);
  const [first, last] = flags.sort((p, q) => p.left - q.left);
  expect(last.left).toBeGreaterThanOrEqual(first.right);
  expect(first.left).toBeGreaterThanOrEqual(box.x - 1);
  expect(last.right).toBeLessThanOrEqual(box.x + box.width + 1);
});
