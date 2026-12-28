// "Every pair like this": the two edges the cursors are on, found again over a whole recording. The
// recording is made here, one request a millisecond and the answer to it, so each figure is worked
// out from the times below.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import { entry, openList, shelf } from "./shelf.ts";

type View = HTMLElement & {
  settled(): Promise<void>;
  setWindow(a: number | string, b: number | string): void;
  tickAt(x: number): number;
  cursors: { a: number | null; b: number | null };
  shape: Record<string, { offset: number; keep: { from: number; to: number } | null }>;
};

/** µs from a request's rise to its answer's, 10 but for these; null for none. The last request is
 * the capture's last edge but one, so its answer may only be past the end. */
const DELAYS = new Map<number, number | null>([[7, 3], [12, 300], [20, 45], [25, null], [40, null]]);
const REQUESTS = Array.from({ length: 40 }, (_, i) => i + 1);
const EDGES = {
  // 100 µs long, so an answer after 300 comes after the fall too.
  REQ: REQUESTS.flatMap((k) => [k * 1000, k * 1000 + 100]),
  // 50 µs long, and a second one to request 30.
  ACK: REQUESTS.flatMap((k) => {
    const delay = DELAYS.has(k) ? DELAYS.get(k)! : 10;
    const rises = delay === null ? [] : [delay, ...(k === 30 ? [500] : [])];
    return rises.flatMap((d) => [k * 1000 + d, k * 1000 + d + 50]);
  }),
};
const END = 40_500;

/** A view of the recording on `window` in µs, REQ first, with the cursors clicked onto a request's
 * rise and its answer's. */
async function open(page: Page, info: TestInfo, { query = "", window = [900, 1200] as [number, number] } = {}): Promise<{ view: Locator; readout: Locator; every: Locator; pairs: Locator }> {
  const [vcd, file] = ["vcd", "tickwave"].map((ext) => info.outputPath(`requests.${ext}`));
  const changes = Object.entries(EDGES).flatMap(([name, at]) => at.map((t, i) => ({ t, line: `${1 - (i % 2)}${name === "REQ" ? "!" : '"'}` })));
  const body = changes.sort((x, y) => x.t - y.t).map(({ t, line }) => `#${t}\n${line}`);
  writeFileSync(vcd, ["$timescale 1us $end", "$var wire 1 ! REQ $end", '$var wire 1 " ACK $end', "$enddefinitions $end", '#0\n0!\n0"', ...body, `#${END}\n`].join("\n"));
  execFileSync("../target/release/tickwave", ["convert", "vcd", vcd, "-o", file], { stdio: "ignore" });
  await page.route("**/fixtures/requests.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  await page.goto(`/e2e/pages/view.html?open&src=fixtures/requests.tickwave${query}`);
  const view = page.locator("#v");
  await settled(view);
  await view.evaluate((v, w) => (v as View).setWindow(...w), window);
  await settled(view);
  const readout = view.locator(".readout");
  return { view, readout, every: readout.getByRole("button", { name: "Every pair like this" }), pairs: readout.locator(".pairs") };
}

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const cursors = (view: Locator) => view.evaluate((v) => (v as View).cursors);

async function click(page: Page, view: Locator, tick: number, on: "REQ" | "ACK"): Promise<void> {
  const at = await view.evaluate(
    (v, [tick, row]) => {
      const box = v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect();
      const [x0, x1] = [box.left + box.width * 0.4, box.left + box.width * 0.8];
      const [a, b] = [(v as View).tickAt(x0), (v as View).tickAt(x1)];
      const foot = v.shadowRoot!.querySelectorAll(".row-handle")[row].getBoundingClientRect();
      return [x0 + ((tick - a) / (b - a)) * (x1 - x0), foot.top + foot.height / 2 - 12] as const;
    },
    [tick, on === "REQ" ? 0 : 1] as const,
  );
  await page.mouse.click(...at);
}

/** The cursors on request 1's rise and its answer's, and what stands from one to the other open. */
async function onFirst(page: Page, view: Locator): Promise<void> {
  await click(page, view, 1000, "REQ");
  await click(page, view, 1010, "ACK");
  expect(await cursors(view)).toEqual({ a: 1000, b: 1010 });
  await openList(view, "marks");
}

/** A line of the answer as it reads, its spaces single, without the widths figures hold. */
const line = (pairs: Locator, i: number) =>
  pairs.locator(".line").nth(i).evaluate((l) => {
    const said = l.cloneNode(true) as HTMLElement;
    for (const w of said.querySelectorAll(".widest, [hidden], select")) w.remove();
    return said.textContent!.replace(/\s+/g, " ").trim();
  });
const steps = (view: Locator) => view.locator(".steps").evaluate((s) => [s.querySelector("select")!.selectedOptions[0].text, s.querySelector(".count")!.textContent]);

test("the button finds every pair like the cursors', the edges in none apart, and pressed again closes the answer", async ({ page }, info) => {
  const { view, readout, every, pairs } = await open(page, info);
  await expect(every).toHaveCount(0);
  await onFirst(page, view);
  await expect(every).toHaveAttribute("aria-pressed", "false");
  const [box, height] = [await every.boundingBox(), (await readout.boundingBox())!.height];
  await every.click();
  await expect(pairs).not.toHaveAttribute("aria-busy");
  await expect(every).toHaveAttribute("aria-pressed", "true");
  await expect(pairs.locator("select")).toHaveCount(2);
  expect(await pairs.locator("select").evaluateAll((all) => all.map((s) => [(s as HTMLSelectElement).value, s.getAttribute("aria-label")]))).toEqual([
    ["rise", "Which edges of REQ"],
    ["rise", "Which edges of ACK"],
  ]);
  expect(await line(pairs, 0)).toBe("From each of REQ to the next of ACK in the whole capture");
  await expect.poll(() => line(pairs, 1)).toBe("count 38 min 3 µs median 10 µs max 300 µs Limit");
  // Request 25's, the second answer to request 30, and request 40's, whose answer may be past the end.
  expect(await line(pairs, 2)).toBe("Left out 1 rise of REQ with no ACK before the next 1 rise of ACK with no REQ since the last 1 edge cut off by a gap or an end");
  // Two answers came after the request's fall.
  expect(await line(pairs, 3)).toBe("With each edge of REQ: count 39, min 3 µs");
  // The button hasn't moved, and the press that closes the answer gives its room back.
  expect(await every.boundingBox()).toEqual(box);
  await every.click();
  await expect(pairs).toHaveCount(0);
  await expect(every).toHaveAttribute("aria-pressed", "false");
  expect((await readout.boundingBox())!.height).toBe(height);
});

test("the earlier cursor gives the first edge, and the channel each was put on is the one taken", async ({ page }, info) => {
  const { view, every, pairs } = await open(page, info);
  // B before A: the answer's rise, then the request's fall after it.
  await click(page, view, 1100, "REQ");
  await click(page, view, 1010, "ACK");
  await openList(view, "marks");
  await every.click();
  await expect(pairs).not.toHaveAttribute("aria-busy");
  expect(await line(pairs, 0)).toBe("From each of ACK to the next of REQ in the whole capture");
  await expect(pairs.locator("select").first()).toHaveValue("rise");
  await expect(pairs.locator("select").last()).toHaveValue("fall");
  // Request 12's answer and the second one to request 30 have another answer before the next fall.
  await expect.poll(() => line(pairs, 1)).toBe("count 37 min 55 µs median 90 µs max 97 µs Limit");
  expect(await line(pairs, 2)).toContain("Left out 2 rises of ACK with no REQ before the next 3 falls of REQ with no ACK since the last");
});

test("a figure takes the cursors to its pair, the stepper walks the rest, and the focus stays on the figure", async ({ page }, info) => {
  const { view, every, pairs } = await open(page, info);
  await onFirst(page, view);
  await every.click();
  const [max, min] = ["300 µs", "3 µs"].map((name) => pairs.getByRole("button", { name: name.replace(" ", "\u00a0"), exact: true }));
  await max.click();
  expect(await cursors(view)).toEqual({ a: 12_000, b: 12_300 });
  await expect(max).toHaveAttribute("aria-pressed", "true");
  await expect(view.locator(".readout .line").first()).toContainText(/^A 12\.000\sms B 12\.300\sms Δt 300\sµs/);
  // The lines around the answer are drawn again, and it stays where it is.
  await expect(max).toBeFocused();
  expect(await steps(view)).toEqual(["longest pairs", "1 of 38"]);
  await expect(view.getByRole("button", { name: "Previous" })).toBeDisabled();
  await view.getByRole("button", { name: "Next" }).click();
  expect(await cursors(view)).toEqual({ a: 20_000, b: 20_045 });
  expect(await steps(view)).toEqual(["longest pairs", "2 of 38"]);
  await min.click();
  expect(await cursors(view)).toEqual({ a: 7000, b: 7003 });
  await expect(max).toHaveAttribute("aria-pressed", "false");
  // An edge in no pair has the first cursor alone.
  await pairs.getByRole("button", { name: "1 rise of REQ" }).click();
  expect(await cursors(view)).toEqual({ a: 25_000, b: null });
  expect(await steps(view)).toEqual(["rises of REQ left out", "1 of 1"]);
  await expect(every).toHaveAttribute("aria-pressed", "true");
  // The answer closed, there is nothing to step through.
  await every.click();
  await expect(view.locator(".steps")).toBeHidden();
});

test("a limit parts the pairs, a number alone in the unit shown, and one that isn't a time says so", async ({ page }, info) => {
  const { view, every, pairs } = await open(page, info);
  await onFirst(page, view);
  await every.click();
  const box = pairs.getByLabel("Limit");
  await box.fill("10");
  await box.press("Enter");
  await expect(box).toHaveValue("10 µs");
  // 35 are at it: neither under nor over.
  await expect.poll(() => line(pairs, 1)).toBe("count 38 min 3 µs median 10 µs max 300 µs Limit 1 under 2 over");
  expect(await line(pairs, 3)).toBe("With each edge of REQ: count 39, min 3 µs, 1 under");
  await pairs.getByRole("button", { name: "2 over" }).click();
  expect(await cursors(view)).toEqual({ a: 12_000, b: 12_300 });
  expect(await steps(view)).toEqual(["over 10 µs", "1 of 2"]);
  await pairs.getByRole("button", { name: "1 under" }).click();
  expect(await steps(view)).toEqual(["under 10 µs", "1 of 1"]);
  await expect(view.getByRole("button", { name: "Next" })).toBeDisabled();
  await box.fill("soon");
  await box.press("Enter");
  await expect(box).toHaveAttribute("aria-invalid", "true");
  await expect(view.locator(".hint")).toHaveText('Write a time as "10 us"');
  await box.press("Escape");
  await expect(box).toHaveValue("10 µs");
  await expect(box).not.toHaveAttribute("aria-invalid");
  // Another limit parts them otherwise, and the pairs that were under the last aren't stepped any more.
  await box.fill("250");
  await box.press("Enter");
  await expect.poll(() => line(pairs, 1)).toContain("Limit 37 under 1 over");
  await expect(view.locator(".steps")).toBeHidden();
  // Request 12's answer is 200 µs after its fall.
  expect(await line(pairs, 3)).toBe("With each edge of REQ: count 39, min 3 µs, 38 under");
  await box.fill("0.3 ms");
  await box.press("Enter");
  await expect.poll(() => line(pairs, 1)).toContain("Limit 37 under 0 over");
  await expect(pairs.getByRole("button", { name: "0 over" })).toBeDisabled();
  await box.fill("");
  await box.press("Enter");
  await expect.poll(() => line(pairs, 1)).toBe("count 38 min 3 µs median 10 µs max 300 µs Limit");
});

test("another kind of edge and a selection each read the pairs again; Clear leaves the answer open", async ({ page }, info) => {
  const { view, readout, every, pairs } = await open(page, info);
  await onFirst(page, view);
  await every.click();
  await pairs.locator("select").first().focus();
  await pairs.locator("select").first().selectOption("edge");
  await expect.poll(() => line(pairs, 1)).toContain("count 39 min 3 µs");
  await expect(pairs.locator(".line").nth(3)).toBeHidden();
  await expect(pairs.locator("select").first()).toBeFocused();
  // Requests 6 to 8, and from the row of ACK, whose edge it snaps to, an answer whose request isn't in
  // the selection.
  await view.evaluate((v) => (v as View).setWindow(4000, 10_000));
  await pairs.locator("select").first().selectOption("rise");
  await page.keyboard.down("Shift");
  const [x5, x9, y] = await view.evaluate((v) => {
    const box = v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect();
    const [a, b] = [(v as View).tickAt(box.left + box.width * 0.4), (v as View).tickAt(box.left + box.width * 0.8)];
    const x = (t: number) => box.left + box.width * (0.4 + (0.4 * (t - a)) / (b - a));
    return [x(5010), x(8500), box.top + 14];
  });
  const [, ack] = await view.evaluate((v) => [...v.shadowRoot!.querySelectorAll(".row-handle")].map((h) => h.getBoundingClientRect().top - 12));
  await page.mouse.move(x5, ack);
  await page.mouse.down();
  await page.mouse.move(x9, y, { steps: 6 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  await expect.poll(() => line(pairs, 0)).toBe("From each of REQ to the next of ACK in the selection");
  await expect.poll(() => line(pairs, 1)).toContain("count 3 min 3 µs median 10 µs max 10 µs");
  await readout.getByRole("button", { name: "Clear" }).click();
  expect(await cursors(view)).toEqual({ a: null, b: null });
  await expect.poll(() => line(pairs, 1)).toContain("count 38");
  // Its button stays, to close it, and goes with it.
  await expect(readout.locator(":scope > .line").first()).toHaveText(/^\s*Every pair like this$/);
  await every.click();
  await expect(pairs).toHaveCount(0);
  await expect(every).toHaveCount(0);
  await expect(shelf(view)).toBeHidden();
  await expect(entry(view, "marks")).toHaveCount(0);
});

test("a cursor on no edge is named, and nothing opens", async ({ page }, info) => {
  const { view, every, pairs } = await open(page, info);
  await click(page, view, 1000, "REQ");
  await click(page, view, 1150, "ACK");
  await openList(view, "marks");
  await every.click();
  await expect(view.locator(".hint")).toHaveText("Put cursor B on an edge first");
  await expect(pairs).toHaveCount(0);
});

test("a channel moved while it is shaped has its pairs moved with it", async ({ page }, info) => {
  const { view, every, pairs } = await open(page, info, { query: "&shaping" });
  await onFirst(page, view);
  await every.click();
  await expect.poll(() => line(pairs, 1)).toContain("count 38 min 3 µs median 10 µs max 300 µs");
  await view.evaluate((v) => ((v as View).shape = { ACK: { offset: 5, keep: null } }));
  await expect.poll(() => line(pairs, 1)).toContain("count 38 min 8 µs median 15 µs max 305 µs");
});

test("on a phone the answer's lines wrap inside the view, and growing moves nothing above it", async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const { view, every, pairs } = await open(page, info);
  await onFirst(page, view);
  await every.click();
  await expect(pairs).not.toHaveAttribute("aria-busy");
  // The field, partly under the shelf's edge, comes into sight as it is typed in.
  await pairs.getByLabel("Limit").pressSequentially("10");
  const top = (await pairs.boundingBox())!.y;
  await pairs.getByLabel("Limit").press("Enter");
  await expect.poll(() => line(pairs, 1)).toContain("1 under 2 over");
  expect((await pairs.boundingBox())!.y).toBe(top);
  expect(await pairs.evaluate((p) => [p, ...p.querySelectorAll(".line")].filter((e) => e.scrollWidth > e.clientWidth).map((e) => e.className))).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

for (const width of [390, 1280])
  test(`a figure pressed stays under the pointer as the stepper comes into the toolbar, ${width} px wide`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 800 });
    const { view, every, pairs } = await open(page, info);
    await onFirst(page, view);
    await every.click();
    await expect(pairs).not.toHaveAttribute("aria-busy");
    const [max, toolbar] = [pairs.getByRole("button", { name: /300/ }), view.locator(".toolbar")];
    const [was, height] = [await max.boundingBox(), (await toolbar.boundingBox())!.height];
    await max.click();
    await expect(view.locator(".steps")).toBeVisible();
    await settled(view);
    expect(await max.boundingBox()).toEqual(was);
    // On a phone it may take a row of its own; with room beside the rest, it is no taller than they are.
    if (width > 390) expect((await toolbar.boundingBox())!.height).toBe(height);
  });
