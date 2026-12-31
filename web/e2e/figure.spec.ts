// The figure over each row of the shelf's lists, beside the trace of an analog channel. The recording
// is made here: eight wakes of a device, each of a current of its own and a sample of 1 mA more, so
// each figure is worked out from the table below, 12 ms at 10 mA and 0.1 ms at 1 being 120.1 µC.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import { holdCounts } from "./held.ts";
import { openMeasure, saidOf } from "./measures.ts";
import { find, inHead, list, openList, rows, says, traces } from "./shelf.ts";

type Shape = Record<string, { offset: number; keep: { from: number; to: number } | null }>;
type View = HTMLElement & { settled(): Promise<void>; selection: { start: number; end: number } | null; decoders: readonly unknown[]; shape: Shape };

const CLI = "../target/release/tickwave";
/** How long each wake is in ms, its current in mA, and its charge in µC. */
const WAKES = [[12, 10, "120.1"], [20, 2, "40.10"], [12, 4, "48.10"], [30, 1, "30.10"], [16, 20, "320.1"], [12, 1, "12.10"], [50, 3, "150.1"], [12, 8, "96.10"]] as const;
/** What it says as it wakes, 11 ms a byte, two of them of a parity that is wrong. */
const SAID = "Wake Wax";
const WRONG = [2, 5];
const PER_MS = 10;
const startOf = (wake: number) => 1000 * (wake + 1);
const charges = (...wakes: number[]) => wakes.map((k) => `${WAKES[k][2]}\u00a0µC`);
const EVERY = [...WAKES.keys()];

const NOTES = `
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { baud = 1000, parity = "even" }

[[annotation]]
id = "first"
start = "100 ms"
end = "112 ms"
channels = ["I"]
label = "The first wake"

[[annotation]]
id = "asleep"
start = "250 ms"
channels = ["WAKE"]
label = "Asleep"

[[annotation]]
id = "long"
start = "700 ms"
end = "750 ms"
channels = ["I"]
label = "The long one"
`;

/** A view of it, WAKE's rises to its falls listed with the current beside them: one that shapes, or of
 * the recording that `shape` has the command line write. */
async function open(page: Page, info: TestInfo, notes = "", { shaping = false, shape = [] as string[] } = {}): Promise<Locator> {
  const [csv, file] = ["csv", "tickwave"].map((ext) => info.outputPath(`wakes.${ext}`));
  const wake = new Uint8Array(10_000);
  const tx = new Uint8Array(10_000).fill(1);
  const mA = new Float64Array(10_000).fill(0.5);
  for (const [k, [ms, current]] of WAKES.entries()) {
    const from = startOf(k);
    wake.fill(1, from, from + ms * PER_MS);
    mA.fill(current, from, from + ms * PER_MS);
    mA[from + 5]++;
    const data = Array.from({ length: 8 }, (_, b) => (SAID.charCodeAt(k) >> b) & 1);
    const parity = data.reduce((a, b) => a ^ b) ^ (WRONG.includes(k) ? 1 : 0);
    for (const [b, bit] of [0, ...data, parity].entries()) tx.fill(bit, from + b * PER_MS, from + (b + 1) * PER_MS);
  }
  writeFileSync(csv, ["Time [s],WAKE,TX,I [A]", ...Array.from(mA, (v, i) => `${(i / 1e4).toFixed(4)},${wake[i]},${tx[i]},${(v / 1e3).toFixed(4)}`), ""].join("\n"));
  execFileSync(CLI, ["convert", "csv", csv, ...shape, "-o", file], { stdio: "ignore" });
  await page.route("**/fixtures/wakes.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  if (notes) {
    const id = /blake3:\w+/.exec(execFileSync(CLI, ["info", file], { encoding: "utf8" }))![0];
    await page.route("**/fixtures/wakes.toml", (r) => r.fulfill({ contentType: "text/plain", body: `format = "tickwave-annotations/1.1"\nrecording_id = "${id}"\n${notes}` }));
  }
  await page.goto(`/e2e/pages/view.html?open&editor&src=fixtures/wakes.tickwave${notes && "&annotations=fixtures/wakes.toml"}${shaping ? "&shaping" : ""}`);
  const view = page.locator("#v");
  await settled(view);
  await openList(view, "pairs");
  await inHead(view, "kind 1").selectOption("fall");
  await beside(view, "I");
  await expect(rows(view).first().locator(".value")).toHaveText(shape.length > 0 ? "\u2013" : "10.0\u00a0mA");
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const figure = (view: Locator) => inHead(view, "figure");
const beside = (view: Locator, label: string) => inHead(view, "beside").selectOption({ label });
/** What they come to together, as it reads to the eye. */
const sum = (view: Locator) => list(view).locator(".sum").evaluate((s) => (s as HTMLElement).innerText.replace(/\s+/g, " ").trim());
/** The figure of each row on screen. */
const values = (view: Locator) => rows(view).locator(".value").allTextContents();
const starts = (view: Locator) => list(view).getByText("as it starts", { exact: true }).and(list(view).locator("span"));

test("the words over the figures are a choice of five beside an analog channel, each what the list A to B says of the same stretch", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 1200 });
  const view = await open(page, info);
  await expect(starts(view)).toBeHidden();
  expect(await figure(view).locator("option").allTextContents()).toEqual(["as it starts", "least", "most", "mean", "charge"]);
  await expect(figure(view)).toHaveValue("as it starts");
  const read: Record<string, string[]> = {};
  // Each starts with another figure than the one before it, which stands until its own is read.
  for (const [word, first] of [["most", "11.0"], ["least", "10.0"], ["charge", "120.1"], ["mean", "10.0"]]) {
    await figure(view).selectOption(word);
    await expect(rows(view).first().locator(".value")).toHaveText(new RegExp(`^${first}\\s[mµ][AC]$`));
    await expect.poll(async () => (await values(view)).every((v) => v !== "")).toBe(true);
    read[word] = await values(view);
  }
  expect(read.charge).toEqual(charges(...EVERY));
  for (const k of [0, 4, 6]) {
    await view.evaluate((v, [start, end]) => void ((v as View).selection = { start, end }), [startOf(k), startOf(k) + WAKES[k][0] * PER_MS]);
    await openMeasure(view);
    await expect.poll(async () => (await saidOf(view, "I")())?.split(" | ").slice(2)).toEqual(["least", "most", "mean", "charge"].map((w) => read[w][k].replace("\u00a0", " ")));
    await openList(view, "pairs");
  }
});

test("beside a wire the words stand as they were, and the figure chosen is there again beside the channel", async ({ page }, info) => {
  const view = await open(page, info);
  await figure(view).selectOption("charge");
  await expect.poll(async () => (await values(view))[0]).toBe(charges(0)[0]);
  await beside(view, "TX");
  await expect(starts(view)).toBeVisible();
  await expect(figure(view)).toBeHidden();
  await expect(rows(view).first().locator(".value")).toHaveText("low");
  expect(await says(view)).toBe("all 8");
  await beside(view, "I");
  await expect(figure(view)).toHaveValue("charge");
  await expect.poll(async () => (await values(view))[0]).toBe(charges(0)[0]);
  await expect.poll(() => says(view)).toBe("all 8, 816.8 µC");
});

for (const width of [1440, 390])
  test(`at ${width}, neither the choice nor what is chosen moves a row, a figure's edge or a control`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 900 });
    const view = await open(page, info);
    const at = () => list(view).evaluate((l) => {
      const box = (s: string) => l.querySelector(s)!.getBoundingClientRect();
      const [figures, value] = [box(".figured"), box(".row .value")];
      return { rows: box(".rows").top, over: figures.right - value.right, value: value.right, beside: box("[data-key=beside]").left, copy: box("[data-key=copy]").left };
    });
    const was = await at();
    expect(Math.abs(was.over)).toBeLessThanOrEqual(1);
    for (const word of ["least", "charge", "mean"]) {
      await figure(view).selectOption(word);
      await expect(figure(view)).toHaveValue(word);
      if (word === "charge") await expect.poll(() => sum(view)).toBe("816.8 µC");
      expect(await at(), word).toEqual(was);
    }
    await beside(view, "TX");
    await expect(starts(view)).toBeVisible();
    expect((await at()).rows).toBe(was.rows);
  });

test("a charge has all of them together beside their count, of those the limit leaves", async ({ page }, info) => {
  const view = await open(page, info);
  expect(await says(view)).toBe("all 8");
  await figure(view).selectOption("charge");
  await expect.poll(() => says(view)).toBe("all 8, 816.8 µC");
  await inHead(view, "limit").fill("25 ms");
  await inHead(view, "limit").press("Enter");
  await inHead(view, "over").click();
  await expect.poll(() => says(view)).toBe("2 of 8, 180.2 µC Show all");
  await expect.poll(() => values(view)).toEqual(charges(3, 6));
  for (const word of ["least", "most", "mean", "as it starts"]) {
    await figure(view).selectOption(word);
    await expect.poll(() => says(view)).toBe("2 of 8 Show all");
  }
});

test("on a small phone the sum is whole before the figure's name, and the count keeps its words", async ({ page }, info) => {
  await page.setViewportSize({ width: 320, height: 844 });
  const view = await open(page, info);
  await figure(view).selectOption("charge");
  await expect.poll(() => sum(view)).toBe("816.8 µC");
  expect(await says(view)).toBe("all 8");
  await inHead(view, "limit").fill("25 ms");
  await inHead(view, "limit").press("Enter");
  await inHead(view, "over").click();
  await expect.poll(() => sum(view)).toBe("180.2 µC");
  expect(await says(view)).toBe("2 of 8 Show all");
  const [all, own, name] = await list(view).evaluate((l) => [l, ...[".sum", "[data-key=figure]"].map((s) => l.querySelector(s)!)].map((e) => e.getBoundingClientRect().toJSON() as DOMRect));
  expect(own.left).toBeGreaterThan(all.left);
  expect(own.right).toBeLessThan(name.left);
  await figure(view).selectOption("least");
  await expect(list(view).locator(".sum")).toHaveCount(0);
});

test("until all are added up their sum is an ellipsis, while the rows have their figures", async ({ page }, info) => {
  const view = await open(page, info);
  const letGo = await holdCounts(page, ["totalsOn"]);
  await figure(view).selectOption("charge");
  await expect.poll(async () => (await values(view)).slice(0, 3)).toEqual(charges(0, 1, 2));
  expect(await says(view)).toBe("all 8, \u2026");
  // Their order by it waits for the same: they stay in order of time.
  await inHead(view, "order").selectOption("most");
  expect((await values(view)).slice(0, 3)).toEqual(charges(0, 1, 2));
  await letGo();
  await expect.poll(() => says(view)).toBe("all 8, 816.8 µC");
  await expect.poll(async () => (await values(view)).slice(0, 3)).toEqual(charges(4, 6, 0));
});

test("the pairs go by the most charge or the least, until another figure or channel stands beside them", async ({ page }, info) => {
  const view = await open(page, info);
  const order = inHead(view, "order");
  const orders = () => order.locator("option").allTextContents();
  const OWN = ["In order of time", "Longest first", "Shortest first"];
  await figure(view).selectOption("mean");
  expect(await orders()).toEqual(OWN);
  for (const other of [() => figure(view).selectOption("mean"), () => beside(view, "WAKE")]) {
    await beside(view, "I");
    await figure(view).selectOption("charge");
    expect(await orders()).toEqual([...OWN, "Most charge first", "Least charge first"]);
    await order.selectOption({ label: "Most charge first" });
    const most = [4, 6, 0, 7, 2, 1, 3, 5];
    await expect.poll(async () => (await values(view)).slice(0, 5)).toEqual(charges(...most.slice(0, 5)));
    await order.selectOption({ label: "Least charge first" });
    await expect.poll(async () => (await values(view)).slice(0, 5)).toEqual(charges(...most.toReversed().slice(0, 5)));
    await other();
    await expect(order).toHaveValue("time");
    expect(await orders()).toEqual(OWN);
    await expect(rows(view).first().locator(".time")).toHaveText("100.0\u00a0ms");
  }
});

test("Copy and Save have the figure as the last column, its unit in the heading", async ({ page, browserName }, info) => {
  test.skip(browserName !== "chromium", "reads the clipboard");
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  const view = await open(page, info);
  const copied = async () => {
    await page.evaluate(() => navigator.clipboard.writeText(""));
    await inHead(view, "copy").click();
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).not.toBe("");
    return page.evaluate(() => navigator.clipboard.readText());
  };
  const lines = WAKES.map(([ms], k) => `${100 * (k + 1)}.0\t${100 * (k + 1) + ms}.0\t${ms}.0`);
  const HEAD = "WAKE rise (ms)\tWAKE fall (ms)\tlength (ms)";
  // As it starts is what the list says beside its rows, and no figure of them.
  expect(await copied()).toBe([HEAD, ...lines, ""].join("\n"));
  await figure(view).selectOption("charge");
  const table = [`${HEAD}\tI charge (µC)`, ...lines.map((l, k) => `${l}\t${WAKES[k][2]}`), ""].join("\n");
  expect(await copied()).toBe(table);
  const saved = page.waitForEvent("download");
  await inHead(view, "save").click();
  expect(readFileSync((await (await saved).path())!, "utf8")).toBe(table);
  await figure(view).selectOption("most");
  expect(await copied()).toBe([`${HEAD}\tI most (mA)`, ...lines.map((l, k) => `${l}\t${(WAKES[k][1] + 1).toFixed(1)}`), ""].join("\n"));
});

test("every list has the choice, which stays from one to the next", async ({ page, browserName }, info) => {
  const view = await open(page, info, NOTES);
  await figure(view).selectOption("charge");
  await openList(view, "notes");
  await expect(figure(view)).toHaveValue("charge");
  // One of no length has none, and the sum is of the others.
  await expect.poll(() => values(view)).toEqual([...charges(0), "\u2013", ...charges(6)]);
  await expect.poll(() => says(view)).toBe("all 3, 270.2 µC");
  // A byte is 11 of its wake's 12 ms.
  await openList(view, "errors");
  await expect.poll(() => values(view)).toEqual(["44.10\u00a0µC", "11.10\u00a0µC"]);
  await expect.poll(() => says(view)).toBe("all 2, 55.20 µC");
  // From the first byte's start to the last one's end, asleep in between at 0.5 mA.
  await openList(view, "tx");
  await expect.poll(() => values(view)).toEqual(["1.083\u00a0mC"]);
  await find(view, "wake");
  await expect.poll(() => traces(view)).toBeGreaterThan(0);
  await expect.poll(async () => (await values(view)).filter((v) => v !== "")).toEqual(charges(0));
  await expect.poll(() => says(view)).toBe("all 1, 120.1 µC");
  if (browserName !== "chromium") return;
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await openList(view, "errors");
  await inHead(view, "copy").click();
  await expect.poll(async () => (await page.evaluate(() => navigator.clipboard.readText())).split("\n").map((l) => l.split("\t").at(-1))).toEqual(["I charge (µC)", "44.10", "11.10", ""]);
});

const reshape = (view: Locator, s: Shape) => view.evaluate((v, s) => void ((v as View).shape = s), s);
/** The current 3 ms later, and only from 4 ms into the first wake to 3 ms into the long one. */
const LATER: Shape = { I: { offset: 30, keep: { from: 1040, to: 7030 } } };
const SAVED = ["--offset", "I=3ms", "--keep", "I=104ms..703ms"];

test("while the view moves and trims a channel, its figures, their sum and the list A to B are what the saved recording says", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 1200 });
  /** Every figure as the rows have it, then what A to B says over the first wake and the long one. */
  const everything = async (view: Locator) => {
    const all: Record<string, unknown> = {};
    // A row that reads otherwise than under the figure before.
    for (const [word, row, reads] of [["charge", 1, "35.60"], ["mean", 1, "1.8"], ["most", 1, "3.0"], ["least", 1, "500"], ["as it starts", 0, "\u2013"]] as const) {
      await figure(view).selectOption(word);
      await expect(rows(view).nth(row).locator(".value")).toHaveText(new RegExp(`^${reads}`));
      await expect.poll(async () => (await values(view)).every((v) => v !== "")).toBe(true);
      all[word] = await values(view);
    }
    for (const k of [0, 6]) {
      await view.evaluate((v, [start, end]) => void ((v as View).selection = { start, end }), [startOf(k), startOf(k) + WAKES[k][0] * PER_MS]);
      await openMeasure(view);
      await expect.poll(saidOf(view, "I")).toMatch(new RegExp(`^[^\u2026]*${["50.00", "10.60"][k / 6]} µC$`));
      all[k] = await saidOf(view, "I")();
    }
    await openList(view, "pairs");
    return all;
  };
  const saved = await everything(await open(page, info, "", { shape: SAVED }));
  expect(saved.charge).toEqual([...["50.00", "35.60", "37.60", "28.60", "261.6", "10.60", "10.60"].map((c) => `${c}\u00a0µC`), "\u2013"]);
  const view = await open(page, info, "", { shaping: true });
  await reshape(view, LATER);
  await expect(rows(view).first().locator(".value")).toHaveText("\u2013");
  expect(await everything(view)).toEqual(saved);
  await figure(view).selectOption("charge");
  await expect.poll(() => says(view)).toBe("all 8, 434.6 µC");
  await reshape(view, { I: { offset: 0, keep: null } });
  await expect.poll(() => values(view)).toEqual(charges(...EVERY));
  await expect.poll(() => says(view)).toBe("all 8, 816.8 µC");
});

test("what a trim cuts of a wire is in no count from A to B, nor in what the page hears of it", async ({ page }, info) => {
  const view = await open(page, info, "", { shaping: true });
  const over = (start: number, end: number) =>
    view.evaluate((v, at) => {
      const heard = new Promise((done) => v.addEventListener("tickwave-select", (e) => done((e as CustomEvent<{ edges: Record<string, number> }>).detail.edges.WAKE), { once: true }));
      (v as View).selection = at;
      return heard;
    }, { start, end });
  expect(await over(0, 10_000)).toBe(16);
  await openMeasure(view);
  await expect.poll(saidOf(view, "WAKE")).toMatch(/^16 \| 8 \| /);
  // From inside the first wake to inside the third, 2 ms later.
  await reshape(view, { WAKE: { offset: 20, keep: { from: 1050, to: 3050 } } });
  await expect.poll(saidOf(view, "WAKE")).toBe("4 | 2 | 100.0 ms | 100.0 ms | 100.0 ms | 10.00 Hz");
  expect(await over(3000, 9000)).toBe(1);
  await expect.poll(saidOf(view, "WAKE")).toBe("1 | 1 | fewer than two rising edges");
  expect(await over(5000, 9000)).toBe(0);
  await expect.poll(saidOf(view, "WAKE")).toBe("\u2013 | \u2013 | \u2013 | \u2013 | \u2013 | \u2013");
  // As the page hears it with the list closed.
  await openList(view, "pairs");
  expect(await over(3000, 9001)).toBe(1);
});

test("a trim changes the figures beside a list of notes, too", async ({ page }, info) => {
  // Without the decoder, which starts again with every shape and has all the lists read again.
  const view = await open(page, info, NOTES.slice(NOTES.indexOf("[[annotation]]")), { shaping: true });
  await figure(view).selectOption("charge");
  await openList(view, "notes");
  await expect.poll(() => says(view)).toBe("all 3, 270.2 µC");
  await reshape(view, { I: { offset: 0, keep: { from: 1050, to: 7300 } } });
  await expect.poll(() => values(view)).toEqual(["70.00\u00a0µC", "\u2013", "90.10\u00a0µC"]);
  await expect.poll(() => says(view)).toBe("all 3, 160.1 µC");
});

test("what takes long to add up says how far it is, stops at Escape or Stop, and goes on from there", async ({ page }, info) => {
  const view = await open(page, info);
  // Its first turn gets a quarter of the way, and the next ones no further until the test says.
  await page.evaluate(() => {
    const post = Worker.prototype.postMessage;
    const more = new Promise<void>((resolve) => ((window as unknown as { more: () => void }).more = resolve));
    let turns = 0;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string; id?: number }, ...rest: unknown[]) {
      const send = () => (post as (...a: unknown[]) => void).call(this, m, ...rest);
      if (m.op !== "totalsOn") return send();
      if (turns++ > 0) return void more.then(send);
      const value = { done: false, part: 0.25, sum: 1, most: new Float64Array(), least: new Float64Array() };
      this.dispatchEvent(new MessageEvent("message", { data: { id: m.id, ok: true, value } }));
    } as Worker["postMessage"];
  });
  await figure(view).selectOption("charge");
  const halt = inHead(view, "halt");
  await expect(halt).toHaveText("Stop");
  expect(await says(view)).toBe("all 8, \u2026 25 % Stop");
  await list(view).locator('[part~="list-rows"]').press("Escape");
  await expect(halt).toHaveText("Read on");
  expect(await says(view)).toBe("all 8, \u2026 stopped at 25 % Read on");
  await halt.click();
  await expect(halt).toHaveText("Stop");
  await halt.click();
  await expect(halt).toHaveText("Read on");
  await page.evaluate(() => (window as unknown as { more: () => void }).more());
  // The rows have theirs all the while.
  await expect.poll(async () => (await values(view)).slice(0, 3)).toEqual(charges(0, 1, 2));
  expect(await says(view)).toBe("all 8, \u2026 stopped at 25 % Read on");
  await halt.click();
  await expect.poll(() => says(view)).toBe("all 8, 816.8 µC");
  await expect(halt).toBeHidden();
});
