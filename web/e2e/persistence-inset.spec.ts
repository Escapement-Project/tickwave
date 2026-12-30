// A persistence view in an inset (ANNOTATIONS.md, "Persistence"), on e2e/pages/inset.html: it wins
// over the annotation, its label in the header and its key in the foot; no sweep and no pad, the
// fold growing in the sweep's place; `scale` setting the window from the anchor, so insets side by
// side compare; and the inset's height held once laid out. Over fixtures/persistence.bundle.tickwave's
// tables (`clock`, `data`, `transfers`) and fixtures/persistence-analog.bundle.tickwave's (`rails`,
// `load`), whose overlaid.annotations.toml holds the annotation `load-on`.

import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";

test.skip(!existsSync(resolve(import.meta.dirname, "..", "fixtures/persistence.bundle.tickwave")), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

type Inset = HTMLElement & {
  settled(): Promise<void>;
  persistence: string | null;
  readonly persistences: { id: string; label: string }[];
  readonly sweeping: boolean;
};

interface Seen {
  events: { id: string | null; folded: number[]; total: (number | null)[]; complete: boolean }[];
  errors: string[];
  /** Each text the key's first line showed. */
  keys: string[];
  /** The inset's height each time it changed, from the first fold's start on. */
  heights: number[];
  sweeps: number;
}

/** Each request the page sends a worker, by its op. */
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

const folds = (page: Page) => page.evaluate(() => (window as unknown as { ops: string[] }).ops.filter((o) => o === "persist").length);

/** inset.html with `query`, and what the inset says from its first moment on. */
async function open(page: Page, query: string): Promise<Locator> {
  await page.addInitScript(() => {
    const seen: Seen = { events: [], errors: [], keys: [], heights: [], sweeps: 0 };
    (window as unknown as { seen: Seen }).seen = seen;
    const watch = () => {
      const i = document.querySelector<Inset>("#i");
      if (!i) return void requestAnimationFrame(watch);
      i.addEventListener("tickwave-persistence", (e) => seen.events.push((e as CustomEvent).detail));
      i.addEventListener("tickwave-error", (e) => seen.errors.push((e as CustomEvent).detail.message));
      const frame = () => {
        if (i.sweeping) seen.sweeps++;
        const h = i.getBoundingClientRect().height;
        if (seen.events.length > 0 && seen.heights.at(-1) !== h) seen.heights.push(h);
        const words = i.shadowRoot!.querySelector(".key .counted > span")?.textContent;
        if (words && seen.keys.at(-1) !== words) seen.keys.push(words);
        requestAnimationFrame(frame);
      };
      frame();
    };
    document.addEventListener("DOMContentLoaded", watch);
  });
  await page.goto(`/e2e/pages/inset.html?${query}`);
  const inset = page.locator("#i");
  await expect.poll(() => inset.evaluate((i) => (i as Inset).persistences.length), { timeout: 20_000 }).toBeGreaterThan(0);
  await inset.evaluate((i) => (i as Inset).settled());
  return inset;
}

const seen = (page: Page) => page.evaluate(() => (window as unknown as { seen: Seen }).seen);

/** What the persistence view's canvas draws, as a hash of its pixels. */
function drawn(inset: Locator): Promise<number> {
  return inset.evaluate((i) => {
    const c = i.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence canvas")!;
    const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
    let h = 0;
    for (let k = 0; k < data.length; k++) h = (Math.imul(h, 31) + data[k]) | 0;
    return h;
  });
}
const caption = (inset: Locator) => inset.locator("figcaption");
const overlay = (inset: Locator) => inset.locator(".frame > .persistence");

/** The reading over the plot at `x` CSS px from the canvas's right, in its first row: its time from
 * the anchor in ns. */
async function timeAt(page: Page, inset: Locator, fromRight: number): Promise<number> {
  const box = (await overlay(inset).locator("canvas").boundingBox())!;
  await page.mouse.move(box.x + box.width - fromRight, box.y + 14);
  const reading = overlay(inset).locator(".reading");
  // Once it's drawn for where the pointer is now.
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  await expect(reading).toBeVisible();
  return timeIn((await reading.textContent())!);
}

/** Whether the plot reads at `x` CSS px from the canvas's right, in its first row: not over the
 * names column. */
async function readsAt(page: Page, inset: Locator, fromRight: number): Promise<boolean> {
  const box = (await overlay(inset).locator("canvas").boundingBox())!;
  await page.mouse.move(box.x + box.width - fromRight, box.y + 14);
  await page.waitForTimeout(100);
  return overlay(inset).locator(".reading").isVisible();
}

/** A reading's time from the anchor, in ns. */
function timeIn(said: string): number {
  const m = /^([+−]?)([\d.,]+)\s([pnµm]?)s from the anchor/.exec(said);
  if (!m) throw new Error(`no time in ${JSON.stringify(said)}`);
  const per: Record<string, number> = { p: 1e-3, n: 1, µ: 1e3, m: 1e6, "": 1e9 };
  return (m[1] === "−" ? -1 : 1) * parseFloat(m[2].replaceAll(",", "")) * per[m[3]];
}

test("an inset shows a persistence table in place of its annotation, its label in the header and its key in the foot, and the annotation back once it goes", async ({ page }) => {
  const inset = await open(page, "src=fixtures/persistence-analog.bundle.tickwave&annotation=load-on&persistence=rails");
  await expect(overlay(inset)).toBeVisible();
  await expect(caption(inset)).toHaveText("V5 / V3 / EN / V1");
  await expect(inset.locator(".key .counted > span").first()).toHaveText("share of 1 occurrence");
  const s = await seen(page);
  expect(s.events).toEqual([
    { id: "rails", folded: [0], total: [null], complete: false },
    { id: "rails", folded: [1], total: [1], complete: true },
  ]);
  expect(s.errors).toEqual([]);
  // The timeline's canvas, and the annotation's text, keep their room unseen.
  expect(await inset.evaluate((i) => getComputedStyle(i.shadowRoot!.querySelector(".frame > canvas")!).visibility)).toBe("hidden");
  // The plot takes the keys, a group as a view's plot is, and says what it is and what they do: no
  // cursors in an inset.
  const frame = inset.locator(".frame");
  await expect(frame).toHaveAttribute("role", "group");
  await expect(frame).toHaveAttribute("aria-roledescription", "capture");
  await expect(frame).toHaveAttribute("aria-label", /^Persistence view of V5 \/ V3 \/ EN \/ V1, share of 1 occurrence\. Left and right arrows pan, up and down zoom, Home goes back to the window shown first and each analog trace's whole range\.$/);
  const whole = await drawn(inset);
  const box = (await overlay(inset).locator("canvas").boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.6, box.y + 20);
  await page.keyboard.press("Enter");
  expect(await drawn(inset)).toBe(whole);
  await frame.focus();
  await page.keyboard.press("ArrowUp");
  await inset.evaluate((i) => (i as Inset).settled());
  expect(await drawn(inset)).not.toBe(whole);
  await page.keyboard.press("Home");
  await inset.evaluate((i) => (i as Inset).settled());
  expect(await drawn(inset)).toBe(whole);

  await inset.evaluate((i) => ((i as Inset).persistence = "load"));
  await inset.evaluate((i) => (i as Inset).settled());
  await expect(caption(inset)).toHaveText("The load");

  await inset.evaluate((i) => (i as Inset).removeAttribute("persistence"));
  await inset.evaluate((i) => (i as Inset).settled());
  await expect(caption(inset)).toHaveText("The load is on");
  await expect(overlay(inset)).toHaveCount(0);
  expect(await inset.evaluate((i) => getComputedStyle(i.shadowRoot!.querySelector(".frame > canvas")!).visibility)).toBe("visible");
  for (const a of ["aria-label", "role", "aria-roledescription", "tabindex"]) await expect(inset.locator(".frame")).not.toHaveAttribute(a);
  expect((await seen(page)).events.at(-1)).toEqual({ id: null, folded: [], total: [], complete: false });
});

test("an inset keeps its height as its fold grows and as its table changes", async ({ page }) => {
  const inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=clock");
  // `clock` folds over 100,000 occurrences.
  expect((await seen(page)).events.at(-1)!.complete).toBe(true);
  await inset.evaluate((i) => ((i as Inset).persistence = "data"));
  await inset.evaluate((i) => (i as Inset).settled());
  await inset.evaluate((i) => ((i as Inset).persistence = "transfers"));
  await inset.evaluate((i) => (i as Inset).settled());
  const s = await seen(page);
  expect(s.events.filter((e) => e.complete).map((e) => e.id)).toEqual(["clock", "data", "transfers"]);
  // One height from the first fold's start: its rows' own, laid out as the table came in.
  expect(s.heights).toHaveLength(1);
});

test("an inset grows to a taller table that comes after a shorter one, and keeps its height for a shorter one after", async ({ page }) => {
  // `clock` on its own lays out at its rows' own height.
  let inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=clock");
  const sizes = () =>
    inset.evaluate((i) => {
      const r = i.shadowRoot!;
      const [frame, canvas] = [".frame", ".persistence canvas"].map((q) => r.querySelector(q)!.getBoundingClientRect());
      return { frame: frame.height, canvas: canvas.height, bottom: canvas.bottom - frame.bottom };
    });
  const own = await sizes();
  // `data`, one digital row, then `clock`, two: nothing of `clock`'s rows or axis is cut off.
  inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=data");
  const short = await sizes();
  await inset.evaluate((i) => ((i as Inset).persistence = "clock"));
  await inset.evaluate((i) => (i as Inset).settled());
  const tall = await sizes();
  expect(tall.canvas).toBeGreaterThan(short.canvas);
  expect(tall.canvas, JSON.stringify(tall)).toBeLessThanOrEqual(tall.frame);
  expect(tall.bottom, JSON.stringify(tall)).toBeLessThanOrEqual(0);
  expect(tall.frame).toBe(own.frame);
  // Back to `data`: the taller height stays.
  await inset.evaluate((i) => ((i as Inset).persistence = "data"));
  await inset.evaluate((i) => (i as Inset).settled());
  expect((await sizes()).frame).toBe(tall.frame);
});

test("an inset of a table alone lays out at its rows' own heights, not its channels'", async ({ page }) => {
  // The analog recording's six channels lay a timeline out far taller than `load`'s one row.
  const inset = await open(page, "src=fixtures/persistence-analog.bundle.tickwave&persistence=load");
  const [frame, rows, channels] = await inset.evaluate((i) => {
    const r = i.shadowRoot!;
    return [".frame", ".persistence canvas", ".frame > canvas"].map((q) => r.querySelector(q)!.getBoundingClientRect().height);
  });
  expect(channels).toBeGreaterThan(rows + 50);
  expect(frame).toBe(rows);
});

test("an inset that sweeps its annotation in doesn't sweep a persistence view: the fold grows in its place", async ({ page }) => {
  // The same inset without the table sweeps.
  await open(page, "src=fixtures/persistence-analog.bundle.tickwave&annotation=load-on&sweep=on");
  await expect.poll(async () => (await seen(page)).sweeps, { timeout: 5000 }).toBeGreaterThan(0);
  await open(page, "src=fixtures/persistence-analog.bundle.tickwave&annotation=load-on&persistence=load&sweep=on");
  await page.waitForTimeout(600);
  const s = await seen(page);
  expect(s.events.at(-1)!.complete).toBe(true);
  expect(s.sweeps).toBe(0);
});

test("pad doesn't move an inset's fold", async ({ page }) => {
  await countOps(page);
  const inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=data");
  expect(await folds(page)).toBe(1);
  const t = await timeAt(page, inset, 13);
  await inset.evaluate((i) => i.setAttribute("pad", "50%"));
  await inset.evaluate((i) => (i as Inset).settled());
  expect(await folds(page)).toBe(1);
  expect(await timeAt(page, inset, 13)).toBe(t);
});

test("scale sets an inset's window from the anchor, so two insets side by side read the same time a pixel, and around clips it", async ({ page }) => {
  const inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=data&scale=1ns/px");
  // A second inset of another table, as wide, at the same scale.
  await page.evaluate(() => {
    const first = document.querySelector("#i")!;
    const other = first.cloneNode() as HTMLElement;
    other.id = "j";
    other.setAttribute("persistence", "clock");
    first.after(other);
  });
  const other = page.locator("#j");
  await expect.poll(() => other.evaluate((i) => (i as Inset).persistences.length), { timeout: 20_000 }).toBe(3);
  await other.evaluate((i) => (i as Inset).settled());
  for (const i of [inset, other]) {
    // 1 ns a CSS pixel, centred on the anchor: 100 px are 100 ns, and the plot ends on the left
    // at the time at its right end, negated.
    const right = await timeAt(page, i, 13);
    expect(Math.abs((await timeAt(page, i, 113)) - (right - 100))).toBeLessThanOrEqual(2);
    expect(Math.abs((await timeAt(page, i, 13 + 2 * right - 5)) + right - 5)).toBeLessThanOrEqual(2);
    expect(await readsAt(page, i, 13 + 2 * right + 15)).toBe(false);
  }
  // At 10 ns a pixel the window would pass `data`'s around, −300 to 300 ns: it is the around.
  await inset.evaluate((i) => i.setAttribute("scale", "10ns/px"));
  await inset.evaluate((i) => (i as Inset).settled());
  expect(Math.abs((await timeAt(page, inset, 10.5)) - 300)).toBeLessThanOrEqual(2);
});

test("an inset tells its persistence views once its sidecar is read, none included, the property holding the list as it is told", async ({ page }) => {
  type Told = { detail: { id: string; label: string }[]; property: { id: string; label: string }[] };
  await page.addInitScript(() => {
    const w = window as unknown as { told: Told[] };
    w.told = [];
    document.addEventListener("tickwave-persistences", (e) => {
      w.told.push({ detail: (e as CustomEvent).detail.persistences, property: (e.target as Inset).persistences });
    });
  });
  const told = () => page.evaluate(() => (window as unknown as { told: Told[] }).told);
  const inset = page.locator("#i");
  await page.goto("/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=dpidr-read");
  await inset.evaluate((i) => (i as Inset).settled());
  await expect.poll(told).toEqual([{ detail: [], property: [] }]);

  await page.goto("/e2e/pages/inset.html?src=fixtures/persistence-analog.bundle.tickwave&annotation=load-on&persistence=rails");
  await inset.evaluate((i) => (i as Inset).settled());
  const tables = [
    { id: "rails", label: "V5 / V3 / EN / V1" },
    { id: "load", label: "The load" },
  ];
  await expect.poll(told).toEqual([{ detail: tables, property: tables }]);
});

test("scale holds its time a pixel where around lies more to one side: the window slides inside around, as two insets at one scale read", async ({ page }) => {
  // The plot's 375 px or so hold 750 ns at 2 ns a pixel. `clock`'s around, −300 to 600 ns, holds
  // that but not centred; `transfers`', −1 to 12 µs, holds it centred.
  const inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=clock&scale=2ns/px");
  await page.evaluate(() => {
    const first = document.querySelector("#i")!;
    const other = first.cloneNode() as HTMLElement;
    other.id = "j";
    other.setAttribute("persistence", "transfers");
    first.after(other);
  });
  const other = page.locator("#j");
  await expect.poll(() => other.evaluate((i) => (i as Inset).persistences.length), { timeout: 20_000 }).toBe(3);
  await other.evaluate((i) => (i as Inset).settled());
  const pers: number[] = [];
  for (const i of [inset, other]) {
    const right = await timeAt(page, i, 13);
    pers.push((right - (await timeAt(page, i, 113))) / 100);
  }
  for (const per of pers) expect(Math.abs(per - 2), JSON.stringify(pers)).toBeLessThanOrEqual(0.05);
  // `clock`'s window starts at its around's: −300 ns at the plot's left end, nothing past it.
  const right = await timeAt(page, inset, 13);
  const left = (right + 300) / 2;
  expect(Math.abs((await timeAt(page, inset, 13 + left - 5)) - (-300 + 10))).toBeLessThanOrEqual(3);
  expect(await readsAt(page, inset, 13 + left + 15)).toBe(false);
});

test("an inset given another src while a table's first fold is under way shows the table again from the new recording, with no error", async ({ page }) => {
  // The moment the sidecar is in, before the analog table's first fold lands, the page points the
  // inset at another copy of the recording and turns its series: nothing is read from the old one.
  await page.addInitScript(() => {
    const w = window as unknown as { problems: string[] };
    w.problems = [];
    addEventListener("error", (e) => w.problems.push(`page: ${e.message}`));
    document.addEventListener("tickwave-error", (e) => w.problems.push((e as CustomEvent).detail.message));
    let moved = false;
    document.addEventListener("tickwave-persistences", (e) => {
      if (moved) return;
      moved = true;
      const i = e.target as HTMLElement;
      i.setAttribute("src", `${i.getAttribute("src")}?tag=again`);
      // After the update the src queued, before the new recording is in: the palette changes.
      void Promise.resolve().then(() => i.setAttribute("series", "verge"));
    });
  });
  await page.goto("/e2e/pages/inset.html?src=fixtures/persistence-analog.bundle.tickwave&persistence=load");
  const inset = page.locator("#i");
  await expect.poll(() => inset.evaluate((i) => i.getAttribute("src"))).toContain("tag=again");
  await expect.poll(() => inset.evaluate((i) => (i as Inset).persistences.length), { timeout: 20_000 }).toBe(2);
  await inset.evaluate((i) => (i as Inset).settled());
  await expect(overlay(inset)).toBeVisible();
  await expect(inset.locator(".key .counted > span").first()).toHaveText(/^share of [\d,]+ occurrences?$/);
  expect(await page.evaluate(() => (window as unknown as { problems: string[] }).problems)).toEqual([]);
});

/** Open's right edge against the foot's, in CSS pixels. */
const openAtEnd = (inset: Locator) =>
  inset.evaluate((i) => {
    const r = i.shadowRoot!;
    const [open, foot] = [".open", ".foot"].map((q) => r.querySelector(q)!.getBoundingClientRect());
    return Math.round(foot.right - open.right);
  });

test("Open under a table opens it in the inset's `for` view, brought into sight with the focus on its plot", async ({ page }) => {
  for (const [query, id] of [
    ["src=fixtures/persistence.bundle.tickwave&persistence=data&for", "data"],
    ["src=fixtures/persistence-analog.bundle.tickwave&annotation=load-on&persistence=rails&for", "rails"],
  ]) {
    const inset = await open(page, query);
    const view = page.locator("#v");
    await expect(view).not.toHaveAttribute("persistence");
    const openLink = inset.locator(".open");
    await expect(openLink).toBeVisible();
    await expect(openLink).toHaveAttribute("role", "button");
    // At the end of the line under the trace, with or without an annotation's line before it.
    expect(Math.abs(await openAtEnd(inset)), query).toBeLessThanOrEqual(4);
    await openLink.click();
    await expect(view).toHaveAttribute("persistence", id);
    await view.evaluate((v) => (v as unknown as Inset).settled());
    await expect(view.locator(".persistence")).toBeVisible();
    await expect(view).toBeInViewport();
    await expect.poll(() => page.evaluate(() => [document.activeElement?.id, document.activeElement?.shadowRoot?.activeElement?.getAttribute("part")])).toEqual(["v", "plot"]);
  }
});

test("Open under a table links to `href` with the table named, beside the inset's annotation where it has one, and no window the timeline was zoomed to", async ({ page }) => {
  const query = (o: string) => Object.fromEntries(new URL(o).searchParams);
  const address = (inset: Locator) => inset.locator(".open").evaluate((a) => (a as HTMLAnchorElement).href);
  let inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=data&href=/dist/site/open.html");
  await expect(inset.locator(".open")).toBeVisible();
  let q = query(await address(inset));
  expect(q).toMatchObject({ persistence: "data" });
  expect(q.src).toMatch(/persistence\.bundle\.tickwave$/);
  expect(q).not.toHaveProperty("annotation");
  // The annotation's timeline zoomed in: its link carries the window, until the table shows.
  inset = await open(page, "src=fixtures/persistence-analog.bundle.tickwave&annotation=load-on&href=/dist/site/open.html");
  await inset.locator(".hit").focus();
  await page.keyboard.press("ArrowUp");
  await expect.poll(async () => query(await address(inset))).toHaveProperty("window");
  await inset.evaluate((i) => ((i as Inset).persistence = "rails"));
  await inset.evaluate((i) => (i as Inset).settled());
  await expect(inset.locator(".open")).toBeVisible();
  q = query(await address(inset));
  expect(q).toMatchObject({ annotation: "load-on", persistence: "rails" });
  expect(q).not.toHaveProperty("window");
});

/** The ids or parts along the focus, from the document down through each shadow root. */
const focusPath = (page: Page) =>
  page.evaluate(() => {
    const path: string[] = [];
    for (let a = document.activeElement; a; a = a.shadowRoot?.activeElement ?? null) path.push(a.id || a.getAttribute("part") || a.localName);
    return path;
  });

test("Enter on a table inset with a `for` view opens the table there and puts the focus on its plot, from the page or inside a shadow root", async ({ page }) => {
  for (const [query, before, after] of [
    ["src=fixtures/persistence.bundle.tickwave&persistence=data&for", ["i", "frame"], ["v", "plot"]],
    ["src=fixtures/persistence.bundle.tickwave&persistence=data&for&shadow", ["host", "i", "frame"], ["v", "plot"]],
  ] as const) {
    await page.goto(`/e2e/pages/inset.html?${query}`);
    const inset = page.locator("#i");
    await expect.poll(() => inset.evaluate((i) => (i as Inset).persistences.length), { timeout: 20_000 }).toBeGreaterThan(0);
    await inset.evaluate((i) => (i as Inset).settled());
    const frame = inset.locator(".frame");
    await expect(frame).toHaveAttribute("aria-label", /\. Enter opens it in the view\.$/);
    await frame.focus();
    expect(await focusPath(page), query).toEqual(before);
    await page.keyboard.press("Enter");
    const view = page.locator("#v");
    await expect(view).toHaveAttribute("persistence", "data");
    await view.evaluate((v) => (v as unknown as Inset).settled());
    await expect(view).toBeInViewport();
    await expect.poll(() => focusPath(page), { message: query }).toEqual(after);
  }
});

test("Space on a table inset over an annotation opens the table in its `for` view at the annotation", async ({ page }) => {
  const inset = await open(page, "src=fixtures/persistence-analog.bundle.tickwave&annotation=load-on&persistence=rails&for");
  await inset.locator(".frame").focus();
  await page.keyboard.press("Space");
  const view = page.locator("#v");
  await expect(view).toHaveAttribute("persistence", "rails");
  await view.evaluate((v) => (v as unknown as Inset).settled());
  await expect(view).toBeInViewport();
  await expect.poll(() => focusPath(page)).toEqual(["v", "plot"]);
});

test("Enter on a table inset with `href` follows Open's link, and an inset that opens nothing says nothing of Enter", async ({ page }) => {
  let inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=data");
  const frame = () => inset.locator(".frame");
  await expect(frame()).toHaveAttribute("aria-label", /whole range\.$/);
  await frame().focus();
  await page.keyboard.press("Enter");
  expect(page.url()).toContain("/e2e/pages/inset.html");
  inset = await open(page, "src=fixtures/persistence.bundle.tickwave&persistence=data&href=/dist/site/open.html");
  await expect(frame()).toHaveAttribute("aria-label", /\. Enter opens it on its page\.$/);
  await frame().focus();
  await Promise.all([page.waitForURL(/\/dist\/site\/open\.html\?.*persistence=data/), page.keyboard.press("Enter")]);
});
