// What opens under an analog channel's row in the list A to B once its name is pressed: how long its
// rises and falls take between two levels. OUT's slopes are a whole number of samples of 1 us long,
// as test/swings.test.ts times them.

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import { saleaeAnalog, slopes } from "../test/saleae.ts";
import { holdCounts } from "./held.ts";
import { flag, measure, openMeasure, row, saidOf } from "./measures.ts";
import { list } from "./shelf.ts";

const { volts, starts } = slopes();
/** A sample's time in the merge's ticks of 1 ns. */
const EVERY = 1000;
/** All of it but for the first and last us. */
const [A, B] = [EVERY, (volts.length - 2) * EVERY];

const tickwave = (...args: string[]) => execFileSync("../target/release/tickwave", args, { stdio: "ignore" });

/** `channels`, in volts, a sample a us. */
function analog(info: TestInfo, channels: Readonly<Record<string, Float32Array>>): string {
  const folder = info.outputPath("export");
  mkdirSync(folder, { recursive: true });
  Object.values(channels).forEach((volts, i) => writeFileSync(`${folder}/analog_${i}.bin`, saleaeAnalog(1_000_000, volts)));
  const named = Object.keys(channels).flatMap((name, i) => ["--channel", `analog_${i}=${name}`, "--unit", `${name}=V`]);
  tickwave("convert", "saleae", folder, ...named, "-o", info.outputPath("analog.tickwave"));
  return info.outputPath("analog.tickwave");
}

/** OUT, REF, which stays where it is, and the wires of middle-gap. */
function made(info: TestInfo): string {
  const to = info.outputPath("slopes.tickwave");
  tickwave("merge", analog(info, { OUT: volts, REF: volts.map(() => 0.25) }), "fixtures/middle-gap.tickwave", "-o", to);
  return to;
}

const opens = (view: Locator, name: string) => row(view, name).getByRole("button", { name, exact: true });
/** What is said under the rows, a line each: of the heads, the rises and the falls. */
const under = (view: Locator) => async () =>
  (await measure(view).locator(".swings tr").evaluateAll((rows) => rows.map((tr) =>
    [...tr.children].filter((td) => !(td as HTMLElement).hidden).map((td) => (td.querySelector("input") ? "" : (td.textContent ?? ""))).filter((t) => t !== "").join(" | ")))).map((s) => s.replaceAll("\u00a0", " "));
const TIMED = ["1 rise turned back | shortest | median | longest", "900 mV | 3 rises | 8 µs | 16 µs | 32 µs", "100 mV | 3 falls | 5 µs | 5 µs | 8 µs"];
const level = (view: Locator, which: "Lower" | "Higher") => measure(view).getByRole("textbox", { name: `${which} level of OUT` });
const set = (view: Locator, start: number, end: number) => view.evaluate((v, s) => void ((v as unknown as { selection: unknown }).selection = s), { start, end });
const windowOf = (view: Locator) => view.evaluate(async (v) => {
  const e = v as unknown as { window: { start: number; end: number }; settled(): Promise<void> };
  await e.settled();
  return e.window;
});

/** What the view shows, in samples. */
async function samples(view: Locator): Promise<[from: number, to: number]> {
  const { start, end } = await windowOf(view);
  return [start / EVERY, end / EVERY];
}

async function type(view: Locator, which: "Lower" | "Higher", text: string): Promise<void> {
  await level(view, which).click();
  await level(view, which).fill(text);
  await level(view, which).press("Enter");
}

/** The list A to B, from `a` to `b` of the recording at `path`. */
async function listOf(page: Page, path: string, a: number, b: number): Promise<Locator> {
  const body = readFileSync(path);
  await page.route("**/fixtures/slopes.tickwave", (r) => r.fulfill({ body, contentType: "application/octet-stream" }));
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/slopes.tickwave");
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await windowOf(view);
  await set(view, a, b);
  await openMeasure(view);
  return view;
}

/** That over the slopes. */
async function listed(page: Page, info: TestInfo, open = true): Promise<Locator> {
  const view = await listOf(page, made(info), A, B);
  if (!open) return view;
  await opens(view, "OUT").click();
  await expect.poll(under(view)).toEqual(TIMED);
  return view;
}

/** Where a line `down` the way from the trace's highest to its lowest lies: 3 px are left above and below. */
const lineAt = (down: number) => Math.floor(3 + down * (4 * 26 - 1 - 6));

/** The heights of the dashed lines on OUT's trace, from its top. */
const dashes = (view: Locator) => row(view, "OUT").locator("canvas").evaluate((c: HTMLCanvasElement) => {
  const ctx = c.getContext("2d")!;
  const at = new Set<number>();
  // Before A the trace is on its lowest, with nothing else above it but the lines.
  const wide = Math.floor(c.width * 0.08);
  const { data } = ctx.getImageData(0, 0, wide, c.height);
  for (let y = 0; y < c.height; y++) {
    let drawn = 0;
    for (let x = 0; x < wide; x++) if (data[4 * (y * wide + x) + 3] > 0) drawn++;
    // A dash of 4 and a gap of 3.
    if (drawn > wide * 0.4 && drawn < wide * 0.8) at.add(Math.floor(y * (c.clientHeight / c.height)));
  }
  return [...at];
});

test("an analog channel's rises and falls are timed once its name is pressed, and drawn between their levels; pressed again, not", async ({ page }, info) => {
  const view = await listed(page, info, false);
  await page.evaluate(() => {
    const post = Worker.prototype.postMessage;
    const w = window as unknown as { asked: string[] };
    w.asked = [];
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      w.asked.push(JSON.stringify(m));
      (post as (...a: unknown[]) => void).call(this, m, ...rest);
    };
  });
  const asked = () => page.evaluate(() => (window as unknown as { asked: string[] }).asked.filter((m) => m.includes('"swings"')).length);
  await set(view, A, B - EVERY);
  await expect.poll(saidOf(view, "OUT")).toMatch(/ \| 380 mV$/);
  expect(await asked()).toBe(0);
  // A wire's edges take no time.
  await expect(measure(view).locator(".opens")).toHaveText(["OUT", "REF"]);
  await expect(opens(view, "OUT")).toHaveAttribute("title", "Rise and fall times of OUT");
  await opens(view, "OUT").focus();
  await page.keyboard.press("Enter");
  await expect(opens(view, "OUT")).toBeFocused();
  await expect(opens(view, "OUT")).toHaveAttribute("aria-expanded", "true");
  await expect(opens(view, "OUT")).toHaveAttribute("title", "Shut the rise and fall times");
  await expect.poll(under(view)).toEqual(TIMED);
  expect(await asked()).toBe(1);
  // Its trace has the room of all four rows, and a line a tenth of the way from either end.
  const canvas = row(view, "OUT").locator("canvas");
  expect((await canvas.boundingBox())!.height).toBe(4 * 26 - 1);
  await expect.poll(() => dashes(view)).toEqual([0.1, 0.9].map(lineAt));
  await page.keyboard.press("Enter");
  await expect(measure(view).locator(".swings")).toHaveCount(0);
  await expect.poll(async () => (await canvas.boundingBox())!.height).toBe(25);
  await expect.poll(() => dashes(view)).toEqual([]);
  // One that stays where it is has nothing to time between.
  await opens(view, "REF").click();
  await expect.poll(under(view)).toEqual(["shortest | median | longest", "stays at one value", ""]);
});

test("a press on a time goes to the slope it is of, and pressed again back", async ({ page }, info) => {
  const view = await listed(page, info);
  // A slope begins at 0 V, and a tenth of it lies before 100 mV.
  for (const [goes, title, slope, before, lasts] of [
    ["rise-longest", "Show the longest rise", 0, 4, 32],
    ["rise-median", "Show the median rise", 4, 2, 16],
    ["fall-median", "Show the median fall", 1, 0, 5],
    ["fall-longest", "Show the longest fall", 3, 1, 8],
  ] as const) {
    const figure = measure(view).locator(`[data-goes=${goes}]`);
    await expect(figure).toHaveAttribute("title", title);
    await figure.click();
    await expect(figure).toHaveAttribute("aria-pressed", "true");
    const from = starts[slope] + before;
    const [start, end] = await samples(view);
    // As much of it in sight as the list's other figures have, the slope in the middle.
    expect((start + end) / 2, goes).toBeCloseTo(from + lasts / 2, 0);
    expect(end - start, goes).toBeGreaterThan(lasts);
    expect(end - start, goes).toBeLessThan(3 * lasts);
  }
  await expect(measure(view).locator(".go[aria-pressed=true]")).toHaveCount(1);
  // The one that turned back got to 0.6 V at sample 35.
  const turned = measure(view).getByRole("button", { name: "1 rise", exact: true });
  await expect(turned).toHaveAttribute("title", "1 rise turned back, at 600\u00a0mV the farthest");
  const before = await windowOf(view);
  await turned.click();
  await expect(turned).toHaveAttribute("aria-pressed", "true");
  const [start, end] = await samples(view);
  expect((start + end) / 2).toBeCloseTo(35, 0);
  await turned.click();
  expect(await windowOf(view)).toEqual(before);
});

test("the levels are the reader's to type, in percent or in volts, and one that can't be read says so and leaves the times as they are", async ({ page }, info) => {
  const view = await listed(page, info);
  await type(view, "Higher", "0.5 V");
  // The one that turned back at 0.6 V is a rise to there, and a fall from there. A level in volts has no value beside it.
  await expect.poll(under(view)).toEqual(["shortest | median | longest", "4 rises | 4 µs | 4 µs | 16 µs", "100 mV | 4 falls | 3 µs | 3 µs | 4 µs"]);
  await expect.poll(() => dashes(view)).toEqual([0.5, 0.9].map(lineAt));
  // A number alone is in what stood there.
  await type(view, "Higher", "0.9");
  await expect(level(view, "Higher")).toHaveValue("0.9\u00a0V");
  await expect.poll(under(view)).toEqual([TIMED[0], TIMED[1].slice("900 mV | ".length), TIMED[2]]);
  await type(view, "Lower", "50");
  const half = "3 rises | 4 µs | 8 µs | 16 µs";
  await expect.poll(async () => (await under(view)())[1]).toBe(half);
  const why = measure(view).locator(".swings .why:not(:empty)");
  await type(view, "Lower", "half");
  await expect(why).toHaveText("Not a level, such as 10\u00a0% or 0.8\u00a0V");
  await expect(level(view, "Lower")).toHaveAttribute("aria-invalid", "true");
  expect((await under(view)())[1]).toBe(half);
  await level(view, "Lower").press("Escape");
  await expect(level(view, "Lower")).toBeFocused();
  await expect(why).toHaveCount(0);
  await expect(level(view, "Lower")).toHaveValue("50\u00a0%");
  await expect(list(view)).toBeVisible();
  // Left by the keyboard before it is taken, what was typed goes; the focus lost to nothing, as a
  // phone's keyboard put away has it, takes it.
  await level(view, "Lower").fill("20 %");
  await level(view, "Lower").press("Tab");
  await expect(level(view, "Lower")).toHaveValue("50\u00a0%");
  await level(view, "Lower").fill("900 mV");
  await level(view, "Lower").evaluate((f: HTMLInputElement) => f.blur());
  await expect.poll(under(view)).toEqual(["shortest | median | longest", "both levels are the same", ""]);
  await expect.poll(() => dashes(view)).toEqual([]);
});

test("one that B cuts off is said and not timed, and the levels stay wherever the cursors go; the list opened again times nothing before it is asked to", async ({ page }, info) => {
  const view = await listed(page, info);
  // In the midst of the last fall but one.
  await set(view, A, (starts[3] + 5) * EVERY);
  await expect.poll(under(view)).toEqual(["1 rise turned back, 1 cut off | shortest | median | longest", "900 mV | 2 rises | 8 µs | 8 µs | 32 µs", "100 mV | 1 fall | 5 µs | 5 µs | 5 µs"]);
  await expect(measure(view).locator(".turned span")).toHaveAttribute("title", "1 under way at A or B");
  await type(view, "Higher", "50 %");
  const half = async () => (await under(view)())[1];
  await expect.poll(half).toBe("500 mV | 3 rises | 4 µs | 4 µs | 16 µs");
  await list(view).getByRole("button", { name: "Shut the list" }).click();
  await openMeasure(view);
  await expect(measure(view).locator(".swings")).toHaveCount(0);
  await opens(view, "OUT").click();
  await expect(level(view, "Higher")).toHaveValue("50\u00a0%");
  await expect.poll(half).toBe("500 mV | 3 rises | 4 µs | 4 µs | 16 µs");
});

for (const width of [1280, 390]) {
  test(`at ${width}, no figure moves aside for the times, nor do they while B is dragged`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 1000 });
    const view = await listed(page, info, false);
    /** Where each figure ends and each row begins, those of the rows under OUT's apart. */
    const places = () => measure(view).evaluate((m) => {
      const px = (x: number) => Math.round(x * 10) / 10;
      const from = m.getBoundingClientRect().top;
      const ends = (of: string) => [...m.querySelectorAll(of)].map((e) => [px(e.getBoundingClientRect().left), px(e.getBoundingClientRect().right)]);
      return { rows: ends("tr.of > *, .heads > *"), tops: [...m.querySelectorAll("tr.of")].map((e) => px(e.getBoundingClientRect().top - from)), under: ends(".swings :is(td, th)"), wide: m.scrollWidth };
    });
    await expect.poll(saidOf(view, "OUT")).toMatch(/ \| 380 mV$/);
    const before = await places();
    const letGo = await holdCounts(page, ["swings"]);
    await opens(view, "OUT").click();
    await expect.poll(under(view)).toEqual(["shortest | median | longest", "… | … | … | …", "… | … | … | …"]);
    const waiting = await places();
    const tall = 3 * (width < 600 ? 34 : 26);
    expect([waiting.rows, waiting.wide]).toEqual([before.rows, before.wide]);
    expect(waiting.tops).toEqual(before.tops.map((y, i) => (i === 0 ? y : y + tall)));
    await letGo();
    await expect.poll(under(view)).toEqual(TIMED);
    expect(await places()).toEqual(waiting);
    // What is under it is within the figures of the row.
    const last = Math.max(...waiting.under.map(([, right]) => right));
    expect(last).toBeLessThanOrEqual((await row(view, "OUT").locator(".trace").boundingBox())!.x + 0.5);
    if (width < 600) return;
    const at = (await flag(view, "b").boundingBox())!;
    await page.mouse.move(at.x + 4, at.y + 4);
    await page.mouse.down();
    for (const by of [5, 20, 40]) {
      await page.mouse.move(at.x + 4 - by, at.y + 4, { steps: 3 });
      await expect.poll(under(view)).toEqual(["shortest | median | longest", "… | … | … | …", "… | … | … | …"]);
      expect((await places()).under).toEqual(waiting.under);
    }
    await page.mouse.up();
    await expect.poll(async () => (await under(view)())[1]).toBe(TIMED[1]);
    expect((await places()).under).toEqual(waiting.under);
  });
}

test("many rises are counted in full, and their times keep off the trace", async ({ page }, info) => {
  const view = await listOf(page, analog(info, { OUT: Float32Array.from({ length: 1_000_000 }, (_, i) => i % 2) }), 0, 999_999);
  await opens(view, "OUT").click();
  const count = measure(view).locator(".rises .way span");
  await expect(count).toHaveText("499,999 rises");
  // None of it is cut off, and it keeps the room after it.
  const [cut, after] = await count.evaluate((e) => [e.scrollWidth - e.clientWidth, e.closest("th")!.getBoundingClientRect().right - e.getBoundingClientRect().right]);
  expect(cut).toBe(0);
  expect(after).toBeGreaterThan(10);
  const last = (await measure(view).locator(".rises > *").last().boundingBox())!;
  expect(last.x + last.width).toBeLessThanOrEqual((await row(view, "OUT").locator(".trace").boundingBox())!.x + 0.5);
});

test("a copy has the times with their levels, in a block after the channels'", async ({ page }, info) => {
  const view = await listed(page, info);
  await page.evaluate(() => {
    navigator.clipboard.writeText = (text: string) => (((window as unknown as { copied: string }).copied = text), Promise.resolve());
  });
  await list(view).getByRole("button", { name: "Copy" }).click();
  await expect(list(view)).toContainText("Copied 4 rows");
  const text = await page.evaluate(() => (window as unknown as { copied: string }).copied);
  expect(text.split("\n\n")[2].split("\n")).toEqual([
    "channel\tgoes\tlow (mV)\thigh (mV)\tcount\tshortest (ms)\tmedian (ms)\tlongest (ms)\tturned back\tnote",
    "OUT\trise\t100\t900\t3\t0.008\t0.016\t0.032\t1\t",
    "OUT\tfall\t100\t900\t3\t0.005\t0.005\t0.008\t0\t",
  ]);
});

test("a channel worked out from others has no samples of its own to time, and with one cursor there is nothing to time over", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/energy.tickwave");
  const view = page.locator("#v");
  await windowOf(view);
  await set(view, 48_000, 96_000);
  await openMeasure(view);
  await expect(measure(view).locator("tr.of")).toHaveCount(6);
  await expect(measure(view).locator(".opens")).toHaveText(["V", "I"]);
  await opens(view, "I").click();
  await expect(measure(view).locator(".swings")).toHaveCount(1);
  // Escape takes both away, and Enter places one.
  await view.locator(".plot").focus();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Enter");
  await openMeasure(view);
  await expect(measure(view).locator("tr.of")).toHaveCount(6);
  await expect(measure(view).locator(".opens, .swings")).toHaveCount(0);
});
