// The label at the pointer, and the cursor readout's pulse line, on e2e/pages/view.html. Expected
// values come from the fixtures' own edges: identify-swd's SWCLK starts high and falls at
// 376,719,436 ns, rises at 376,720,063 and falls at 376,720,710 (crates/import/tests/saleae.rs), and
// its SWDIO rises at 376,846,682 and falls at 376,851,176.

import { test, expect, type Locator, type Page } from "@playwright/test";

const VIEW = "/e2e/pages/view.html";

async function settle(view: Locator, start?: number | string, end?: number | string): Promise<void> {
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  if (start !== undefined) await view.evaluate((v, [s, e]) => (v as HTMLElement & { setWindow(s: unknown, e: unknown): void }).setWindow(s, e), [start, end]);
  await view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
}

/** The viewport x of a tick, from the view's own linear tickAt. */
async function xOf(view: Locator, tick: number): Promise<number> {
  const box = (await view.locator(".plot").boundingBox())!;
  const [xa, xb] = [box.x + box.width * 0.3, box.x + box.width * 0.7];
  const [ta, tb] = await view.evaluate((v, xs) => xs.map((x) => (v as HTMLElement & { tickAt(x: number): number }).tickAt(x)), [xa, xb]);
  return xa + ((tick + 0.5 - ta) * (xb - xa)) / (tb - ta);
}

const probe = (view: Locator) => view.locator('[part="reading"]');

/** The label's text, a line a line, whether it sits on its lines or on one, plain spaces. */
const read = async (view: Locator): Promise<string> =>
  (await probe(view).innerText()).replace(/\u00a0/g, " ").replace(/, /g, "\n");

/** The label's text at each row the pointer crosses going down the plot at `x`, after `wait` ms. */
async function labels(page: Page, view: Locator, x: number, wait = 0): Promise<string[]> {
  const box = (await view.locator(".plot").boundingBox())!;
  const out: string[] = [];
  for (let y = box.y + 4; y < box.y + box.height - 20; y += 6) {
    await page.mouse.move(x, y);
    if (wait) await page.waitForTimeout(wait);
    if (await probe(view).isVisible()) out.push(await read(view));
  }
  return [...new Set(out)];
}

test("a digital pulse beside the pointer: its level and width, its period, frequency and duty", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const view = page.locator("#v");
  await settle(view, 376_719_200, 376_721_000);
  const seen = await labels(page, view, await xOf(view, 376_719_700));
  expect(seen).toContain("low 627 ns\nperiod 1.274 µs\nduty 50.78 %\n784.9 kHz\n1/width 1.595 MHz");
});

test("in a taller row the width and the period sit on their spans, and the label under the row keeps the rest", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const view = page.locator("#v");
  await settle(view, 376_718_800, 376_721_600);
  await view.locator('[part="row-handle"]').first().focus();
  for (let i = 0; i < 4; i++) await page.keyboard.press("Shift+ArrowDown");
  await settle(view);
  // The low pulse from 376,719,436 to 376,720,063; its period closes at 376,720,710.
  const x = await xOf(view, 376_719_700);
  const plot = (await view.locator(".plot").boundingBox())!;
  let text = "";
  for (let y = plot.y + 4; y < plot.y + plot.height - 20 && !text.startsWith("duty"); y += 6) {
    await page.mouse.move(x, y);
    text = (await probe(view).isVisible()) ? await read(view) : "";
  }
  expect(text).toBe("duty 50.78 %\n784.9 kHz\n1/width 1.595 MHz");
  // Clear of the row it reads, and centred under the pulse, from its start to the edge closing its period.
  const label = (await probe(view).boundingBox())!;
  const rowEnd = (await view.locator('[part="row-handle"]').first().boundingBox())!;
  expect(label.y).toBeGreaterThanOrEqual(rowEnd.y + rowEnd.height / 2);
  const middle = ((await xOf(view, 376_719_436)) + (await xOf(view, 376_720_710))) / 2;
  expect(Math.abs(label.x + label.width / 2 - middle)).toBeLessThan(1.5);
});

test("where the plot is too short for the label's lines, it goes over the time axis on one line and covers neither row", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const view = page.locator("#v");
  // SWCLK, the upper row: its low pulse from 376,719,436 to 376,720,063.
  await settle(view, 376_719_200, 376_721_000);
  const [swclkEnd, swdioEnd] = await Promise.all([0, 1].map(async (i) => {
    const b = (await view.locator('[part="row-handle"]').nth(i).boundingBox())!;
    return b.y + b.height / 2;
  }));
  const p = (await view.locator(".plot").boundingBox())!;
  const inside = (l: { y: number; height: number }) => l.y >= p.y && l.y + l.height <= p.y + p.height;
  await page.mouse.move(await xOf(view, 376_719_700), (p.y + swclkEnd) / 2 - 4);
  await expect(probe(view)).toContainText("low 627 ns");
  expect(await probe(view).innerText()).toMatch(/^low 627\sns, period /);
  let label = (await probe(view).boundingBox())!;
  expect(label.y).toBeGreaterThanOrEqual(swdioEnd - 1);
  expect(inside(label)).toBe(true);
  // SWDIO, the lower row: its high pulse from 376,846,682 to 376,851,176.
  await settle(view, 376_845_000, 376_853_000);
  await page.mouse.move(await xOf(view, 376_848_000), (swclkEnd + swdioEnd) / 2);
  await expect(probe(view)).toContainText("high 4.494 µs");
  label = (await probe(view).boundingBox())!;
  expect(label.y).toBeGreaterThanOrEqual(swdioEnd - 1);
  expect(inside(label)).toBe(true);
});

test("a pulse whose edges lie past the data drawn is measured once the pointer rests", async ({ page }) => {
  // Opened on the span, so that a row holds no edge outside it, as the whole capture's draw would
  // leave it holding them all.
  const at = async (start: number, end: number, row: number) => {
    await page.goto(`${VIEW}?open&window=${start}%20${end}`);
    const view = page.locator("#v");
    await settle(view);
    const [top, bottom] = await rowSpan(view, row);
    await page.mouse.move(await xOf(view, (start + end) / 2), (top + bottom) / 2);
    // It may say first that it's measuring: not where a frame takes longer than the pointer's rest.
    await expect(probe(view)).toHaveText(/\d\s[µm]s/, { timeout: 10_000 });
    return read(view);
  };
  // 100 ns of SWDIO's 4.494 µs high pulse.
  expect(await at(376_848_000, 376_848_100, 1)).toMatch(/^high 4\.494 µs\nperiod /);
  // Before SWCLK's first edge the pulse runs from the capture's start: no period to give.
  expect(await at(100_000_000, 100_001_000, 0)).toBe("high at least 376.719436 ms");
});

test("a pulse being measured goes on measuring as the pointer moves within it, and once measured reads at once anywhere in it", async ({ page }) => {
  // 100 ns of SWDIO's 4.494 µs high pulse, opened on as above; SWDIO is the lower row.
  await page.goto(`${VIEW}?open&window=376848000%20376848100`);
  const view = page.locator("#v");
  await settle(view);
  const [a, b] = await Promise.all([0, 1].map(async (i) => {
    const h = (await view.locator('[part="row-handle"]').nth(i).boundingBox())!;
    return h.y + h.height / 2;
  }));
  const y = (a + b) / 2;
  const text = async () => ((await probe(view).isVisible()) ? await read(view) : "");
  // The pointer never rests: a step every 40 ms, under the 150 ms the view waits for a rest.
  const x0 = await xOf(view, 376_848_020);
  await page.mouse.move(x0, y);
  // Measured at once where a frame takes longer than the rest.
  expect(await text()).toMatch(/^high(\nmeasuring…$| 4\.494 µs\n)/);
  let seen = "";
  for (let i = 0; i < 50 && !seen.startsWith("high 4.494 µs"); i++) {
    await page.mouse.move(x0 + (i % 20) * 2, y);
    await page.waitForTimeout(40);
    seen = await text();
  }
  expect(seen).toMatch(/^high 4\.494 µs\nperiod /);
  // Elsewhere in the same pulse the label reads at once, without measuring again.
  await page.mouse.move(await xOf(view, 376_848_080), y);
  expect(await text()).toMatch(/^high 4\.494 µs/);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  expect(await text()).toMatch(/^high 4\.494 µs/);
});

test("zoomed out, a crowded pixel reads its edges' count and its time high, and asks for a closer look; over an overview, the bounds its buckets' densities and duties give", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const view = page.locator("#v");
  await settle(view);
  const crowded = async (t: number) => (await labels(page, view, await xOf(view, t))).filter((s) => s.endsWith("zoom in to measure"));
  // SWCLK's row and SWDIO's: each label its pixel's count and share, then the ask.
  const counted = await crowded(380_000_000);
  expect(counted.length).toBe(2);
  for (const s of counted) expect(s).toMatch(/^[\d,]+ edges in [\d.]+ µs\nhigh \d+\.\d %\nzoom in to measure$/);
  // The JTAG capture's whole view draws each channel from its 2^16 level, a few buckets a pixel;
  // 475 ms is in its busiest stretch.
  await page.goto(`${VIEW}?open&src=fixtures/identify-jtag.tickwave`);
  await settle(view);
  const dense = await crowded(475_000_000);
  expect(dense.length).toBeGreaterThan(0);
  // A duty is a share's bounds, so the share is a range, or under or over a bound.
  for (const s of dense) expect(s).toMatch(/^[\d,]+( to [\d,]+)? edges in [\d.]+ µs\nhigh (under [\d.]+|over [\d.]+|[\d.]+ to [\d.]+) %\nzoom in to measure$/);
});

test("an analog channel: the exact value where a pixel holds one sample, the cursor's value; a range zoomed out", async ({ page }) => {
  await page.goto(`${VIEW}?open&src=fixtures/swd50-cut.tickwave`);
  const view = page.locator("#v");
  await settle(view, 10_000, 10_050);
  const middle = 10_025;
  const seen = await labels(page, view, await xOf(view, middle));
  // Enter places cursor A at the middle of the view: its readout gives each analog channel's value there.
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  const lines = view.locator(".readout .line");
  await expect(lines.first()).toContainText("A ");
  const values = (await lines.allTextContents()).map((t) => /^(\S+) A (.+)$/.exec(t.replace(/ /g, " "))?.[2]).filter(Boolean);
  expect(values.length).toBe(2);
  expect(seen.filter((s) => !s.includes(" to ") && !s.startsWith("high") && !s.startsWith("low")).sort()).toEqual([...values].sort());
  await settle(view, 0, 11_000_000);
  expect((await labels(page, view, await xOf(view, 20_000))).some((s) => / to .*V$/.test(s))).toBe(true);
});

test("Enter places cursor A at the middle, and its readout carries each digital channel's pulse", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const view = page.locator("#v");
  await settle(view, 376_719_200, 376_720_200);
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  const readout = view.locator(".readout");
  await expect(readout).toContainText("A 376.719700 ms");
  await expect(readout.locator(".line", { hasText: "SWCLK" })).toHaveText(/^SWCLK low 627\sns 1\/width 1\.595\sMHz period 1\.274\sµs 784\.9\skHz duty 50\.78\s%$/);
  // SWDIO is high from the start to its first fall, a pulse with no period.
  await expect(readout.locator(".line", { hasText: "SWDIO" })).toHaveText(/^SWDIO high at least 376\.845415\sms$/);
  await page.keyboard.press("Enter");
  await expect(readout).toContainText("B 376.719700 ms");
});

test("a channel known only from part way through reads from there: nothing before, and its first pulse from where it is known", async ({ page }) => {
  // crates/format/examples/gaps.rs: A, the upper row, is not known until 300 µs, high there, and
  // falls at 400 µs; B, the lower row, is high from 100 to 200 µs.
  await page.goto(`${VIEW}?open&src=fixtures/leading-gap.tickwave`);
  const view = page.locator("#v");
  await settle(view, 0, 1_000_000);
  const before = await labels(page, view, await xOf(view, 150_000));
  expect(before).toHaveLength(1);
  expect(before[0]).toMatch(/^high 100\.000\sµs/);
  const after = await labels(page, view, await xOf(view, 350_000));
  expect(after[0]).toMatch(/^high at least 100\.000\sµs/);
});

/** Scrolls the page by `by` and waits for the scroll's event: a scroll of the page hides the label,
 * so one landing after the pointer moves would hide the label the move showed. */
async function scrollPage(page: Page, by: number): Promise<void> {
  await page.evaluate(async (by) => {
    window.scrollBy(0, by);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  }, by);
}

/** The middle of row `i`, from the handles at the rows' lower edges. */
async function rowY(view: Locator, i: number): Promise<number> {
  const ends = await view.locator('[part="row-handle"]').evaluateAll((hs) => hs.map((h) => {
    const r = h.getBoundingClientRect();
    return r.y + r.height / 2;
  }));
  const top = (await view.locator(".plot").boundingBox())!.y;
  return ((i === 0 ? top : ends[i - 1]) + ends[i]) / 2;
}

test("over lost samples a channel reads unmeasured, in a gap edges lost, and a pulse the gap bounds says so", async ({ page }) => {
  // fixtures/energy.tickwave (crates/format/examples/energy.rs): V, I and P lose 50 samples from
  // 960,000 to 1,008,000 ticks, where DIO0's level isn't known either. DIO0 falls at 900,000, is
  // high after the gap and falls at 1,500,000. At 96 MHz: 60,000 ticks low, 492,000 high.
  await page.goto(`${VIEW}?open&src=fixtures/energy.tickwave`);
  const view = page.locator("#v");
  await settle(view, 850_000, 1_300_000);
  const lost = await labels(page, view, await xOf(view, 984_000));
  expect(lost).toContain("unmeasured");
  expect(lost).toContain("edges lost");
  expect(await labels(page, view, await xOf(view, 930_000))).toContain("low at least 625.00 µs\nedges lost after");
  expect(await labels(page, view, await xOf(view, 1_200_000))).toContain("high at least 5.12500 ms\nedges lost before");
});

test("a cursor where samples were lost or the instrument paused has no value, and nor has the label in the pause", async ({ page }) => {
  // The same recording's V, I and P: the samples lost, and a pause from 1,776,000 to 2,000,000.
  // A sample's time is 960 ticks: the last before the loss ends at 960,000.
  await page.goto(`${VIEW}?open&src=fixtures/energy.tickwave`);
  const view = page.locator("#v");
  const analog = async () => (await view.locator(".readout .line").allTextContents()).map((t) => /^[VIP] A (.+?)(?: B (.+?))?(?: Δ .+)?(?: (?:charge|energy) .+)?$/.exec(t.replace(/\u00a0/g, " "))).filter((m) => m !== null);
  const place = async (tick: number) => {
    await settle(view, tick - 500, tick + 500);
    await view.locator(".plot").focus();
    await page.keyboard.press("Enter");
  };
  await place(984_000);
  await expect.poll(async () => (await analog()).map((m) => m[1])).toEqual(["–", "–", "–"]);
  await place(1_900_000);
  await expect.poll(async () => (await analog()).map((m) => [m[1], m[2]])).toEqual(Array(3).fill(["–", "–"]));
  // The digital rows' labels alone.
  expect((await labels(page, view, await xOf(view, 1_900_000))).filter((s) => !/^(high|low) /.test(s))).toEqual([]);
  // The last tick of a sample's time, and the first past it.
  await page.keyboard.press("Escape");
  await place(959_999);
  await place(960_000);
  await expect.poll(async () => (await analog()).map((m) => [/\d/.test(m[1]), m[2]])).toEqual(Array(3).fill([true, "–"]));
});

test("a range whose ends read alike to the channel's digits reads as one value", async ({ page }) => {
  // The whole energy capture, two or three of I's samples a pixel. I steps by 250 µA every 50 pairs
  // and varies by under a µA between: across a step a pixel reads a range, within one its ends
  // often read alike to I's four digits.
  await page.goto(`${VIEW}?open&src=fixtures/energy.tickwave`);
  const view = page.locator("#v");
  await settle(view);
  const y = await rowY(view, 1);
  const box = (await view.locator(".plot").boundingBox())!;
  const seen = new Set<string>();
  // Where it reads as one value its point is a dot, not a bar over the pixel's range.
  const marks = new Set<string>();
  for (let x = box.x + 60; x < box.x + 480; x += 1) {
    await page.mouse.move(x, y);
    if (!(await probe(view).isVisible())) continue;
    const text = await read(view);
    seen.add(text);
    if (/^[\d.]+ mA$/.test(text)) {
      const m = await view.locator(".point").boundingBox();
      marks.add(m ? `${Math.round(m.width)}x${Math.round(m.height)}` : `none for ${text}`);
    }
  }
  expect([...seen].some((s) => / to /.test(s))).toBe(true);
  expect([...seen].filter((s) => /^(.+) to \1$/.test(s))).toEqual([]);
  expect([...marks]).toEqual(["6x6"]);
});

/** The energy capture in a view 1,600 px tall: its analog rows, V, I and P, take the height. */
const TALL = `${VIEW}?open&src=fixtures/energy.tickwave&style=${encodeURIComponent("height: 1600px")}`;

test("in a tall analog row the label sits inside it, beside the pointer at its height", async ({ page }) => {
  await page.goto(TALL);
  const view = page.locator("#v");
  // Ticks 40,000 to 100,000: I holds its second step, 1.25 mA, from 48,000 to 96,000, most of the
  // plot's width, and its trace runs under the middle of the row from the plot's left to there. A
  // label beside the pointer at its height keeps clear of it however wide the font sets it. Over
  // the whole capture I steps every 20 px or so, and whether a label fits between the steps
  // depends on the font.
  await settle(view, 40_000, 100_000);
  const ends = async () =>
    Promise.all([0, 1].map(async (i) => {
      const b = (await view.locator('[part="row-handle"]').nth(i).boundingBox())!;
      return b.y + b.height / 2;
    }));
  // I, from V's lower edge to its own, scrolled to the middle of the screen; the pointer halfway
  // down it, a third of the way across.
  const [a, b] = await ends();
  await scrollPage(page, (a + b) / 2 - page.viewportSize()!.height / 2);
  const [vEnd, iEnd] = await ends();
  const p = (await view.locator(".plot").boundingBox())!;
  const [x, y] = [p.x + p.width / 3, (vEnd + iEnd) / 2];
  await page.mouse.move(x, y);
  await expect(probe(view)).toContainText("mA");
  const label = (await probe(view).boundingBox())!;
  expect(label.x + label.width <= x - 10 || label.x >= x + 10).toBe(true);
  expect(label.y).toBeGreaterThanOrEqual(vEnd);
  expect(label.y + label.height).toBeLessThanOrEqual(iEnd);
  // At the pointer's height, to the pixel each is set on: Firefox moves the pointer to a whole CSS
  // pixel, and the label sits on a device pixel.
  expect(Math.abs(label.y + label.height / 2 - y), `the label's middle against the pointer at ${y}`).toBeLessThan(2);
});

test("in a tall view scrolled so its far edge is off screen, the label stays on screen beside its row, and hides when the page scrolls", async ({ page }) => {
  await page.goto(TALL);
  const view = page.locator("#v");
  await settle(view, 0, 2_880_000);
  await view.locator('[part="row-handle"]').nth(5).press("End");
  // DIO0's lower edge, and P's under it: P is taller than what the screen shows under it.
  const end = async (i: number) => {
    const b = (await view.locator('[part="row-handle"]').nth(i).boundingBox())!;
    return b.y + b.height / 2;
  };
  // Scrolled, and the scroll's event handled before the pointer moves.
  await page.evaluate(async (top) => {
    window.scrollBy(0, top - 300);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  }, await end(4));
  const [dioEnd, pEnd] = [await end(4), await end(5)];
  const screen = page.viewportSize()!.height;
  expect(pEnd).toBeGreaterThan(screen);
  // Low in what shows of P, beside the pointer, inside the screen and P.
  const p = (await view.locator(".plot").boundingBox())!;
  const x = p.x + p.width / 3;
  await page.mouse.move(x, screen - 10);
  await expect(probe(view)).toBeVisible();
  const label = (await probe(view).boundingBox())!;
  expect(label.y).toBeGreaterThanOrEqual(dioEnd);
  expect(label.y + label.height).toBeLessThanOrEqual(screen);
  expect(label.x + label.width <= x - 10 || label.x >= x + 10).toBe(true);
  // The page scrolls under the still pointer: the label hides until the pointer moves, here back
  // into what shows of P, 40 px higher now.
  await page.evaluate(() => window.scrollBy(0, 40));
  await expect(probe(view)).toBeHidden();
  await page.mouse.move(x, screen - 60);
  await expect(probe(view)).toBeVisible();
});

test("in a tall row whose top has scrolled under the stuck toolbar, the label stays under the toolbar", async ({ page }) => {
  await page.goto(TALL);
  const view = page.locator("#v");
  // The capture's pause, from 1,776,000 to 2,000,000 ticks, takes most of the plot's width.
  await settle(view, 1_700_000, 2_060_000);
  // V, the first row, its top scrolled 100 px past the toolbar's foot, the toolbar stuck at the
  // window's top over it.
  const plot = (await view.locator(".plot").boundingBox())!;
  const bar = (await view.locator(".toolbar").boundingBox())!;
  await scrollPage(page, plot.y - bar.height + 100);
  const stuck = (await view.locator(".toolbar").boundingBox())!;
  expect(stuck.y).toBe(0);
  // The pointer in V, just under the toolbar and just past the pause, which leaves room for the
  // label at its height: that would reach up under the toolbar.
  await page.mouse.move(await xOf(view, 2_006_000), stuck.height + 4);
  await expect(probe(view)).toBeVisible();
  expect((await probe(view).boundingBox())!.y).toBeGreaterThanOrEqual(stuck.height);
});

test("a plot of one short row reads over the time axis, on one line", async ({ page }) => {
  // SWCLK alone: one lane, no room above or below it for the label.
  await page.goto(`${VIEW}?open&channels=SWCLK`);
  const view = page.locator("#v");
  await settle(view, 376_719_200, 376_721_000);
  const p = (await view.locator(".plot").boundingBox())!;
  const lane = (await view.locator('[part="row-handle"]').first().boundingBox())!;
  await page.mouse.move(await xOf(view, 376_719_700), lane.y - 6);
  await expect(probe(view)).toContainText("low 627 ns");
  expect(await probe(view).innerText()).toMatch(/^low 627\sns, period /);
  const label = (await probe(view).boundingBox())!;
  // Over the axis band, the plot's last 24 px, inside the plot.
  const middle = label.y + label.height / 2;
  expect(middle).toBeGreaterThan(p.y + p.height - 24);
  expect(label.y + label.height).toBeLessThanOrEqual(p.y + p.height);
});

test("in a tall view inside a box that scrolls, the label stays inside what the box shows", async ({ page }) => {
  await page.goto(TALL);
  const view = page.locator("#v");
  await settle(view, 0, 2_880_000);
  // The view in a box 500 px tall that scrolls, scrolled so DIO0's lower edge is 200 px down it:
  // P runs on past the box's lower edge, which is on the page's screen.
  await page.evaluate(() => {
    const box = Object.assign(document.createElement("div"), { id: "box" });
    box.style.cssText = "height: 500px; overflow: auto; margin-top: 20px";
    document.body.prepend(box);
    box.append(document.querySelector("#v")!);
  });
  await settle(view);
  await view.locator('[part="row-handle"]').nth(5).press("End");
  const box = (await page.locator("#box").boundingBox())!;
  const dio = async () => {
    const b = (await view.locator('[part="row-handle"]').nth(4).boundingBox())!;
    return b.y + b.height / 2;
  };
  await page.evaluate(async (by) => {
    document.querySelector("#box")!.scrollBy(0, by);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  }, (await dio()) - box.y - 200);
  const p = (await view.locator(".plot").boundingBox())!;
  const x = p.x + p.width / 3;
  await page.mouse.move(x, box.y + box.height - 10);
  await expect(probe(view)).toBeVisible();
  const label = (await probe(view).boundingBox())!;
  expect(label.y).toBeGreaterThanOrEqual(await dio());
  expect(label.y + label.height).toBeLessThanOrEqual(box.y + box.height);
  // The box scrolls under the still pointer, moving the plot: the label hides.
  await page.evaluate(async () => {
    document.querySelector("#box")!.scrollBy(0, 40);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
  await expect(probe(view)).toBeHidden();
});

/** The energy capture with ink red and its trace blue, so each tells apart on the canvas, in a view
 * of `style`. */
const INKED = (style = "") =>
  `${VIEW}?open&src=fixtures/energy.tickwave&series=t&style=${encodeURIComponent(`${style}; --ink: rgb(220, 0, 0); --series-t: rgb(0, 0, 230)`)}`;

/** Over a viewport rect of the plot's canvas, once a frame has drawn what the pointer did: its ink
 * pixels, red and all but opaque, and the box they fill; its trace's, blue, and theirs; the sum of
 * its pixels' alpha, which a wash, ink at a low alpha, raises; and the share of them with any. */
async function canvasIn(view: Locator, r: { x: number; y: number; width: number; height: number }) {
  return view.evaluate(async (v, r) => {
    await new Promise((f) => requestAnimationFrame(() => requestAnimationFrame(f)));
    const c = v.shadowRoot!.querySelector("canvas")!;
    const b = c.getBoundingClientRect();
    const s = c.width / b.width;
    const [x0, y0] = [Math.max(0, Math.round((r.x - b.x) * s)), Math.max(0, Math.round((r.y - b.y) * s))];
    const [w, h] = [Math.max(1, Math.min(c.width - x0, Math.round(r.width * s))), Math.max(1, Math.min(c.height - y0, Math.round(r.height * s)))];
    const d = c.getContext("2d")!.getImageData(x0, y0, w, h).data;
    let [ink, trace, alphas, any] = [0, 0, 0, 0];
    type Box = { x0: number; y0: number; x1: number; y1: number };
    let [box, traced]: (Box | null)[] = [null, null];
    const grow = (o: Box | null, x: number, y: number): Box =>
      o ? { x0: Math.min(o.x0, x), y0: Math.min(o.y0, y), x1: Math.max(o.x1, x), y1: Math.max(o.y1, y) } : { x0: x, y0: y, x1: x, y1: y };
    for (let i = 0; i < d.length; i += 4) {
      const [red, g, blue, alpha] = [d[i], d[i + 1], d[i + 2], d[i + 3]];
      alphas += alpha;
      if (alpha > 0) any++;
      if (alpha < 200) continue;
      const [x, y] = [b.x + (x0 + ((i / 4) % w)) / s, b.y + (y0 + Math.floor(i / 4 / w)) / s];
      if (red > blue + 80 && red > g + 80) {
        ink++;
        box = grow(box, x, y);
      } else if (blue > red + 80 && blue > g + 80) {
        trace++;
        traced = grow(traced, x, y);
      }
    }
    return { ink, trace, box, traced, alphas, covered: any / (w * h) };
  }, r);
}

/** Row `i`'s top and bottom, from the handles at the rows' lower edges. */
async function rowSpan(view: Locator, i: number): Promise<[number, number]> {
  const ends = await view.locator('[part="row-handle"]').evaluateAll((hs) => hs.map((h) => {
    const r = h.getBoundingClientRect();
    return r.y + r.height / 2;
  }));
  return [i === 0 ? (await view.locator(".plot").boundingBox())!.y : ends[i - 1], ends[i]];
}

test("a row tall enough for the label inside it isn't washed while it is read, its name lit; a short row is washed", async ({ page }) => {
  await page.goto(INKED("height: 1600px"));
  const view = page.locator("#v");
  await settle(view, 0, 2_880_000);
  // DIO0 as low as it goes: left to itself it would share the view's height.
  await view.locator('[part="row-handle"]').nth(4).press("Home");
  const [iTop, iEnd] = await rowSpan(view, 1);
  await scrollPage(page, (iTop + iEnd) / 2 - page.viewportSize()!.height / 2);
  const p = (await view.locator(".plot").boundingBox())!;
  // A band along the row's top, left of the pointer and its point mark; and the ink in the name's
  // place.
  const edge = async (i: number) => {
    const [top] = await rowSpan(view, i);
    return canvasIn(view, { x: p.x + 100, y: top + 5, width: 200, height: 4 });
  };
  const named = async (i: number) => {
    const [top, end] = await rowSpan(view, i);
    return (await canvasIn(view, { x: p.x, y: top, width: 40, height: end - top })).ink;
  };
  const [iEdge, dioEdge] = [await edge(1), await edge(4)];
  expect(await named(1)).toBe(0);
  const [top, end] = await rowSpan(view, 1);
  await page.mouse.move(p.x + p.width / 3, (top + end) / 2);
  await expect(probe(view)).toContainText("mA");
  expect((await edge(1)).alphas).toBe(iEdge.alphas);
  expect(await named(1)).toBeGreaterThan(0);
  // DIO0 is washed while read, all across, not only where the pulse's marks draw.
  await scrollPage(page, (await rowSpan(view, 4))[0] - page.viewportSize()!.height / 2);
  const [dTop, dEnd] = await rowSpan(view, 4);
  await page.mouse.move(p.x + p.width / 3, (dTop + dEnd) / 2);
  await expect(probe(view)).toBeVisible();
  expect(dioEdge.covered).toBeLessThan(0.3);
  expect((await edge(4)).covered).toBeGreaterThan(0.8);
});

test("an analog reading marks its point over the trace in ink: a dot on a value, a bar over a range, nothing over lost samples", async ({ page }) => {
  // I's samples every 960 ticks, 200 px apart here: sample 50, at 48,000, reads 1.251 mA.
  await page.goto(INKED());
  const view = page.locator("#v");
  const point = view.locator(".point");
  await settle(view, 45_120, 50_880);
  const p = (await view.locator(".plot").boundingBox())!;
  const [top, end] = await rowSpan(view, 1);
  const row = { x: p.x, y: top, width: p.width, height: end - top };
  // Between samples 50 and 51: a dot on sample 50's own point, where the line through them runs.
  const x50 = await xOf(view, 48_000);
  await page.mouse.move(x50 + 60, (top + end) / 2);
  await expect(probe(view)).toHaveText(/^1\.251\smA$/);
  await expect(point).toBeVisible();
  const dot = (await point.boundingBox())!;
  expect([dot.width, dot.height]).toEqual([6, 6]);
  expect(Math.abs(dot.x + 3 - x50)).toBeLessThan(1);
  expect(await point.evaluate((e) => getComputedStyle(e).backgroundColor)).toBe("rgb(220, 0, 0)");
  // On the line: the trace's pixels where the dot is.
  const under = await canvasIn(view, dot);
  expect(under.trace).toBeGreaterThan(0);
  // Gone with the reading.
  await page.mouse.move(0, 0);
  await expect(probe(view)).toBeHidden();
  await expect(point).toBeHidden();
  // Over lost samples, nothing.
  await settle(view, 850_000, 1_300_000);
  await page.mouse.move(await xOf(view, 984_000), (top + end) / 2);
  await expect(probe(view)).toHaveText("unmeasured");
  await expect(point).toBeHidden();
  // The whole capture, two or three samples a pixel: across a step of 250 µA, a bar over the
  // pixel's range, a third of the row's, over the trace.
  await settle(view);
  for (let x = p.x + 80; x < p.x + 480; x += 1) {
    await page.mouse.move(x, (top + end) / 2);
    const m = /^([\d.]+) mA to ([\d.]+) mA$/.exec(await read(view));
    if (m && Number(m[2]) - Number(m[1]) > 0.2) {
      const bar = (await point.boundingBox())!;
      expect(bar.width).toBe(3);
      expect(bar.height).toBeGreaterThan(row.height / 5);
      expect(Math.abs(bar.x + 1.5 - (Math.floor(x - p.x) + 0.5 + p.x))).toBeLessThan(1);
      expect((await canvasIn(view, bar)).trace).toBeGreaterThan(0);
      return;
    }
  }
  throw new Error("no range across a step read");
});

test("in a tall digital row the label sits inside it, beside the pointer, clear of what it draws", async ({ page }) => {
  // DIO0 400 px tall, low from 1,500,000 to 2,500,000 ticks; the pointer halfway down it.
  await page.goto(INKED("height: 1600px"));
  const view = page.locator("#v");
  await settle(view, 1_200_000, 2_800_000);
  await view.locator('[part="row-handle"]').nth(4).focus();
  await page.keyboard.press("End");
  await settle(view);
  const [top0, end0] = await rowSpan(view, 4);
  await scrollPage(page, (top0 + end0) / 2 - page.viewportSize()!.height / 2);
  const [top, end] = await rowSpan(view, 4);
  expect(end - top).toBeGreaterThan(390);
  const x = await xOf(view, 2_000_000);
  await page.mouse.move(x, (top + end) / 2);
  // Its width sits on its span, so the label holds the rest.
  await expect(probe(view)).toContainText("1/width 96.00000 Hz");
  for (const y of [(top + end) / 2, end - 12]) {
    // Halfway down, and low, by the low level and the width's span and figure over it.
    await page.mouse.move(x, y);
    await expect(probe(view)).toContainText("1/width 96.00000 Hz");
    const label = (await probe(view).boundingBox())!;
    expect(label.y).toBeGreaterThanOrEqual(top);
    expect(label.y + label.height).toBeLessThanOrEqual(end);
    expect(label.x + label.width <= x - 10 || label.x >= x + 10).toBe(true);
    const under = await canvasIn(view, label);
    expect([under.ink, under.trace]).toEqual([0, 0]);
  }
});

test("in a tall digital row crowded on both sides of the pointer, the label goes beside the row", async ({ page }) => {
  // identify-swd's SWCLK 400 px tall, from 376.8 to 379 ms: bursts of clocks a pixel crowds, and
  // between two of them at 377.9 ms a high of 57.536 µs, narrower than the label.
  await page.goto(`${VIEW}?open&channels=${encodeURIComponent("SWCLK SWDIO")}`);
  const view = page.locator("#v");
  await settle(view, 376_800_000, 379_000_000);
  await view.locator('[part="row-handle"]').first().focus();
  await page.keyboard.press("End");
  await settle(view);
  const [top, end] = await rowSpan(view, 0);
  await page.mouse.move(await xOf(view, 377_900_000), (top + end) / 2);
  await expect(probe(view)).toContainText("high 57.536");
  const label = (await probe(view).boundingBox())!;
  expect(label.y >= end || label.y + label.height <= top).toBe(true);
});

test("a scroll in a box that doesn't hold the view leaves the label", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const view = page.locator("#v");
  await settle(view, 376_719_200, 376_721_000);
  await page.evaluate(() => {
    const box = Object.assign(document.createElement("div"), { id: "other" });
    box.style.cssText = "height: 60px; overflow: auto";
    box.append(Object.assign(document.createElement("div"), { style: "height: 600px" }));
    document.body.append(box);
  });
  const lane = (await view.locator('[part="row-handle"]').first().boundingBox())!;
  await page.mouse.move(await xOf(view, 376_719_700), lane.y - 6);
  await expect(probe(view)).toContainText("low 627 ns");
  await page.evaluate(async () => {
    document.querySelector("#other")!.scrollBy(0, 100);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
  expect(await page.evaluate(() => document.querySelector("#other")!.scrollTop)).toBe(100);
  await expect(probe(view)).toBeVisible();
});

test("zoomed in so samples stand farther apart than the label is wide, the label keeps off the line between them", async ({ page }) => {
  // I in the tall view, samples 47 to 53, 200 px apart: from sample 49 (1.000 mA) to 50 (1.251) the
  // line climbs. The pointer sits at the height it crosses halfway between them, 50 px past there,
  // where a label to its left would cover the crossing.
  await page.goto(INKED("height: 1600px"));
  const view = page.locator("#v");
  await settle(view, 45_120, 50_880);
  const [top0, end0] = await rowSpan(view, 1);
  await scrollPage(page, (top0 + end0) / 2 - page.viewportSize()!.height / 2);
  const [top, end] = await rowSpan(view, 1);
  const [x49, x50] = [await xOf(view, 47_040), await xOf(view, 48_000)];
  const at = async (x: number) => {
    const t = (await canvasIn(view, { x, y: top, width: 1, height: end - top })).traced!;
    return (t.y0 + t.y1) / 2;
  };
  const x = (x49 + x50) / 2 + 50;
  await page.mouse.move(x, ((await at(x49 - 20)) + (await at(x50 + 20))) / 2);
  await expect(probe(view)).toContainText("mA");
  const label = (await probe(view).boundingBox())!;
  expect(label.y).toBeGreaterThanOrEqual(top);
  expect(label.y + label.height).toBeLessThanOrEqual(end);
  const under = await canvasIn(view, label);
  expect([under.ink, under.trace]).toEqual([0, 0]);
});

test("a digital row between its readings' heights keeps its wash and its label's side as the label's lines change", async ({ page }) => {
  // identify-swd's SWCLK 232 px tall, from 376.8 to 379 ms: a crowded pixel reads 3 lines, the high
  // of 57.536 µs at 377.9 ms 5. Three of the first fit the row, three of the second don't; three of
  // the tallest a digital row gives, 6 lines, don't either.
  await page.goto(`${VIEW}?open&channels=${encodeURIComponent("SWCLK SWDIO")}`);
  const view = page.locator("#v");
  await settle(view, 376_800_000, 379_000_000);
  const handle = view.locator('[part="row-handle"]').first();
  await handle.focus();
  await page.keyboard.press("Home");
  for (let i = 0; i < 13; i++) await page.keyboard.press("Shift+ArrowDown");
  await settle(view);
  const [, end] = await rowSpan(view, 0);
  expect(await handle.getAttribute("aria-valuenow")).toBe("232");
  const top = end - 232;
  const p = (await view.locator(".plot").boundingBox())!;
  const band = async () => (await canvasIn(view, { x: p.x + 100, y: top + 5, width: 200, height: 4 })).alphas;
  const before = await band();
  const seen = async () => ({ lines: (await read(view)).split("\n").length, label: (await probe(view).boundingBox())!, washed: (await band()) > before });
  let crowded = null;
  for (let x = p.x + 60; x < p.x + p.width / 2 && !crowded; x += 3) {
    await page.mouse.move(x, (top + end) / 2);
    if ((await read(view)).endsWith("zoom in to measure")) crowded = await seen();
  }
  await page.mouse.move(await xOf(view, 377_900_000), (top + end) / 2);
  await expect(probe(view)).toContainText("high 57.536");
  const pulse = await seen();
  expect([crowded!.lines, pulse.lines]).toEqual([3, 5]);
  const beside = (l: { y: number; height: number }) => l.y >= end || l.y + l.height <= top;
  expect([crowded!.washed, beside(crowded!.label)]).toEqual([true, true]);
  expect([pulse.washed, beside(pulse.label)]).toEqual([true, true]);
});

test("an analog row read first doesn't lend a digital row its tallest label", async ({ page }) => {
  // DIO0 152 px tall: three of I's labels, one line each, fit it; three of a digital row's tallest,
  // six lines, don't. Read after I, it stays washed, its label beside it.
  await page.goto(`${VIEW}?open&src=fixtures/energy.tickwave`);
  const view = page.locator("#v");
  await settle(view, 1_200_000, 2_800_000);
  const handle = view.locator('[part="row-handle"]').nth(4);
  await handle.focus();
  await page.keyboard.press("Home");
  for (let i = 0; i < 8; i++) await page.keyboard.press("Shift+ArrowDown");
  await settle(view);
  expect(await handle.getAttribute("aria-valuenow")).toBe("152");
  const [, end0] = await rowSpan(view, 4);
  await scrollPage(page, end0 - 76 - page.viewportSize()!.height / 2);
  const [, end] = await rowSpan(view, 4);
  const top = end - 152;
  const p = (await view.locator(".plot").boundingBox())!;
  const band = async () => (await canvasIn(view, { x: p.x + 100, y: top + 5, width: 200, height: 4 })).alphas;
  const before = await band();
  const [iTop, iEnd] = await rowSpan(view, 1);
  await page.mouse.move(p.x + p.width / 3, (iTop + iEnd) / 2);
  await expect(probe(view)).toContainText("mA");
  await page.mouse.move(await xOf(view, 2_000_000), (top + end) / 2);
  await expect(probe(view)).toContainText("1/width 96.00000 Hz");
  const label = (await probe(view).boundingBox())!;
  expect(label.y >= end || label.y + label.height <= top).toBe(true);
  expect(await band()).toBeGreaterThan(before);
});

test("the point mark hides where the sample read lies left of the plot", async ({ page }) => {
  // I's samples 960 ticks apart, 200 px here. From 47,500 the first on the plot is sample 50, at
  // 48,000; just inside the plot's left edge the pointer reads sample 49's value, at 47,040, a
  // dot that would sit over the names column.
  await page.goto(INKED());
  const view = page.locator("#v");
  await settle(view, 47_500, 53_260);
  const [top, end] = await rowSpan(view, 1);
  await page.mouse.move((await xOf(view, 47_500)) + 3, (top + end) / 2);
  await expect(probe(view)).toHaveText(/^1\.000\smA$/);
  await expect(view.locator(".point")).toBeHidden();
  // Past sample 50, its dot on it.
  await page.mouse.move((await xOf(view, 48_000)) + 20, (top + end) / 2);
  await expect(probe(view)).toHaveText(/^1\.251\smA$/);
  await expect(view.locator(".point")).toBeVisible();
});

test("under a short analog row the label sits beside the pointer's x, clear of the row under it there", async ({ page }) => {
  // I at its least, 40 px, a third of a 1-line label's three: its label goes under it, over the
  // rows below, to the pointer's left.
  await page.goto(`${VIEW}?open&src=fixtures/energy.tickwave`);
  const view = page.locator("#v");
  await settle(view, 0, 2_880_000);
  const handle = view.locator('[part="row-handle"]').nth(1);
  await handle.focus();
  await page.keyboard.press("Home");
  await settle(view);
  expect(await handle.getAttribute("aria-valuenow")).toBe("40");
  const [, end] = await rowSpan(view, 1);
  const top = end - 40;
  const p = (await view.locator(".plot").boundingBox())!;
  const x = p.x + p.width / 2;
  await page.mouse.move(x, (top + end) / 2);
  await expect(probe(view)).toContainText("mA");
  const label = (await probe(view).boundingBox())!;
  expect(label.y >= end || label.y + label.height <= top).toBe(true);
  expect(label.x + label.width).toBeLessThanOrEqual(x - 10);
});
