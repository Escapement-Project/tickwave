// Persistence views (ANNOTATIONS.md, "Persistence") in a view of fixtures/persistence.bundle.tickwave,
// swd-long with three tables bundled: `clock`, both lines about each SWCLK rise; `data`, SWCLK about
// each SWDIO edge; and `transfers`, SWDIO about each decoded transfer. The attribute set, changed and
// removed; the key and the plot's name as the fold grows; the height kept; the pointer's reading;
// the keys, the mouse and two fingers; and an id the sidecar doesn't have. Then
// fixtures/persistence-analog.bundle.tickwave's analog row, its value scale, and an annotation's
// kind as an anchor, and fixtures/persistence.annotations.toml, a host's sidecar: spans its
// annotations and aliases name, a paint filter, a table the decode refuses, and a grid past the
// most a fold counts at the page's pixel ratio.

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { rowNames } from "./rows.ts";

const BUNDLE = "fixtures/persistence.bundle.tickwave";

test.skip(!existsSync(resolve(import.meta.dirname, "..", BUNDLE)), "needs target/release/tickwave: scripts/generate.ts writes the fixture with it");

type View = HTMLElement & {
  settled(): Promise<void>;
  persistence: string | null;
  readonly persistences: { id: string; label: string }[];
  readonly window: { start: number; end: number };
  readonly cursors: { a: number | null; b: number | null };
  readonly selection: { start: number; end: number } | null;
};

interface Seen {
  events: { id: string | null; folded: number[]; total: (number | null)[]; complete: boolean }[];
  /** Each text the key's first line showed, and its words' width then, CSS px. */
  keys: { text: string; width: number }[];
  errors: string[];
  windows: number;
  cursors: number;
}

async function open(page: Page, query = ""): Promise<Locator> {
  await page.goto(`/e2e/pages/view.html?open&src=${BUNDLE}${query}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as View).settled());
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(3);
  // What the view says from here on, the key's words, in full on hover, each time they change.
  await view.evaluate((v) => {
    const seen: Seen = { events: [], keys: [], errors: [], windows: 0, cursors: 0 };
    (window as unknown as { seen: Seen }).seen = seen;
    v.addEventListener("tickwave-persistence", (e) => seen.events.push((e as CustomEvent).detail));
    v.addEventListener("tickwave-error", (e) => seen.errors.push((e as CustomEvent).detail.message));
    v.addEventListener("tickwave-window", () => seen.windows++);
    v.addEventListener("tickwave-cursor", () => seen.cursors++);
    const root = v.shadowRoot!;
    new MutationObserver(() => {
      const words = root.querySelector(".persistence .key .counted");
      if (!words) return;
      const text = (words.parentElement as HTMLElement).title;
      const last = seen.keys[seen.keys.length - 1];
      if (last?.text !== text) seen.keys.push({ text, width: words.getBoundingClientRect().width });
    }).observe(root, { childList: true, subtree: true, characterData: true, attributeFilter: ["title"] });
  });
  return view;
}

const seen = (page: Page) => page.evaluate(() => (window as unknown as { seen: Seen }).seen);

/** The view's height and that of the box its rows scroll in, CSS px. */
const heights = (view: Locator) =>
  view.evaluate((v) => [v.getBoundingClientRect().height, v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect().height]);

/** What the persistence view's canvas draws, as a hash of its pixels. */
function drawn(view: Locator): Promise<number> {
  return view.evaluate((v) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence > canvas")!;
    const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
    let h = 0;
    for (let i = 0; i < data.length; i++) h = (Math.imul(h, 31) + data[i]) | 0;
    return h;
  });
}

/** Pixels the persistence view's canvas draws over its plot, between its names column and its
 * right edge, under the line over its rows. */
function shaded(view: Locator): Promise<number> {
  return view.evaluate((v) => {
    const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence > canvas")!;
    const s = canvas.width / canvas.clientWidth;
    const [x0, x1] = [Math.round(canvas.width * 0.35), Math.round(canvas.width - 12 * s)];
    const y0 = Math.round((v.shadowRoot!.querySelector(".folds")!.getBoundingClientRect().bottom - canvas.getBoundingClientRect().top) * s);
    const { data } = canvas.getContext("2d")!.getImageData(x0, y0, x1 - x0, canvas.height - y0);
    let n = 0;
    for (let o = 3; o < data.length; o += 4) if (data[o] > 0) n++;
    return n;
  });
}

test("the plot's name says where a fold stands as it starts and as it ends, while the key counts on screen", async ({ page }) => {
  const view = await open(page);
  // Each name the plot takes, a change at a time.
  await view.evaluate((v) => {
    const plot = v.shadowRoot!.querySelector('[part="plot"]')!;
    const names: string[] = [];
    (window as unknown as { names: string[] }).names = names;
    new MutationObserver(() => {
      const name = plot.getAttribute("aria-label") ?? "";
      if (names[names.length - 1] !== name) names.push(name);
    }).observe(plot, { attributes: true, attributeFilter: ["aria-label"] });
  });
  await view.evaluate((v) => v.setAttribute("persistence", "clock"));
  await view.evaluate((v) => (v as View).settled());
  const names = await page.evaluate(() => (window as unknown as { names: string[] }).names);
  // Beside those, on a slow machine, that it waits for the recording.
  const persisting = names.filter((n) => n.startsWith("Persistence view of") && !n.includes(", reading the recording. "));
  expect(persisting, JSON.stringify(persisting)).toHaveLength(2);
  expect(persisting[1]).toMatch(/, share of [\d,]+ occurrences\. /);
  const keys = (await seen(page)).keys.map((k) => k.text);
  expect(keys.filter((k) => k.includes(" so far")).length, JSON.stringify(keys)).toBeGreaterThan(1);
});

test("a view shows a persistence table in its plot's place, its key counting in place as the fold grows, and the timeline back as it was once the attribute goes", async ({ page }) => {
  const view = await open(page, "&editor");
  // As tall as the table's least: its decoder is open.
  await expect(view.getByRole("button", { name: /^The rows of/ })).toHaveAttribute("aria-expanded", "true");
  await view.evaluate((v) => (v as View).settled());
  const before = await heights(view);
  const window = await view.evaluate((v) => (v as View).window);
  const plot = view.locator('[part="plot"]');
  const timeline = await plot.getAttribute("aria-label");

  await view.evaluate((v) => v.setAttribute("persistence", "clock"));
  await view.evaluate((v) => (v as View).settled());
  let s = await seen(page);
  expect(s.events[0]).toEqual({ id: "clock", folded: [0], total: [null], complete: false });
  const done = s.events[s.events.length - 1];
  expect(done.id).toBe("clock");
  expect(done.complete).toBe(true);
  const n = done.folded[0];
  // 2,000 pairs of reads and the writes before them: tens of thousands of clocks.
  expect(n).toBeGreaterThan(100_000);
  expect(done.total).toEqual([n]);
  const all = n.toLocaleString("en-US");
  expect(s.keys[s.keys.length - 1].text).toBe(`share of ${all} occurrences`);
  await expect(view.locator(".key .counted > span").first()).toHaveText(all);
  // It grew: the key counted some of them before all, and once it knew how many, held its width.
  const growing = s.keys.filter((k) => k.text.endsWith(` so far, of ${all}`));
  expect(growing.length, JSON.stringify(s.keys)).toBeGreaterThan(0);
  const known = s.keys.slice(s.keys.indexOf(growing[0]));
  expect(new Set(known.map((k) => k.width)).size, JSON.stringify(known)).toBe(1);
  expect(await heights(view)).toEqual(before);
  expect(await shaded(view)).toBeGreaterThan(500);
  // The button for the whole says what Home fits here, and the plot's name says it in its words.
  const whole = view.locator(".whole");
  await expect(whole).toHaveAccessibleName("Fit the window around each occurrence");
  await expect(plot).toHaveAttribute("aria-label", /Home fits the window around each occurrence;/);
  // The plot names the table and says its key.
  expect(await plot.getAttribute("aria-label")).toMatch(new RegExp(`^Persistence view of Both lines about each SWCLK rise, share of ${all} occurrences\\. Left and right arrows pan`));
  // The timeline's parts are hidden, the readout in the place of what adds a row; the foot stays,
  // the way back.
  expect(await view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".plot > canvas")!).visibility)).toBe("hidden");
  await expect(view.locator('[part~="add-row"]')).toBeHidden();
  await expect(view.locator('[part~="foot"]')).toBeVisible();

  await view.evaluate((v) => ((v as View).persistence = "data"));
  await view.evaluate((v) => (v as View).settled());
  s = await seen(page);
  expect(s.events.filter((e) => e.id === "data").map((e) => e.complete)).toEqual([false, true]);
  const data = s.events[s.events.length - 1].folded[0];
  expect(data).toBeGreaterThan(1000);
  expect(s.keys[s.keys.length - 1].text).toBe(`share of ${data.toLocaleString("en-US")} occurrences`);
  expect(await heights(view)).toEqual(before);

  await view.evaluate((v) => v.removeAttribute("persistence"));
  await expect.poll(async () => (await seen(page)).events.at(-1)?.id, { timeout: 5000 }).toBeNull();
  await view.evaluate((v) => (v as View).settled());
  expect(await heights(view)).toEqual(before);
  expect(await view.evaluate((v) => (v as View).window)).toEqual(window);
  await expect(view.locator(".folds")).toBeHidden();
  expect(await plot.getAttribute("aria-label")).toBe(timeline);
  await expect(whole).toHaveAccessibleName("The whole capture");
  expect(await view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".plot > canvas")!).visibility)).toBe("visible");
  expect((await seen(page)).errors).toEqual([]);
});

test("a persistence view keeps its height while the page changes the timeline under it, and the timeline is as high as its rows once it goes", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&src=fixtures/persistence-analog.bundle.tickwave&persistence=load");
  const view = page.locator("#v");
  await expect(view.locator(".plot.persisting")).toBeVisible({ timeout: 20_000 });
  await view.evaluate((v) => (v as View).settled());
  const held = await heights(view);
  // One row of its several: the timeline lays itself out again under the persistence view, in its height.
  await view.evaluate((v) => v.setAttribute("channels", "EN"));
  await view.evaluate((v) => (v as View).settled());
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  expect(await heights(view)).toEqual(held);
  await view.evaluate((v) => v.removeAttribute("persistence"));
  await view.evaluate((v) => (v as View).settled());
  const [whole, plot] = await heights(view);
  expect(whole).toBeLessThan(held[0] - 40);
  expect(plot).toBe(await view.locator(".drawing").evaluate((c) => c.getBoundingClientRect().height));
  expect(await rowNames(view)).toEqual(["EN"]);
});

test("in a view the page gives a height, a persistence view fills it, and follows it", async ({ page }) => {
  const view = await open(page);
  const high = (px: number) => view.evaluate((v, h) => void ((v as HTMLElement).style.height = `${h}px`), px);
  const canvas = view.locator(".persistence > canvas");
  const box = view.locator(".plot");
  const height = async (of: Locator) => (await of.boundingBox())!.height;
  // Not a whole number of pixels, as a share of a window seldom is.
  await high(600.6);
  await view.evaluate((v) => v.setAttribute("persistence", "data"));
  await view.evaluate((v) => (v as View).settled());
  for (const px of [600.6, 420.3, 520.5]) {
    await high(px);
    await expect.poll(() => height(box)).toBeLessThan(px);
    // A change of less than a pixel lays nothing out again.
    await expect.poll(async () => Math.abs((await height(box)) - (await height(canvas)))).toBeLessThanOrEqual(1);
    expect(await height(box)).toBeGreaterThan(px - 180 - (await height(view.locator(".over"))));
  }
});

test("a view lists its sidecar's persistence tables, and an id it doesn't have says so and leaves the timeline", async ({ page }) => {
  const view = await open(page);
  expect(await view.evaluate((v) => (v as View).persistences)).toEqual([
    { id: "clock", label: "Both lines about each SWCLK rise" },
    { id: "data", label: "SWCLK" },
    { id: "transfers", label: "SWDIO" },
  ]);
  await view.evaluate((v) => v.setAttribute("persistence", "nope"));
  const said = 'persistence "nope": the sidecar has no [[persistence]] table "nope"';
  await expect.poll(async () => (await seen(page)).errors).toEqual([said]);
  await expect(view.locator('[part="notice"]')).toHaveText(said);
  expect(await view.evaluate((v) => v.shadowRoot!.querySelector(".plot")!.classList.contains("persisting"))).toBe(false);
  expect((await seen(page)).events).toEqual([]);
});

test("a persistence view zooms and pans inside its table's window, places cursors from the anchor, and reads the pointer's pixel, telling the timeline nothing", async ({ page }) => {
  const view = await open(page);
  const timeline = await view.evaluate((v) => [(v as View).window, (v as View).cursors]);
  await view.evaluate((v) => v.setAttribute("persistence", "data"));
  await view.evaluate((v) => (v as View).settled());
  const whole = await drawn(view);
  const plot = view.locator('[part="plot"]');
  await plot.focus();
  // Out from the whole window: it stays the whole.
  await page.keyboard.press("ArrowDown");
  await view.evaluate((v) => (v as View).settled());
  expect(await drawn(view)).toBe(whole);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await view.evaluate((v) => (v as View).settled());
  const zoomed = await drawn(view);
  expect(zoomed).not.toBe(whole);
  await page.keyboard.press("ArrowRight");
  await view.evaluate((v) => (v as View).settled());
  expect(await drawn(view)).not.toBe(zoomed);
  await page.keyboard.press("Enter");
  await expect(time(view, "a")).toHaveValue(/^[+−]?[\d.]+\s[nµm]?s$/);
  await page.keyboard.press("Escape");
  await expect(time(view, "a")).toBeHidden();
  await page.keyboard.press("Home");
  await view.evaluate((v) => (v as View).settled());
  expect(await drawn(view)).toBe(whole);
  // The fold and the timeline announce none of that: the table's fold was announced once.
  expect((await seen(page)).events.map((e) => e.complete)).toEqual([false, true]);
  // Halfway down SWCLK's row, on the last column its edges shade, from the plot's right, clear of
  // the anchor's rule: an edge is a device pixel wide, so one at a whole CSS pixel, where a pointer
  // lands in every browser.
  const box = (await view.locator(".persistence > canvas").boundingBox())!;
  const band = await view.evaluate((v) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence > canvas")!;
    const s = c.width / c.clientWidth;
    const { data, width, height } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
    const y = Math.round(height * 0.7);
    for (let x = Math.round(width * 0.97); x > width * 0.7; x--) if (x % s === 0 && data[4 * (y * width + x) + 3] > 0) return { x: x / s, y: Math.round(y / s) };
    return null;
  });
  expect(band).not.toBeNull();
  await page.mouse.move(box.x + band!.x, box.y + band!.y);
  await expect(view.locator(".persistence .reading")).toBeVisible();
  await expect(view.locator(".persistence .reading")).toContainText(/^\+[\d.]+\sns from the anchor · [1-9][\d,]* of [\d,]+ occurrences, [\d.]+\s%$/);
  expect(await view.evaluate((v) => [(v as View).window, (v as View).cursors])).toEqual(timeline);
  const s = await seen(page);
  expect([s.windows, s.cursors]).toEqual([0, 0]);
});

/** Where to point in the persistence view's canvas, in page pixels: `x` a share of the plot from
 * the names column's edge to its right, in the middle of the first row, or on the time axis. */
async function at(view: Locator, x: number, where: "row" | "axis"): Promise<{ x: number; y: number }> {
  const box = (await view.locator(".persistence > canvas").boundingBox())!;
  // The plot from 35 % of the canvas to 10 px short of its right; the axis its top 24 px, and the
  // cursors' flags at its foot.
  const px = box.x + box.width * 0.35 + (box.width * 0.65 - 10) * x;
  return { x: px, y: where === "axis" ? box.y + 6 : box.y + box.height * 0.6 };
}

/** The time a cursor's flag gives. */
const time = (view: Locator, which: "a" | "b") => view.locator(`[data-cursor=${which}] input`);
/** The time between the two, beside their flags. */
const apart = (view: Locator) => view.locator(".apart");

/** `got` within `by` of `want`. */
function near(got: number, want: number, by: number): void {
  expect(Math.abs(got - want), `${got} against ${want}`).toBeLessThanOrEqual(by);
}

/** A time a flag gives, in ns, the recording's tick. */
function ns(said: string): number {
  const m = /^([+−]?)([\d.,]+)\s([pnµm]?)s$/.exec(said);
  if (!m) throw new Error(`no time in ${JSON.stringify(said)}`);
  const per: Record<string, number> = { p: 1e-3, n: 1, µ: 1e3, m: 1e6, "": 1e9 };
  return (m[1] === "−" ? -1 : 1) * parseFloat(m[2].replaceAll(",", "")) * per[m[3]];
}

/** The times from the anchor at a tenth and nine tenths of the way across the plot, as cursors
 * placed there read them, in ns; the cursors cleared after. */
async function shownAt(page: Page, view: Locator): Promise<[number, number]> {
  await expect(time(view, "a")).toBeHidden();
  const [a, b] = [await at(view, 0.1, "row"), await at(view, 0.9, "row")];
  await page.mouse.click(a.x, a.y);
  await page.mouse.click(b.x, b.y);
  await expect(time(view, "b")).toBeVisible();
  const read = [ns(await time(view, "a").inputValue()), ns(await time(view, "b").inputValue())] as const;
  await page.keyboard.press("Escape");
  await expect(time(view, "a")).toBeHidden();
  return [...read];
}

test('under wheel="zoom" the plain wheel zooms a persistence view with no click first', async ({ page }) => {
  const view = await open(page);
  await view.evaluate((v) => v.setAttribute("persistence", "data"));
  await view.evaluate((v) => (v as View).settled());
  const whole = await drawn(view);
  const middle = await at(view, 0.5, "row");
  await page.mouse.move(middle.x, middle.y);
  await page.mouse.wheel(0, -300);
  await expect(view.locator(".hint")).toHaveClass(/shown/);
  expect(await drawn(view)).toBe(whole);
  await view.evaluate((v) => v.setAttribute("wheel", "zoom"));
  await page.mouse.wheel(0, -300);
  await expect.poll(() => drawn(view)).not.toBe(whole);
});

test("a persistence view's mouse: the wheel zooms and pans, a drag pans, a drag on the axis or a Shift-drag sets A and B, a click places a cursor and Shift+Enter places B", async ({ page }) => {
  const view = await open(page);
  const timeline = await view.evaluate((v) => [(v as View).window, (v as View).cursors, (v as View).selection]);
  await view.evaluate((v) => v.setAttribute("persistence", "data"));
  await view.evaluate((v) => (v as View).settled());
  const whole = await drawn(view);
  const settled = () => view.evaluate((v) => (v as View).settled());

  const [w0, w1] = await shownAt(page, view);

  // Ctrl and the wheel zoom in about the pointer, which keeps its time; the wheel sideways pans
  // later.
  const middle = await at(view, 0.5, "row");
  await page.mouse.move(middle.x, middle.y);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -300);
  await page.keyboard.up("Control");
  // A wheel's event comes after the call returns: once it has drawn, the refold waits.
  await expect.poll(() => drawn(view)).not.toBe(whole);
  await settled();
  const zoomed = await drawn(view);
  // A wheel's step is the browser's: Chromium's is smaller than Firefox's. 300 px zooms in by
  // e^-1.2 at most.
  const [z0, z1] = await shownAt(page, view);
  expect((z1 - z0) / (w1 - w0)).toBeGreaterThan(Math.exp(-1.2) - 0.01);
  expect((z1 - z0) / (w1 - w0)).toBeLessThan(0.8);
  near((z0 + z1) / 2, (w0 + w1) / 2, 2);
  await page.mouse.move(middle.x, middle.y);
  await page.mouse.wheel(300, 0);
  await expect.poll(() => drawn(view)).not.toBe(zoomed);
  await settled();
  const panned = await drawn(view);
  const [p0, p1] = await shownAt(page, view);
  near(p1 - p0, z1 - z0, 2);
  expect(p0).toBeGreaterThan(z0);

  // A drag along a row to the left pans later, as far as it went, and places no cursor.
  await page.mouse.move(middle.x, middle.y);
  await page.mouse.down();
  await page.mouse.move(middle.x - 120, middle.y, { steps: 6 });
  await page.mouse.up();
  await settled();
  expect(await drawn(view)).not.toBe(panned);
  await expect(time(view, "a")).toBeHidden();
  const [d0, d1] = await shownAt(page, view);
  near(d0 - p0, (120 / ((await at(view, 0.9, "row")).x - (await at(view, 0.1, "row")).x)) * (p1 - p0), 2);
  near(d1 - d0, p1 - p0, 2);

  // A drag along the axis sets A where it began and B where it ended, and so does a Shift-drag on a row.
  const marked = async () => {
    await expect(time(view, "b")).toBeVisible();
    return [ns(await time(view, "a").inputValue()), ns(await time(view, "b").inputValue())];
  };
  const [a0, a1] = [await at(view, 0.3, "axis"), await at(view, 0.6, "axis")];
  await page.mouse.move(a0.x, a0.y);
  await page.mouse.down();
  await page.mouse.move(a1.x, a1.y, { steps: 6 });
  await page.mouse.up();
  const byAxis = await marked();
  near(byAxis[1] - byAxis[0], ((d1 - d0) * 0.3) / 0.8, 2);
  await expect(apart(view)).toHaveText(new RegExp(`${byAxis[1] - byAxis[0]}\\sns$`));
  await page.keyboard.press("Escape");
  await expect(time(view, "a")).toBeHidden();
  const [r0, r1] = [await at(view, 0.2, "row"), await at(view, 0.4, "row")];
  await page.keyboard.down("Shift");
  await page.mouse.move(r0.x, r0.y);
  await page.mouse.down();
  await page.mouse.move(r1.x, r1.y, { steps: 6 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  const byShift = await marked();
  near(byShift[1] - byShift[0], ((d1 - d0) * 0.2) / 0.8, 2);
  expect(byShift[0]).toBeLessThan(byAxis[0]);
  await page.keyboard.press("Escape");

  // A click places A, a second B, with how far apart they are: either side of the plot's middle.
  const [c0, c1] = [await at(view, 0, "row"), await at(view, 0.9, "row")];
  await page.mouse.click(c0.x, c0.y);
  await expect(time(view, "a")).toBeVisible();
  await expect(time(view, "b")).toBeHidden();
  await page.mouse.click(c1.x, c1.y);
  const [a, b] = await marked();

  // With both placed, Enter would start again at A; Shift+Enter moves B to the middle, between
  // them, A kept.
  await page.keyboard.press("Shift+Enter");
  await expect.poll(async () => (await marked())[1]).not.toBe(b);
  const [a2, b2] = await marked();
  expect(a2).toBe(a);
  expect(b2).toBeGreaterThan(a);
  expect(b2).toBeLessThan(b);
  await expect(apart(view)).toHaveText(new RegExp(`${b2 - a2}\\sns$`));

  // The button that fits undoes what the keys zoomed.
  await page.keyboard.press("Escape");
  await expect(time(view, "a")).toBeHidden();
  const before = await drawn(view);
  await view.locator(".plot").press("ArrowUp");
  await expect.poll(() => drawn(view)).not.toBe(before);
  await settled();
  await view.getByRole("button", { name: "Fit the window around each occurrence" }).click();
  await settled();
  expect(await drawn(view)).toBe(whole);

  // None of it touched the timeline, or told the page of it.
  expect(await view.evaluate((v) => [(v as View).window, (v as View).cursors, (v as View).selection])).toEqual(timeline);
  const s = await seen(page);
  expect([s.windows, s.cursors]).toEqual([0, 0]);
});

test.describe("a touch screen", () => {
  test.use({ hasTouch: true });

  test("a first tap on a persistence view says the next places B, in the timeline's words; a second and a click say nothing of it", async ({ page }) => {
    const view = await open(page);
    await view.evaluate((v) => v.setAttribute("persistence", "data"));
    await view.evaluate((v) => (v as View).settled());
    const hint = view.locator(".hint");
    const [a, b] = [await at(view, 0.4, "row"), await at(view, 0.6, "row")];
    await page.touchscreen.tap(a.x, a.y);
    await expect(time(view, "a")).toBeVisible();
    await expect(hint).toHaveText("Tap again to place B");
    await expect(hint).toHaveClass(/shown/);
    await page.touchscreen.tap(b.x, b.y);
    await expect(time(view, "b")).toBeVisible();
    await expect(hint).not.toHaveClass(/shown/);
    await page.keyboard.press("Escape");
    await expect(time(view, "a")).toBeHidden();
    await page.mouse.click(a.x, a.y);
    await expect(time(view, "a")).toBeVisible();
    await expect(hint).not.toHaveClass(/shown/);
  });

  test("two fingers spread on a persistence view zoom it in", async ({ page, browserName }) => {
    test.skip(browserName !== "chromium", "two touches are driven through Chromium's DevTools protocol");
    const view = await open(page);
    await view.evaluate((v) => v.setAttribute("persistence", "data"));
    await view.evaluate((v) => (v as View).settled());
    const whole = await drawn(view);
    const [w0, w1] = await shownAt(page, view);
    const [l, r] = [await at(view, 0.45, "row"), await at(view, 0.55, "row")];
    const cdp = await page.context().newCDPSession(page);
    const touch = (type: "touchStart" | "touchMove" | "touchEnd", spread: number) =>
      cdp.send("Input.dispatchTouchEvent", {
        type,
        touchPoints: type === "touchEnd" ? [] : [{ x: l.x - spread, y: l.y, id: 0 }, { x: r.x + spread, y: r.y, id: 1 }],
      });
    await touch("touchStart", 0);
    for (const spread of [20, 40, 60, 80]) await touch("touchMove", spread);
    await touch("touchEnd", 0);
    await view.evaluate((v) => (v as View).settled());
    expect(await drawn(view)).not.toBe(whole);
    // The fingers went from a tenth of the plot apart to that and 160 px: the span shown is as
    // much narrower, about the same middle.
    const [z0, z1] = await shownAt(page, view);
    const tenth = r.x - l.x;
    near((z1 - z0) / (w1 - w0), tenth / (tenth + 160), 0.02);
    near((z0 + z1) / 2, (w0 + w1) / 2, 3);
  });
});

test.describe("a screen of five device pixels a CSS pixel", () => {
  test.use({ viewport: { width: 4000, height: 900 }, deviceScaleFactor: 5 });

  test("a plot whose device pixels pass the most a fold counts folds at the largest pixel ratio under it, and reads the pointer's pixel on it", async ({ page }) => {
    // The host's sidecar's `times`: both lines about the rises in 70 µs, a few dozen, which fold
    // quickly at any width.
    await page.goto(`/e2e/pages/view.html?open&annotations=fixtures/persistence.annotations.toml&style=${encodeURIComponent("height: 640px")}`);
    const view = page.locator("#v");
    await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(6);
    await view.evaluate((v) => (v as View).settled());
    // The plot's box in device pixels, well past 2^24: the grid inside it, its names column and its
    // axis left out, would be refused at the page's ratio.
    const device = await view.evaluate((v) => {
      const b = v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect();
      return b.width * devicePixelRatio * (b.height * devicePixelRatio);
    });
    expect(device).toBeGreaterThan(1.5 * 2 ** 24);
    const said = await view.evaluate(async (v) => {
      const out = { errors: [] as string[], complete: false };
      v.addEventListener("tickwave-error", (e) => out.errors.push((e as CustomEvent).detail.message));
      v.addEventListener("tickwave-persistence", (e) => (out.complete ||= (e as CustomEvent).detail.complete));
      v.setAttribute("persistence", "times");
      await (v as View).settled();
      return out;
    });
    expect(said).toEqual({ errors: [], complete: true });
    expect(await shaded(view)).toBeGreaterThan(500);
    // The plot's last CSS pixels, at its right and just above its axis, inside SWDIO's row: a pixel
    // of the fold's grid at its own ratio, the last few columns and rows of it, where it ends short
    // of the page's ratio's grid. A grid pixel is a fifth of a CSS pixel at most, which a pointer
    // can't aim at: the reading's count there may be none.
    const box = (await view.locator(".persistence > canvas").boundingBox())!;
    await page.mouse.move(box.x + box.width - 13, box.y + box.height - 33);
    await expect(view.locator(".persistence .reading")).toContainText(/^\+2\.9\d\d\sµs from the anchor · [\d,]+ of 25 occurrences, /);
  });
});

test("a reading under the pointer that comes once the view shows another table is let go", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  // The answers to where the pointer is wait until the test lets them come.
  await page.addInitScript(() => {
    const w = window as unknown as { asked: number; release: () => void };
    w.asked = 0;
    const held = new Promise<void>((r) => (w.release = r));
    const Real = window.Worker;
    window.Worker = class extends Real {
      #held = new Set<number>();
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        this.addEventListener("message", (e: MessageEvent<{ id?: number }>) => {
          if (!this.#held.delete(e.data.id ?? -1)) return;
          e.stopImmediatePropagation();
          void held.then(() => this.dispatchEvent(new MessageEvent("message", { data: e.data })));
        });
      }
      override postMessage(m: { id: number; op: string }, transfer?: StructuredSerializeOptions | Transferable[]): void {
        if (m.op === "persistAt") {
          this.#held.add(m.id);
          w.asked++;
        }
        super.postMessage(m, transfer as Transferable[]);
      }
    };
  });
  await page.goto("/e2e/pages/view.html?open&annotations=fixtures/persistence.annotations.toml&persistence=times");
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(6);
  await view.evaluate((v) => (v as View).settled());
  // On the second trace, which "whole" doesn't have.
  const box = (await view.locator(".persistence > canvas").boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.55, box.y + box.height * 0.6);
  await expect.poll(() => page.evaluate(() => (window as unknown as { asked: number }).asked)).toBeGreaterThan(0);
  await view.evaluate((v) => {
    v.setAttribute("persistence", "whole");
    (window as unknown as { release: () => void }).release();
  });
  await view.evaluate((v) => (v as View).settled());
  expect(errors).toEqual([]);
});

test("a persistence view folds again at its plot's new width, and not when the window's height changes", async ({ page }) => {
  await page.addInitScript(() => {
    const ops: string[] = [];
    (window as unknown as { ops: string[] }).ops = ops;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      if (m && typeof m === "object" && "op" in m) ops.push(String((m as { op: unknown }).op));
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as Worker["postMessage"];
  });
  await page.setViewportSize({ width: 1000, height: 700 });
  const view = await open(page);
  await view.evaluate((v) => v.setAttribute("persistence", "data"));
  await view.evaluate((v) => (v as View).settled());
  const folds = () => page.evaluate(() => (window as unknown as { ops: string[] }).ops.filter((o) => o === "persist").length);
  expect(await folds()).toBe(1);
  await page.setViewportSize({ width: 1000, height: 500 });
  await view.evaluate((v) => (v as View).settled());
  expect(await folds()).toBe(1);
  const before = await drawn(view);
  await page.setViewportSize({ width: 800, height: 500 });
  await expect.poll(folds).toBe(2);
  await view.evaluate((v) => (v as View).settled());
  expect(await drawn(view)).not.toBe(before);
  expect(await shaded(view)).toBeGreaterThan(100);
});

test("a face turn shades the fold again in the new face's colours, with no refold", async ({ page }) => {
  await countOps(page);
  await page.goto("/e2e/pages/face.html");
  const view = page.locator("#v");
  await view.evaluate((v) => {
    v.setAttribute("src", "/fixtures/persistence.bundle.tickwave");
    v.setAttribute("persistence", "data");
    const events: unknown[] = [];
    (window as unknown as { events: unknown[] }).events = events;
    v.addEventListener("tickwave-persistence", (e) => events.push((e as CustomEvent).detail));
  });
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(3);
  await expect.poll(() => page.evaluate(() => (window as unknown as { events: { complete: boolean }[] }).events.some((e) => e.complete)), { timeout: 30_000 }).toBe(true);
  /** The opaque colour the most pixels of the persistence view's canvas take: its traces' ink. */
  const ink = () =>
    view.evaluate((v) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence > canvas")!;
      const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
      const seen = new Map<string, number>();
      for (let o = 0; o < data.length; o += 4) if (data[o + 3] === 255) seen.set(data.slice(o, o + 3).join(","), (seen.get(data.slice(o, o + 3).join(",")) ?? 0) + 1);
      return [...seen].sort((a, b) => b[1] - a[1])[0][0];
    });
  const day = await ink();
  const ops = () => page.evaluate(() => (window as unknown as { ops: string[] }).ops.filter((o) => o.startsWith("persist")));
  expect(await ops()).toEqual(["persist"]);
  await page.click("#faces");
  await expect.poll(ink, { timeout: 5000 }).not.toBe(day);
  // New colours, once, and the same fold.
  expect(await ops()).toEqual(["persist", "persistColours"]);
});

test("a table's analog traces share a row on their scale, its digital one a row of its own, and an annotation's kind anchors a fold", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/persistence-analog.bundle.tickwave");
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => (v as View).persistences), { timeout: 20_000 }).toEqual([
    { id: "rails", label: "V5 / V3 / EN / V1" },
    { id: "load", label: "The load" },
  ]);
  await view.evaluate((v) => (v as View).settled());
  const before = await heights(view);
  const events = await view.evaluate(async (v) => {
    const got: Seen["events"] = [];
    v.addEventListener("tickwave-persistence", (e) => got.push((e as CustomEvent).detail));
    for (const id of ["rails", "load"]) {
      v.setAttribute("persistence", id);
      await (v as View).settled();
    }
    return got;
  });
  // The rails about EN's one rise; the load's current and power about the one annotation of kind load.
  expect(events).toEqual([
    { id: "rails", folded: [0], total: [null], complete: false },
    { id: "rails", folded: [1], total: [1], complete: true },
    { id: "load", folded: [0], total: [null], complete: false },
    { id: "load", folded: [1], total: [1], complete: true },
  ]);
  await expect(view.locator(".key > span").first()).toHaveAttribute("title", "share of 1 occurrence");
  expect(await shaded(view)).toBeGreaterThan(500);
  expect(await heights(view)).toEqual(before);
});

/** Counts each request the page sends a worker, by its op, as `window.ops`. */
async function countOps(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const ops: string[] = [];
    (window as unknown as { ops: string[] }).ops = ops;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      if (m && typeof m === "object" && "op" in m) ops.push(String((m as { op: unknown }).op));
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as Worker["postMessage"];
  });
}

/** The folds the page has asked the worker for. */
const folds = (page: Page) => page.evaluate(() => (window as unknown as { ops: string[] }).ops.filter((o) => o === "persist").length);

/** What a scale's name says it shows, low to high, in its unit's base: "a V to b V". */
function values(label: string): [number, number] {
  const m = /, (−?[\d.,]+)\s([nµmk]?)[A-Z]\w* to (−?[\d.,]+)\s([nµmk]?)[A-Z]\w*\./.exec(label);
  if (!m) throw new Error(`no values in ${JSON.stringify(label)}`);
  const per: Record<string, number> = { n: 1e-9, µ: 1e-6, m: 1e-3, "": 1, k: 1e3 };
  const v = (n: string, p: string) => parseFloat(n.replace("−", "-").replaceAll(",", "")) * per[p];
  return [v(m[1], m[2]), v(m[3], m[4])];
}

test("a persistence view's analog row has a value scale: keys, the wheel, a drag and a double click move, zoom and fit it, each change folding again once it settles, and Home shows each trace's whole range with the whole window", async ({ page }) => {
  await countOps(page);
  await page.goto("/e2e/pages/view.html?open&src=fixtures/persistence-analog.bundle.tickwave");
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(2);
  await view.evaluate((v) => (v as View).settled());
  await view.evaluate((v) => {
    const errors: string[] = [];
    (window as unknown as { errors: string[] }).errors = errors;
    v.addEventListener("tickwave-error", (e) => errors.push((e as CustomEvent).detail.message));
  });
  await view.evaluate((v) => v.setAttribute("persistence", "rails"));
  await view.evaluate((v) => (v as View).settled());
  const scale = view.locator(".persistence .scale");
  await expect(scale).toHaveCount(1);
  await expect(scale).toBeVisible();
  const label = () => scale.getAttribute("aria-label") as Promise<string>;
  const settled = () => view.evaluate((v) => (v as View).settled());
  const whole = await label();
  expect(whole).toMatch(/^Scale of V5 \/ V3 \/ V1, .+ to .+\. Up and down move it, plus and minus zoom it, Enter fits it to what the fold shows, Home shows the whole range\.$/);
  const [lo, hi] = values(whole);
  const image = await drawn(view);
  expect(await folds(page)).toBe(1);
  // Home where it already shows the whole range: nothing to fold again.
  await scale.focus();
  await page.keyboard.press("Home");
  await settled();
  expect(await folds(page)).toBe(1);

  // Plus zooms in about the middle, and the fold goes again once the keys settle: once for two.
  await page.keyboard.press("+");
  await page.keyboard.press("+");
  await settled();
  const [z0, z1] = values(await label());
  near((z1 - z0) / (hi - lo), 1 / 1.6 ** 2, 0.005);
  near((z0 + z1) / 2, (lo + hi) / 2, 0.01);
  expect(await folds(page)).toBe(2);
  expect(await drawn(view)).not.toBe(image);
  // Up moves the trace up: the values shown move down, an eighth of the span.
  await page.keyboard.press("ArrowUp");
  await settled();
  const [u0, u1] = values(await label());
  near(u0 - z0, -(z1 - z0) / 8, 0.02);
  near(u1 - u0, z1 - z0, 0.02);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("-");
  await page.keyboard.press("-");
  await settled();
  near(values(await label())[0], lo, 0.02);
  near(values(await label())[1], hi, 0.02);
  expect(await folds(page)).toBe(4);
  // Home on the scale: the whole range, as it read.
  await page.keyboard.press("+");
  await page.keyboard.press("Home");
  await settled();
  expect(await label()).toBe(whole);
  expect(await drawn(view)).toBe(image);

  // Enter fits it to the values the fold shows the traces pass through, and so does a double
  // click, from the same fold.
  await page.keyboard.press("Enter");
  await settled();
  const fitted = await label();
  // The rails pass through less than the whole range's round steps: V1 above its foot, V5 below
  // its top.
  const [f0, f1] = values(fitted);
  expect(f0).toBeGreaterThan(lo + 0.1 * (hi - lo));
  expect(f1).toBeLessThan(hi - 0.1 * (hi - lo));
  await page.keyboard.press("Home");
  await settled();
  const box = (await scale.boundingBox())!;
  await page.mouse.dblclick(box.x + box.width / 2, box.y + box.height / 2);
  await settled();
  expect(await label()).toBe(fitted);
  // Zoomed in to V3 alone, Enter zooms back out to every rail: the fit takes the values over the
  // window, past the range shown.
  await page.keyboard.press("Home");
  for (let i = 0; i < 4; i++) await page.keyboard.press("+");
  await settled();
  const [n0, n1] = values(await label());
  expect(n0).toBeGreaterThan(f0);
  expect(n1).toBeLessThan(f1);
  await page.keyboard.press("Enter");
  await settled();
  expect(await label()).toBe(fitted);
  await page.keyboard.press("Home");
  await settled();

  // Ctrl and the wheel over it zoom about the pointer; a drag down moves the values up, folding
  // once, when it ends.
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -200);
  await page.keyboard.up("Control");
  await expect.poll(label).not.toBe(whole);
  await settled();
  // By e^-0.8 at most, as the browser's step goes.
  const [c0, c1] = values(await label());
  expect((c1 - c0) / (hi - lo)).toBeGreaterThan(Math.exp(-0.8) - 0.05);
  expect((c1 - c0) / (hi - lo)).toBeLessThan(0.8);
  const before = await folds(page);
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 + 20, { steps: 5 });
  expect(await folds(page)).toBe(before);
  await page.mouse.up();
  await settled();
  expect(await folds(page)).toBe(before + 1);
  const [g0, g1] = values(await label());
  expect(g0).toBeGreaterThan(c0);
  near(g1 - g0, c1 - c0, 0.02);

  // Home on the plot shows the whole range again with the whole window.
  await view.locator('[part="plot"]').focus();
  await page.keyboard.press("ArrowUp");
  await settled();
  expect(await drawn(view)).not.toBe(image);
  await page.keyboard.press("Home");
  await settled();
  expect(await label()).toBe(whole);
  expect(await drawn(view)).toBe(image);
  expect(await page.evaluate(() => (window as unknown as { errors: string[] }).errors)).toEqual([]);

  // Each trace on a scale of its own: the scale says each one's, and zooms each.
  await view.evaluate((v) => v.setAttribute("persistence", "load"));
  await settled();
  const own = await label();
  expect(own).toMatch(/^Scale of I \/ P, I .+ to .+, P .+ to .+\. Up/);
  await scale.focus();
  await page.keyboard.press("+");
  await settled();
  expect(await label()).not.toBe(own);
});

for (const table of ["rails", "load"]) {
  test(`a persistence view's plot keeps its left edge as its value scale zooms in and out, its marks' labels growing: ${table}`, async ({ page }) => {
    // "rails", on one scale, marks 1 V and 6 V whole, and labels of three figures zoomed in; "load",
    // each trace on its own, marks 150 mA and 400 mW whole, and −230 mA and −0.60 W zoomed out.
    await page.goto("/e2e/pages/view.html?open&src=fixtures/persistence-analog.bundle.tickwave");
    const view = page.locator("#v");
    const settled = () => view.evaluate((v) => (v as View).settled());
    await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(2);
    await settled();
    await view.evaluate((v, t) => v.setAttribute("persistence", t), table);
    await settled();
    // The scale lies over the names column, as wide as the plot is from the view's left.
    const scale = view.locator(".persistence .scale");
    const left = async () => (await scale.boundingBox())!.width;
    const whole = await left();
    await scale.focus();
    for (let i = 0; i < 4; i++) await page.keyboard.press("+");
    await settled();
    expect(await left(), "zoomed in").toBe(whole);
    for (let i = 0; i < 8; i++) await page.keyboard.press("-");
    await settled();
    expect(await left(), "zoomed out").toBe(whole);
  });
}

/** Records each text the page's canvases fill from here on, as a box in the canvas's CSS px: its
 * words, how it's aligned, and its left, right, top and bottom about its baseline. */
async function recordTexts(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const seen: { text: string; align: string; left: number; right: number; top: number; bottom: number }[] = [];
    (window as unknown as { texts: typeof seen }).texts = seen;
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, most?: number) {
      const m = this.measureText(text);
      const w = Math.min(m.width, most ?? Infinity);
      const left = this.textAlign === "right" || this.textAlign === "end" ? x - w : this.textAlign === "center" ? x - w / 2 : x;
      seen.push({ text, align: this.textAlign, left, right: left + w, top: y - m.actualBoundingBoxAscent, bottom: y + m.actualBoundingBoxDescent });
      return fill.call(this, text, x, y, most);
    };
  });
}

test("a persistence view's marks keep off its label and key in the names column as its value scale zooms in and out", async ({ page }) => {
  // Opened on "rails", the view lays it out at its rows' own height, the least the analog row's
  // names column needs, so the marks share lines with the label and the key. Zoomed in, it marks
  // 5.06 V and on to 3.558 V, wider than its whole range's 6 V, on the line its label takes;
  // zoomed out, 11.0 V.
  await recordTexts(page);
  await page.goto("/e2e/pages/view.html?open&src=fixtures/persistence-analog.bundle.tickwave&persistence=rails");
  const view = page.locator("#v");
  const settled = () => view.evaluate((v) => (v as View).settled());
  await expect(view.locator(".persistence .scale")).toBeVisible({ timeout: 20_000 });
  await settled();
  const scale = view.locator(".persistence .scale");
  const plotLeft = (await scale.boundingBox())!.width;
  await scale.focus();
  for (const [key, n] of [["+", 8], ["Home", 1], ["-", 6], ["ArrowUp", 4]] as const) {
    await page.evaluate(() => void ((window as unknown as { texts: unknown[] }).texts.length = 0));
    for (let i = 0; i < n; i++) await page.keyboard.press(key);
    await settled();
    type Box = { text: string; align: string; left: number; right: number; top: number; bottom: number };
    const texts = (await page.evaluate(() => (window as unknown as { texts: Box[] }).texts)).filter((t) => t.right <= plotLeft + 0.5);
    // The label and the key are set from the left; the marks from the right, against the plot.
    const left = texts.filter((t) => t.align === "left");
    const right = texts.filter((t) => t.align === "right");
    expect(right.length, `${key}: marks drawn`).toBeGreaterThan(0);
    for (const a of left) {
      for (const b of right) {
        const meet = a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
        expect(meet, `${key}: "${a.text}" ${JSON.stringify(a)} meets "${b.text}" ${JSON.stringify(b)}`).toBe(false);
      }
    }
  }
});

test.describe("a touch screen", () => {
  test.use({ hasTouch: true });

  test("two fingers spread on a persistence view's value scale zoom its values in", async ({ page, browserName }) => {
    test.skip(browserName !== "chromium", "two touches are driven through Chromium's DevTools protocol");
    await page.goto("/e2e/pages/view.html?open&src=fixtures/persistence-analog.bundle.tickwave");
    const view = page.locator("#v");
    await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(2);
    await view.evaluate((v) => v.setAttribute("persistence", "rails"));
    await view.evaluate((v) => (v as View).settled());
    const scale = view.locator(".persistence .scale");
    const [lo, hi] = values((await scale.getAttribute("aria-label"))!);
    const box = (await scale.boundingBox())!;
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    const cdp = await page.context().newCDPSession(page);
    const touch = (type: "touchStart" | "touchMove" | "touchEnd", spread: number) =>
      cdp.send("Input.dispatchTouchEvent", {
        type,
        touchPoints: type === "touchEnd" ? [] : [{ x, y: y - 5 - spread, id: 0 }, { x, y: y + 5 + spread, id: 1 }],
      });
    await touch("touchStart", 0);
    for (const spread of [5, 10, 15]) await touch("touchMove", spread);
    await touch("touchEnd", 0);
    await view.evaluate((v) => (v as View).settled());
    // From 10 px apart to 40: a quarter of the span.
    const [z0, z1] = values((await scale.getAttribute("aria-label"))!);
    near((z1 - z0) / (hi - lo), 0.25, 0.01);
  });
});

for (const when of ["folding", "folded"]) {
  test(`a change of the decode's settings while a table on decoded items is ${when} folds it again from the new decode, saying nothing failed`, async ({ page }) => {
    // SWD's transfers with a turnaround of 2, which this capture doesn't have: 5,319 of them, where
    // the capture's own 1 gives 4,003 (`tickwave decode` of swd-long).
    const view = await open(page);
    // Changed in the frame that says so, as a fold may be over by the next look from outside.
    const recipe = await view.evaluate(async (v, when) => {
      v.setAttribute("persistence", "transfers");
      const key = () => v.shadowRoot!.querySelector<HTMLElement>(".key > span")?.title ?? "";
      const all = () => key() === "share of 4,003 occurrences";
      // The worker's fold walking the decode: waiting on it, in the decode's own words, or counting
      // what it walked. "share of 0 so far" comes before the walk starts.
      const some = () => /^(waiting for the decode: .+|share of [1-9][\d,]* so far.*)$/.test(key());
      while (!(when === "folded" ? all() : some())) {
        if (when === "folding" && all()) throw new Error("it was folded before a frame said that it folds");
        await new Promise(requestAnimationFrame);
      }
      const shown = v as unknown as { recipe: string };
      const was = shown.recipe;
      shown.recipe = was.replace("[decode.settings]\n", "[decode.settings]\nturnaround = 2\n");
      return was;
    }, when);
    expect(recipe).toContain("[decode.settings]\n");
    const key = () => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLElement>(".key > span")?.title ?? null);
    await expect.poll(key, { timeout: 30_000 }).toBe("share of 5,319 occurrences");
    expect((await seen(page)).errors).toEqual([]);
  });
}

test("Home on the window a fold is folding leaves it to go on, and settled() waits for it", async ({ page }) => {
  await countOps(page);
  const view = await open(page);
  // `clock`'s fold takes long enough for a key to come while it runs: Home once it has started.
  const got = await view.evaluate(async (v) => {
    const seen = (window as unknown as { seen: Seen }).seen;
    const started = new Promise((r) => v.addEventListener("tickwave-persistence", r, { once: true }));
    v.setAttribute("persistence", "clock");
    await started;
    // Asked before the key: what it waits for is the fold, which the key leaves going.
    const settled = (v as View).settled();
    const plot = v.shadowRoot!.querySelector<HTMLElement>('[part="plot"]')!;
    plot.focus();
    plot.dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true, cancelable: true, composed: true }));
    const running = seen.events.at(-1)!.complete === false;
    await settled;
    return { running, last: seen.events.at(-1)! };
  });
  expect(got.running).toBe(true);
  expect(got.last.complete).toBe(true);
  expect(await folds(page)).toBe(1);
});

test("a host's sidecar gives its tables: a span its annotation or its alias names, a paint filter on a decoded role, and a table the decode refuses, said in the key and the notice", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&annotations=fixtures/persistence.annotations.toml");
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.map((t) => t.id)), { timeout: 20_000 }).toEqual(["times", "hand", "alias", "target", "whole", "kind"]);
  await view.evaluate((v) => (v as View).settled());
  const folded = await view.evaluate(async (v) => {
    const out: Record<string, number[]> = {};
    v.addEventListener("tickwave-persistence", (e) => {
      const d = (e as CustomEvent).detail;
      if (d.complete) out[d.id] = d.folded;
    });
    for (const id of ["times", "hand", "alias", "target", "whole"]) {
      v.setAttribute("persistence", id);
      await (v as View).settled();
    }
    return out;
  });
  // The hand-written annotation spans the same times; the alias is one transfer.
  expect(folded.hand).toEqual(folded.times);
  expect(folded.times[0]).toBeGreaterThan(10);
  expect(folded.alias).toEqual([1]);
  // The decoded role paints some of the rises, not all.
  expect(folded.target[0]).toBeGreaterThan(0);
  expect(folded.target[0]).toBeLessThan(folded.whole[0]);

  const errors: string[] = [];
  await page.exposeFunction("said", (m: string) => errors.push(m));
  await view.evaluate((v) => v.addEventListener("tickwave-error", (e) => (window as unknown as { said(m: string): void }).said((e as CustomEvent).detail.message)));
  await view.evaluate((v) => v.setAttribute("persistence", "kind"));
  await view.evaluate((v) => (v as View).settled());
  const why = 'anchor "swd/transfr": decoder swd declares no kind "transfr"';
  await expect(view.locator(".key > span").first()).toHaveAttribute("title", why);
  await expect.poll(() => errors).toEqual([`persistence "kind": ${why}`]);
  await expect(view.locator('[part="notice"]')).toContainText(why);
});

test("the view tells its persistence views once its sidecar is read, none included, and again whenever an id, a label or their order changes, a failed read leaving none", async ({ page }) => {
  type Told = { detail: { id: string; label: string }[]; property: { id: string; label: string }[] };
  await page.addInitScript(() => {
    const w = window as unknown as { told: Told[]; folds: number };
    [w.told, w.folds] = [[], 0];
    document.addEventListener("tickwave-persistences", (e) => {
      w.told.push({ detail: (e as CustomEvent).detail.persistences, property: (e.target as View).persistences });
    });
    document.addEventListener("tickwave-persistence", (e) => {
      if ((e as CustomEvent).detail.complete) w.folds++;
    });
  });
  const told = () => page.evaluate(() => (window as unknown as { told: Told[] }).told);
  const view = page.locator("#v");
  const settled = () => view.evaluate((v) => (v as View).settled());

  // No sidecar: told once, with none.
  await page.goto("/e2e/pages/view.html?open");
  await settled();
  await expect.poll(told).toEqual([{ detail: [], property: [] }]);

  await page.goto("/e2e/pages/view.html?open&annotations=fixtures/persistence.annotations.toml");
  await settled();
  await expect.poll(async () => (await told()).length).toBe(1);
  const ids = ["times", "hand", "alias", "target", "whole", "kind"];
  expect((await told())[0].detail.map((t) => t.id)).toEqual(ids);

  // A table's window changed, which the shown fold folds again for: not told.
  const text = readFileSync(resolve(import.meta.dirname, "..", "fixtures/persistence.annotations.toml"), "utf8");
  const give = (t: string) => view.evaluate((v, t) => ((v as unknown as { annotationsText: string }).annotationsText = t), t);
  await view.evaluate((v) => v.setAttribute("persistence", "times"));
  await expect.poll(() => page.evaluate(() => (window as unknown as { folds: number }).folds)).toBe(1);
  const wider = text.replace('id = "times"\nanchor = "SWCLK:rise"\naround = "-1us..3us"', 'id = "times"\nanchor = "SWCLK:rise"\naround = "-2us..3us"');
  expect(wider).not.toBe(text);
  await give(wider);
  await expect.poll(() => page.evaluate(() => (window as unknown as { folds: number }).folds)).toBe(2);
  expect(await told()).toHaveLength(1);

  // A label given, a table dropped, a channel's shown name in the labels, and a sidecar that no
  // longer reads: each told once.
  const labelled = wider.replace('id = "times"\n', 'id = "times"\nlabel = "Rises"\n');
  await give(labelled);
  await expect.poll(async () => (await told()).length).toBe(2);
  expect((await told())[1].detail[0]).toEqual({ id: "times", label: "Rises" });
  const dropped = labelled.replace(/\[\[persistence\]\]\nid = "hand"\n[\s\S]*?(?=\[\[persistence\]\])/, "");
  expect(dropped).not.toContain('id = "hand"');
  await give(dropped);
  await expect.poll(async () => (await told()).length).toBe(3);
  expect((await told())[2].detail.map((t) => t.id)).toEqual(ids.filter((id) => id !== "hand"));
  await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { SWCLK: "Clock" }));
  await expect.poll(async () => (await told()).length).toBe(4);
  expect((await told())[3].detail.find((t) => t.id === "whole")).toEqual({ id: "whole", label: "Clock" });
  await give("format = [[[");
  await expect.poll(async () => (await told()).length).toBe(5);
  expect((await told())[4].detail).toEqual([]);
  // Another recording, with no sidecar: its first read is told, though the list was empty before.
  await view.evaluate((v) => {
    (v as unknown as { annotationsText: string | null }).annotationsText = null;
    v.removeAttribute("annotations");
    v.setAttribute("src", "../../fixtures/swd50-cut.tickwave");
  });
  await expect.poll(async () => (await told()).length).toBe(6);
  expect((await told())[5].detail).toEqual([]);
  // The property holds each list as it is told.
  for (const t of await told()) expect(t.property).toEqual(t.detail);
});

test("a view given another src while a table's first fold is under way shows the table again from the new recording, with no error", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { problems: string[] };
    w.problems = [];
    addEventListener("error", (e) => w.problems.push(`page: ${e.message}`));
    document.addEventListener("tickwave-error", (e) => w.problems.push((e as CustomEvent).detail.message));
    let moved = false;
    document.addEventListener("tickwave-persistences", (e) => {
      if (moved) return;
      moved = true;
      const v = e.target as HTMLElement;
      v.setAttribute("src", `${v.getAttribute("src")}?tag=again`);
      // After the update the src queued, before the new recording is in: the palette changes.
      void Promise.resolve().then(() => v.setAttribute("series", "verge"));
    });
  });
  await page.goto("/e2e/pages/view.html?open&src=fixtures/persistence-analog.bundle.tickwave&persistence=load");
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.getAttribute("src"))).toContain("tag=again");
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(2);
  await view.evaluate((v) => (v as View).settled());
  await expect(view.locator(".persistence")).toBeVisible();
  await expect(view.locator(".key > span").first()).toHaveAttribute("title", /^share of [\d,]+ occurrences?$/);
  expect(await page.evaluate(() => (window as unknown as { problems: string[] }).problems)).toEqual([]);
  // Another src once the fold is complete: the key counts none until the new recording's fold.
  const meanwhile = await view.evaluate(async (v) => {
    v.setAttribute("src", `${v.getAttribute("src")}x`);
    // After the update the attribute queued, before anything is read.
    await Promise.resolve();
    return v.shadowRoot!.querySelector<HTMLElement>(".key > span")!.title;
  });
  expect(meanwhile).toBe("share of 0 so far");
  await expect(view.locator(".key > span").first()).toHaveAttribute("title", /^share of [\d,]+ occurrences?$/);
});

test("a shaped view's persistence view refuses while a channel is moved or trimmed, said in the key and the notice and folding nothing; folds as before once none is; and one folding as a channel is shaped turns to the refusal", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&shaping&src=${BUNDLE}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => (v as View).persistences.length), { timeout: 20_000 }).toBe(3);
  await view.evaluate((v) => (v as View).settled());
  const errors: string[] = [];
  await page.exposeFunction("said", (m: string) => errors.push(m));
  await view.evaluate((v) => v.addEventListener("tickwave-error", (e) => (window as unknown as { said(m: string): void }).said((e as CustomEvent).detail.message)));
  type Shape = Record<string, { offset: number; keep: { from: number; to: number } | null }>;
  const shape = (s: Shape) => view.evaluate((v, s) => void ((v as unknown as { shape: Shape }).shape = s), s);
  const settled = () => view.evaluate((v) => (v as View).settled());
  const key = view.locator(".key > span").first();
  const why = "it folds the capture as converted: Save the capture to fold its channels moved or trimmed";
  // Moved first, then the table shown: refused.
  await shape({ SWDIO: { offset: 1000, keep: null } });
  await view.evaluate((v) => v.setAttribute("persistence", "clock"));
  await settled();
  await expect(key).toHaveAttribute("title", why);
  await expect.poll(() => errors).toEqual([`persistence "clock": ${why}`]);
  await expect(view.locator('[part="notice"]')).toContainText(why);
  // The plot's own lines, with no fold shaded over them.
  const bare = await shaded(view);
  // Unmoved again: it folds every rise, as an unshaped view does.
  await shape({ SWDIO: { offset: 0, keep: null } });
  await settled();
  await expect(key).toHaveAttribute("title", /^share of [\d,]+ occurrences$/);
  const folded = await shaded(view);
  expect(folded).toBeGreaterThan(4 * bare);
  // Folded, then a channel moved, or trimmed alone: the refusal takes the fold's place.
  for (const s of [{ offset: -40, keep: null }, { offset: 0, keep: { from: 1000, to: 1e15 } }]) {
    await shape({ SWCLK: s });
    await settled();
    await expect(key).toHaveAttribute("title", why);
    expect(await shaded(view)).toBe(bare);
    await shape({ SWCLK: { offset: 0, keep: null } });
    await settled();
    await expect(key).toHaveAttribute("title", /^share of [\d,]+ occurrences$/);
    expect(await shaded(view)).toBe(folded);
  }
});

const HOSTED = "fixtures/persistence.annotations.toml";
const HOSTED_IDS = ["times", "hand", "alias", "target", "whole", "kind"];
const hosted = () => readFileSync(resolve(import.meta.dirname, "..", HOSTED), "utf8");

for (const [what, later, ids] of [
  ["src", false, ["clock", "data", "transfers"]],
  ["annotations", false, HOSTED_IDS],
  ["annotationsText", false, HOSTED_IDS],
  ["annotationsText", true, HOSTED_IDS],
] as const)
  test(`settled(), asked for ${later ? "a task after" : "as"} ${what} is set, resolves over what it brings`, async ({ page }) => {
    await page.goto("/e2e/pages/view.html?open");
    const view = page.locator("#v");
    await view.evaluate((v) => (v as View).settled());
    const text = hosted();
    const shown = await view.evaluate(
      async (v, { what, later, to }) => {
        const w = v as View & { annotationsText: string | null };
        if (what === "annotationsText") w.annotationsText = to;
        else w.setAttribute(what, to);
        if (later) await new Promise((r) => setTimeout(r, 0));
        await w.settled();
        return w.persistences.map((t) => t.id);
      },
      { what, later, to: what === "annotationsText" ? text : `../../${what === "src" ? BUNDLE : HOSTED}` },
    );
    expect(shown).toEqual(ids);
  });

/** Holds the request for `path` until the function returned is called, then answers with `body`, or
 * the file where null. */
async function held(page: Page, path: string, body: string | null): Promise<() => void> {
  let release!: () => void;
  const released = new Promise<void>((r) => (release = r));
  await page.route(`**/${path}`, async (route) => {
    await released;
    await (body === null ? route.continue() : route.fulfill({ contentType: "text/plain", body }));
  });
  return release;
}

for (const first of ["the text", "the file"])
  test(`a sidecar's text set while the file at annotations is read shows the persistence view the page asks for, ${first} read first`, async ({ page }) => {
    const give = await held(page, HOSTED, null);
    const giveInclude = await held(page, "fixtures/late.gen.jsonl", '{"format": "tickwave-annotations/1", "source": "late", "version": "1", "recording_id": "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"}\n');
    await page.goto(`/e2e/pages/view.html?open&annotations=${HOSTED}&persistence=times`);
    const view = page.locator("#v");
    await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
    const said = await view.evaluateHandle((v) => {
      const said: string[] = [];
      for (const name of ["tickwave-ready", "tickwave-error"]) v.addEventListener(name, (e) => said.push(`${name} ${(e as CustomEvent).detail.message ?? ""}`));
      return said;
    });
    await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), hosted().replace("\n[[decode]]", '\ninclude = ["late.gen.jsonl"]\n\n[[decode]]'));
    if (first === "the text") {
      giveInclude();
      await expect.poll(() => view.evaluate((v) => (v as View).persistences.length)).toBe(HOSTED_IDS.length);
      give();
    } else {
      give();
      await page.waitForResponse(`**/${HOSTED}`);
      giveInclude();
    }
    await expect(view.locator(".plot.persisting")).toBeVisible({ timeout: 20_000 });
    await view.evaluate((v) => (v as View).settled());
    expect(await said.jsonValue()).toEqual(["tickwave-ready "]);
  });

test("on a phone the key keeps its room, under the dropdown where there is none beside it", async ({ page }) => {
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    const view = await open(page);
    await view.evaluate((v) => v.setAttribute("persistence", "data"));
    await view.evaluate((v) => (v as View).settled());
    const line = view.locator(".folds");
    await expect(line.locator(".key .counted").first(), `${width} px`).toBeVisible();
    const [select, key, all] = [await line.locator("select").boundingBox(), await line.locator(".key .counted").first().boundingBox(), await line.boundingBox()];
    if (key!.y < select!.y + select!.height) expect(key!.x, `${width} px`).toBeGreaterThan(select!.x + select!.width);
    expect(key!.x + key!.width, `${width} px`).toBeLessThanOrEqual(all!.x + all!.width);
  }
});

test("the name of a view that is the only one is whole on a phone, on two lines with the key under them", async ({ page }) => {
  const label = "SWCLK and SWDIO at each SWCLK rise, from half a microsecond before it";
  const table = `[[persistence]]\nid = "one"\nlabel = "${label}"\nanchor = "SWCLK:rise"\naround = "-500ns..1500ns"\ntraces = [{ channel = "SWCLK" }]\n`;
  await page.route("**/one.toml", (r) => r.fulfill({ contentType: "text/plain", body: `${readFileSync("fixtures/persistence.annotations.toml", "utf8").split("[[persistence]]")[0]}\n${table}` }));
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/e2e/pages/view.html?open&src=fixtures/identify-swd.tickwave&annotations=fixtures/one.toml&persistence=one");
  const view = page.locator("#v");
  const name = view.locator(".folds b.which");
  await expect(name).toHaveText(label);
  const at = () => name.evaluate((b) => { const r = b.getBoundingClientRect(); return { cut: Math.max(b.scrollHeight - b.clientHeight, b.scrollWidth - b.clientWidth), lines: Math.round(r.height / 20), foot: r.bottom, key: b.parentElement!.querySelector(".key")!.getBoundingClientRect().top }; });
  await expect.poll(async () => (await at()).lines).toBe(2);
  const { cut, foot, key } = await at();
  expect(cut).toBeLessThanOrEqual(1);
  expect(key).toBeGreaterThanOrEqual(foot);
  await page.setViewportSize({ width: 1000, height: 844 });
  await expect.poll(async () => (await at()).lines).toBe(1);
});

test("a view made narrower as a font comes puts the key under what it is of, its rows making room for that once", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const table = `[[persistence]]\nid = "two"\nanchor = "SWCLK:rise"\naround = "-1us..3us"\ntraces = [{ channel = "SWCLK" }, { channel = "SWCLK", anchor = "SWDIO:edge" }]\n`;
  await page.route("**/two.toml", (r) => r.fulfill({ contentType: "text/plain", body: `${readFileSync("fixtures/persistence.annotations.toml", "utf8").split("[[persistence]]")[0]}\n${table}` }));
  await page.setViewportSize({ width: 1440, height: 800 });
  await page.goto("/dist/site/open.html?src=../../fixtures/identify-swd.tickwave&annotations=../../fixtures/two.toml&persistence=two");
  const view = page.locator("#stage tickwave-view");
  await expect(view.locator(".key .counted").first()).toBeVisible();
  await view.evaluate((v) => (v as View).settled());
  // In one go, before the timeline is laid out at the new width.
  const [before, after] = await view.evaluate((v) => {
    const at = <E extends HTMLElement>(selector: string) => v.shadowRoot!.querySelector<E>(selector)!;
    // Where the rows begin, which what is said in place of a picture stands from.
    const read = () => ({ under: at(".folds").classList.contains("tall"), rows: parseFloat(at(".persistence .none").style.top) });
    const before = read();
    v.style.width = "800px";
    document.fonts.dispatchEvent(new Event("loadingdone"));
    return [before, read()];
  });
  expect([before.under, after.under]).toEqual([false, true]);
  expect(after.rows).toBeGreaterThan(before.rows + 10);
  // With a shade for each of its anchors, there is a width that holds only the first beside its words.
  const both = await view.evaluate(async (v) => {
    const stood: { width: number; over: number; shades: number }[] = [];
    const root = v.shadowRoot!;
    for (let width = 1400; width >= 560; width -= 40) {
      v.style.width = `${width}px`;
      await (v as View).settled();
      const key = root.querySelector(".folds .key")!;
      const rows = root.querySelector<HTMLElement>(".persistence .none")!;
      const from = rows.parentElement!.getBoundingClientRect().top + parseFloat(rows.style.top);
      stood.push({ width, over: Math.max(0, key.getBoundingClientRect().bottom - from), shades: [...key.children].filter((c) => !(c as HTMLElement).hidden).length });
    }
    return stood;
  });
  expect(both.filter((s) => s.over > 0 || s.shades !== 2)).toEqual([]);
  expect(errors).toEqual([]);
});

test("while the recording is slow to come, the plot says that it is being read, and then has the picture", async ({ page }, info) => {
  const tag = `slow-${info.project.name}-${info.repeatEachIndex}-${info.retry}`;
  const src = `${BUNDLE}?by=decode&after=0&stall=3000&tag=${tag}`;
  await page.goto(`/e2e/pages/view.html?open&src=${encodeURIComponent(src)}&persistence=clock`);
  const none = page.locator("#v .persistence .none");
  await expect(none).toHaveText("reading the recording");
  await page.request.get(`/__up?tag=${tag}`);
  await expect(page.locator("#v .key .counted").first()).toBeVisible({ timeout: 20_000 });
  await expect(none).toBeHidden();
});
