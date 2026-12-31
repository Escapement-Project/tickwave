// The time between two wires: every pair of edges of a whole recording, in the shelf's list and on
// the card. The recording is made here, one request a millisecond and the answer to it, so each
// figure is worked out from the times below.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { test, expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import { holdCounts } from "./held.ts";
import { fromMenu } from "./menus.ts";
import { count, details, entry, inHead, list, openList, place, risen, rows, says, shelf, tool, traces } from "./shelf.ts";

type View = HTMLElement & {
  settled(): Promise<void>;
  setWindow(a: number | string, b: number | string): void;
  tickAt(x: number): number;
  window: { start: number; end: number };
  cursors: { a: number | null; b: number | null };
  selection: { start: number; end: number } | null;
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
const open = (page: Page, info: TestInfo, how: { query?: string; window?: [number, number] } = {}) => openWith(page, info, EDGES, END, how);

/** A view of a recording of `edges`, each wire's rises and falls in turn. */
async function openWith(page: Page, info: TestInfo, edges: Record<string, readonly number[]>, end: number, { query = "", window = [900, 1200] as [number, number] } = {}): Promise<{ view: Locator; every: Locator }> {
  const [vcd, file] = ["vcd", "tickwave"].map((ext) => info.outputPath(`requests.${ext}`));
  const wires = Object.keys(edges).map((name, i) => [name, String.fromCharCode(33 + i)] as const);
  const changes = wires.flatMap(([name, id]) => edges[name].map((t, i) => ({ t, line: `${1 - (i % 2)}${id}` })));
  const body = changes.sort((x, y) => x.t - y.t).map(({ t, line }) => `#${t}\n${line}`);
  writeFileSync(vcd, ["$timescale 1us $end", ...wires.map(([name, id]) => `$var wire 1 ${id} ${name} $end`), "$enddefinitions $end", "#0", ...wires.map(([, id]) => `0${id}`), ...body, `#${end}\n`].join("\n"));
  execFileSync("../target/release/tickwave", ["convert", "vcd", vcd, "-o", file], { stdio: "ignore" });
  await page.route("**/fixtures/requests.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  await page.goto(`/e2e/pages/view.html?open&editor&src=fixtures/requests.tickwave${query}`);
  const view = page.locator("#v");
  await settled(view);
  await view.evaluate((v, w) => (v as View).setWindow(...w), window);
  await settled(view);
  return { view, every: tool(view, "pairs") };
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

/** The cursors on request 1's rise and its answer's. */
async function onFirst(page: Page, view: Locator): Promise<void> {
  await click(page, view, 1000, "REQ");
  await click(page, view, 1010, "ACK");
  expect(await cursors(view)).toEqual({ a: 1000, b: 1010 });
}

const windowOf = (view: Locator) => view.evaluate((v) => ({ ...(v as View).window }));

/** What the list is asked, as its sentence has it. */
const sentence = (view: Locator) => list(view).locator(".pairing select").evaluateAll((all) => all.map((s) => (s as HTMLSelectElement).selectedOptions[0].text));
const ask = (view: Locator, end: 0 | 1, to: { wire?: string; kind?: string }) => Promise.all([
  ...(to.wire ? [inHead(view, `wire ${end}`).selectOption({ label: to.wire })] : []),
  ...(to.kind ? [inHead(view, `kind ${end}`).selectOption(to.kind)] : []),
]);
/** The shortest, the median and the longest, as their chips read. */
const figures = (view: Locator) => list(view).locator(".chips .chip b").allTextContents();
const chip = (view: Locator, name: "shortest" | "median" | "longest") => list(view).locator(".chips").getByRole("button", { name });
/** What stands under them of the edges in no pair. */
const apart = (view: Locator) => list(view).locator(".apart .chip").evaluateAll((all) => all.map((c) => [...c.children].map((e) => e.textContent).join(" ")));
const lone = (view: Locator, key: string) => list(view).locator(`.apart [data-key="${key}"]`);
const limit = (view: Locator) => inHead(view, "limit");
const under = (view: Locator) => inHead(view, "under");
const over = (view: Locator) => inHead(view, "over");
/** The rows as they read: when, and how long. */
const read = (view: Locator) => rows(view).evaluateAll((all) => all.map((r) => [".time", ".words"].map((c) => r.querySelector(c)!.textContent!.trim())));
const cellsOf = (view: Locator) => details(view).locator(".cells .cell").evaluateAll((all) => all.map((c) => (c as HTMLElement).innerText.replace(/\s+/g, " ").trim()));
const nbsp = (text: string) => text.replaceAll(" ", "\u00a0");

/** The spread's box, once it is on the screen. */
async function spread(view: Locator): Promise<{ x: number; y: number; width: number; height: number }> {
  const s = list(view).locator(".spread");
  await s.scrollIntoViewIfNeeded();
  return (await s.boundingBox())!;
}

/** Opens the foot's list on REQ's rises to ACK's, which the cursors have no part in. */
async function openPairs(view: Locator): Promise<void> {
  await openList(view, "pairs");
  await ask(view, 0, { wire: "REQ" });
  await ask(view, 1, { wire: "ACK" });
  await expect.poll(() => says(view)).toBe("all 38");
}

test("Every pair beside the flags lists every pair like the cursors', the edges in none apart, and pressed again puts the list away", async ({ page }, info) => {
  const { view, every } = await open(page, info);
  await expect(every).toBeHidden();
  await onFirst(page, view);
  await expect(every).toHaveAttribute("aria-pressed", "false");
  const box = await every.boundingBox();
  await every.click();
  await expect.poll(() => says(view)).toBe("all 38");
  await expect(every).toHaveAttribute("aria-pressed", "true");
  expect(await sentence(view)).toEqual(["REQ", "\u2191 rises", "ACK", "\u2191 rises"]);
  expect(await figures(view)).toEqual(["3 µs", "10 µs", "300 µs"].map(nbsp));
  // Request 25's, the second answer to request 30, and request 40's, whose answer may be past the
  // end. With REQ's falls too, two answers came after the request's fall.
  expect(await apart(view)).toEqual(["1 REQ rise in no pair", "1 ACK rise in no pair", "1 edge whose partner may not be recorded", `39 with both edges of REQ, the shortest ${nbsp("3 µs")}`]);
  expect((await read(view)).slice(0, 2)).toEqual([["1.000 ms", "10 µs"], ["2.000 ms", "10 µs"]].map((r) => r.map(nbsp)));
  // The button hasn't moved, and the foot's entry is the same list's.
  expect(await every.boundingBox()).toEqual(box);
  await expect(entry(view, "pairs")).toHaveAttribute("aria-expanded", "true");
  await every.click();
  await expect(shelf(view)).toBeHidden();
  await expect(every).toHaveAttribute("aria-pressed", "false");
  // E does the same, and the foot's entry puts it away.
  await view.locator(".plot").focus();
  await page.keyboard.press("e");
  await expect(every).toHaveAttribute("aria-pressed", "true");
  await entry(view, "pairs").click();
  await expect(shelf(view)).toBeHidden();
  await expect(every).toHaveAttribute("aria-pressed", "false");
});

test("what is pressed while Every pair still looks for its edges stays open", async ({ page }, info) => {
  const { view, every } = await open(page, info);
  await onFirst(page, view);
  await expect(every).toBeVisible();
  // In one task, so before any answer.
  await view.evaluate((v) => {
    const shown = (key: string) => [...v.shadowRoot!.querySelectorAll<HTMLElement>(`[data-key="${key}"]`)].filter((e) => e.getClientRects().length > 0);
    shown("pairs").find((e) => !e.closest(".shelf"))!.click();
    shown("find")[0].click();
  });
  await expect(entry(view, "find")).toHaveAttribute("aria-expanded", "true");
  // What the first press asked is answered by now.
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await page.waitForTimeout(300);
  await expect(entry(view, "find")).toHaveAttribute("aria-expanded", "true");
  await expect(every).toHaveAttribute("aria-pressed", "false");
});

test("wires named by their paths through a simulator's scopes go by what tells them apart", async ({ page }, info) => {
  const path = (name: string) => `testbench.board.i2c_master_core.${name}`;
  const { view } = await openWith(page, info, { [path("scl_io")]: [1000, 1005, 2000, 2005, 2500, 2505, 3000, 3005], [path("sda_io")]: [1010, 1015, 2010, 2015, 3010, 3015] }, 5000);
  await openList(view, "pairs");
  await ask(view, 0, { wire: "scl_io" });
  await ask(view, 1, { wire: "sda_io" });
  await expect.poll(() => says(view)).toBe("all 3");
  expect(await sentence(view)).toEqual(["scl_io", "\u2191 rises", "sda_io", "\u2191 rises"]);
  expect((await apart(view))[0]).toBe("1 scl_io rise in no pair");
  await rows(view).nth(1).click();
  await expect.poll(async () => (await cellsOf(view))[0]).toBe("scl_io \u2191 2.000 ms");
});

test("the earlier cursor gives the first edge, and the channel each was put on is the one taken", async ({ page }, info) => {
  const { view, every } = await open(page, info);
  // B before A: the answer's rise, then the request's fall after it.
  await click(page, view, 1100, "REQ");
  await click(page, view, 1010, "ACK");
  await every.click();
  // Request 12's answer and the second one to request 30 have another answer before the next fall.
  await expect.poll(() => says(view)).toBe("all 37");
  expect(await sentence(view)).toEqual(["ACK", "\u2191 rises", "REQ", "\u2193 falls"]);
  expect(await figures(view)).toEqual(["55 µs", "90 µs", "97 µs"].map(nbsp));
  expect((await apart(view)).slice(0, 2)).toEqual(["2 ACK rises in no pair", "3 REQ falls in no pair"]);
});

test("a cursor on no edge stands for the rises of the channel it was put on", async ({ page }, info) => {
  const { view, every } = await open(page, info);
  await click(page, view, 1100, "REQ");
  await click(page, view, 1150, "ACK");
  await every.click();
  await expect(every).toHaveAttribute("aria-pressed", "true");
  expect(await sentence(view)).toEqual(["REQ", "\u2193 falls", "ACK", "\u2191 rises"]);
});

test("the foot's entry opens on the periods of the wire pressed last, else the first's, and then as the reader left it", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openList(view, "pairs");
  // 39 periods of REQ, each a millisecond.
  await expect.poll(() => says(view)).toBe("all 39");
  expect(await sentence(view)).toEqual(["REQ", "\u2191 rises", "REQ", "\u2191 rises"]);
  expect(await figures(view)).toEqual(["1.000 ms", "1.000 ms", "1.000 ms"].map(nbsp));
  await ask(view, 1, { kind: "fall" });
  await expect.poll(() => figures(view)).toEqual(["100 µs", "100 µs", "100 µs"].map(nbsp));
  await entry(view, "pairs").click();
  await expect(shelf(view)).toBeHidden();
  await openList(view, "pairs");
  expect(await sentence(view)).toEqual(["REQ", "\u2191 rises", "REQ", "\u2193 falls"]);
  await expect.poll(() => says(view)).toBe("all 40");

  await open(page, info);
  await click(page, view, 1100, "ACK");
  await openList(view, "pairs");
  expect(await sentence(view)).toEqual(["ACK", "\u2191 rises", "ACK", "\u2191 rises"]);
});

test("the foot's entry passes over wires that have no two rises, but not one that was pressed", async ({ page }, info) => {
  const some = { RESET: [3000, 3100], ...EDGES };
  const { view } = await openWith(page, info, some, END);
  await openList(view, "pairs");
  await expect.poll(() => says(view)).toBe("all 39");
  expect(await sentence(view)).toEqual(["REQ", "\u2191 rises", "REQ", "\u2191 rises"]);

  // RESET's row is the first here, where REQ's is else.
  await openWith(page, info, some, END);
  await click(page, view, 1100, "REQ");
  await openList(view, "pairs");
  await expect(list(view).locator(".none")).toHaveText("No pairs of these edges.");
  expect(await sentence(view)).toEqual(["RESET", "\u2191 rises", "RESET", "\u2191 rises"]);

  await openWith(page, info, { RESET: [3000, 3100], READY: [100] }, END);
  await openList(view, "pairs");
  await expect(list(view).locator(".none")).toHaveText("No pairs of these edges.");
  expect((await sentence(view))[0]).toBe("RESET");
});

test("pressed again, Every pair gives back what the list was asked before, and one asked by hand since is the reader's", async ({ page }, info) => {
  const { view, every } = await open(page, info);
  await onFirst(page, view);
  await openList(view, "pairs");
  await ask(view, 0, { kind: "fall" });
  await limit(view).fill("2 ms");
  await limit(view).press("Enter");
  await under(view).click();
  const was = await sentence(view);
  await expect(every).toHaveAttribute("aria-pressed", "false");
  await every.click();
  await expect(every).toHaveAttribute("aria-pressed", "true");
  expect(await sentence(view)).toEqual(["REQ", "\u2191 rises", "ACK", "\u2191 rises"]);
  await expect(limit(view)).toHaveValue("");
  await every.click();
  await expect(every).toHaveAttribute("aria-pressed", "false");
  expect(await sentence(view)).toEqual(was);
  await expect(limit(view)).toHaveValue(nbsp("2 ms"));
  await expect(under(view)).toBeVisible();
  await expect(under(view)).toHaveClass(/wrong/);
  await expect(list(view)).toBeVisible();
  await every.click();
  await expect(every).toHaveAttribute("aria-pressed", "true");
  await ask(view, 1, { kind: "edge" });
  await expect(every).toHaveAttribute("aria-pressed", "false");
  // The cursors on other edges make the button another question's.
  await every.click();
  await expect(every).toHaveAttribute("aria-pressed", "true");
  await view.evaluate((v) => ((v as View).selection = { start: 2000, end: 2010 }));
  await expect(every).toHaveAttribute("aria-pressed", "false");
});

test("the shortest, the median and the longest go to their pair, and pressed again give back the window with nothing selected", async ({ page }, info) => {
  const { view } = await open(page, info);
  await onFirst(page, view);
  await openPairs(view);
  const was = await windowOf(view);
  await chip(view, "longest").click();
  await expect(chip(view, "longest")).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => cellsOf(view)).toEqual(["REQ \u2191 12.000 ms", "300 µs to the next", "ACK \u2191 12.300 ms"]);
  await expect(details(view).locator(".heading")).toHaveText("REQ to ACK");
  await expect(place(view)).toHaveText("12 of 38");
  await settled(view);
  const { start, end } = await windowOf(view);
  expect(start).toBeLessThan(12_000);
  expect(end).toBeGreaterThan(12_300);
  // The cursors are the reader's: they stay where they are.
  expect(await cursors(view)).toEqual({ a: 1000, b: 1010 });
  await chip(view, "shortest").click();
  await expect(chip(view, "longest")).toHaveAttribute("aria-pressed", "false");
  await expect.poll(async () => (await cellsOf(view))[1]).toBe("3 µs to the next");
  // Too short to be seen there: about it.
  await expect.poll(async () => { const w = await windowOf(view); return w.end - w.start; }).toBeLessThan(100);
  await chip(view, "median").click();
  // The first of those as long as the median.
  await expect(place(view)).toHaveText("1 of 38");
  await chip(view, "median").click();
  await expect(details(view)).toBeHidden();
  await expect(chip(view, "median")).toHaveAttribute("aria-pressed", "false");
  await expect.poll(() => windowOf(view)).toEqual(was);
});

test("the row of a pair gone to comes into sight, and pressed again the list is back where it stood, unless scrolled since", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  const scroll = view.locator('[part~="list-rows"]');
  const stands = () => scroll.evaluate((s) => s.scrollTop);
  const row = rows(view).filter({ hasText: nbsp("12.000 ms") });
  await expect(row).toHaveCount(0);
  await scroll.evaluate((s) => (s.scrollTop = 10));
  await chip(view, "longest").click();
  await expect(row).toHaveAttribute("aria-selected", "true");
  await expect(row).toBeInViewport({ ratio: 0.9 });
  const there = await stands();
  await chip(view, "longest").click();
  await expect.poll(stands).toBe(10);
  await chip(view, "longest").click();
  await expect.poll(stands).toBe(there);
  await scroll.evaluate((s) => (s.scrollTop = 300));
  await chip(view, "longest").click();
  await expect(details(view)).toBeHidden();
  expect(await stands()).toBe(300);
});

test("N and P walk the rows listed, with the card alone too, and Measure on it puts the cursors on the pair", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  await rows(view).nth(1).click();
  await expect(place(view)).toHaveText("2 of 38");
  await expect(rows(view).nth(1)).toHaveAttribute("aria-selected", "true");
  await view.locator(".plot").focus();
  await page.keyboard.press("n");
  await expect(place(view)).toHaveText("3 of 38");
  await expect.poll(async () => (await cellsOf(view))[0]).toBe("REQ \u2191 3.000 ms");
  // Shut, the list's rows are still what N and P go through.
  await entry(view, "pairs").click();
  await expect(list(view)).toBeHidden();
  await page.keyboard.press("p");
  await expect(place(view)).toHaveText("2 of 38");
  await page.keyboard.press("p");
  await expect(place(view)).toHaveText("1 of 38");
  await expect(details(view).getByRole("button", { name: "Previous" })).toBeDisabled();
  expect(await cursors(view)).toEqual({ a: null, b: null });
  const measure = details(view).getByRole("button", { name: "Measure" });
  await measure.click();
  expect(await cursors(view)).toEqual({ a: 1000, b: 1010 });
  // On the edges it lists: Every pair asks the same.
  await tool(view, "pairs").click();
  expect(await sentence(view)).toEqual(["REQ", "\u2191 rises", "ACK", "\u2191 rises"]);
  await measure.click();
  expect(await cursors(view)).toEqual({ a: null, b: null });
});

test("a bar goes to the first of its pairs and is lit while one of them is selected; no bar is while none is", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  const lit = list(view).locator(".spread .lit");
  await expect(lit).toHaveAttribute("d", "");
  const box = await spread(view);
  // The longest's is the last bar, the others' are far from it.
  const last = await list(view).locator(".spread .some").evaluate((p) => { const b = p.getBoundingClientRect(); return [b.right - 2, b.bottom - 2] as const; });
  await page.mouse.move(...last);
  await expect(list(view).locator(".spread")).toHaveAttribute("title", /^1 pair from /);
  await page.mouse.click(...last);
  await expect(place(view)).toHaveText("12 of 38");
  const at = (await lit.boundingBox())!;
  expect(at.x + at.width).toBeGreaterThan(last[0]);
  expect(at.x).toBeGreaterThan(box.x + box.width / 2);
  // N goes on to one of the others: their bar, and its own is as the rest.
  await view.locator(".plot").focus();
  await page.keyboard.press("n");
  await expect.poll(async () => (await lit.boundingBox())!.x).toBeLessThan(at.x - 20);
  await page.mouse.click(...last);
  await expect(place(view)).toHaveText("12 of 38");
  await page.mouse.click(...last);
  await expect(details(view)).toBeHidden();
  await expect(lit).toHaveAttribute("d", "");
});

test("a limit parts the pairs as it is typed, a number alone in the unit shown, and one that isn't a time says so", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  await limit(view).fill("10");
  await limit(view).press("Enter");
  await expect(limit(view)).toHaveValue(nbsp("10 µs"));
  // 35 are at it: neither under nor over.
  await expect(over(view)).toHaveText("2over");
  await expect(over(view)).toHaveAccessibleName(`2 over ${nbsp("10 µs")}`);
  await expect(under(view)).toHaveText("1under");
  await expect(limit(view)).toHaveAttribute("title", nbsp("2 pairs over 10 µs, 1 under it").replaceAll("\u00a0pair", " pair").replace("pairs\u00a0over\u00a0", "pairs over ").replace(",\u00a01\u00a0under\u00a0it", ", 1 under it"));
  expect((await apart(view)).at(-1)).toBe(`39 with both edges of REQ, the shortest ${nbsp("3 µs")}, 1 under ${nbsp("10 µs")}`);
  await over(view).click();
  await expect.poll(() => says(view)).toMatch(/^2 of 38 /);
  expect(await read(view)).toEqual([["12.000 ms", "300 µs"], ["20.000 ms", "45 µs"]].map((r) => r.map(nbsp)));
  await rows(view).first().click();
  await expect.poll(() => cellsOf(view)).toEqual(["REQ \u2191 12.000 ms", "300 µs over 10 µs", "ACK \u2191 12.300 ms"]);
  await expect(details(view).locator(".cells .wrong")).toHaveCount(1);
  await limit(view).fill("soon");
  await limit(view).press("Enter");
  await expect(limit(view)).toHaveAttribute("aria-invalid", "true");
  await expect(list(view).getByRole("alert")).toHaveText('Write a time as "10 us"');
  await limit(view).press("Escape");
  await expect(limit(view)).toHaveValue(nbsp("10 µs"));
  await expect(limit(view)).not.toHaveAttribute("aria-invalid");
  // Another limit lists others, and the pair on the card is past it no more.
  await limit(view).fill("0.3 ms");
  await limit(view).press("Enter");
  await expect(over(view)).toHaveText("0over");
  await expect(details(view).locator(".cells .wrong")).toHaveCount(0);
  await expect(list(view)).toContainText(`None over ${nbsp("0.3 ms")}.`);
  await limit(view).fill("");
  await limit(view).press("Enter");
  await expect.poll(() => says(view)).toBe("all 38");
  await expect(over(view)).toBeHidden();
  // Of other wires it says nothing.
  await limit(view).fill("20");
  await limit(view).press("Enter");
  await expect(over(view)).toHaveText("2over");
  await ask(view, 1, { kind: "edge" });
  await expect(limit(view)).toHaveValue(nbsp("20 µs"));
  await ask(view, 1, { wire: "REQ" });
  await expect(limit(view)).toHaveValue("");
});

test("a press on the pairs under the limit lists those alone, and they are the wrong ones till those over it are pressed", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  const red = () => rows(view).evaluateAll((all) => all.filter((r) => r.classList.contains("fault")).map((r) => r.querySelector(".words")!.textContent!.trim()));
  /** From where to where of the drawing its red bars go, once they are counted. */
  const redBars = () => list(view).locator(".spread .bars .wrong").evaluate((p) => { const [b, s] = [p.getBoundingClientRect(), p.closest(".spread")!.getBoundingClientRect()]; return [(b.left - s.left) / s.width, (b.right - s.left) / s.width]; });
  await limit(view).fill("20");
  await limit(view).press("Enter");
  await expect(under(view)).toHaveText("36under");
  await expect.poll(async () => (await redBars())[0]).toBeGreaterThan(0.3);
  await limit(view).fill("10");
  await limit(view).press("Enter");
  await under(view).click();
  await expect(under(view)).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => says(view)).toMatch(/^1 of 38 /);
  expect(await read(view)).toEqual([["7.000 ms", "3 µs"].map(nbsp)]);
  expect(await red()).toEqual([nbsp("3 µs")]);
  await expect.poll(async () => (await redBars())[1]).toBeLessThan(0.3);
  await rows(view).first().click();
  await expect.poll(() => cellsOf(view)).toEqual(["REQ \u2191 7.000 ms", "3 µs under 10 µs", "ACK \u2191 7.003 ms"]);
  await expect(details(view).locator(".cells .wrong")).toHaveCount(1);
  // All again: the side stays the one pressed last.
  await under(view).click();
  await expect.poll(() => says(view)).toBe("all 38");
  expect((await redBars())[1]).toBeLessThan(0.3);
  await expect(details(view).locator(".cells .wrong")).toHaveCount(1);
  // The other's press has the card follow, though its pair is listed no more.
  await over(view).click();
  await expect.poll(() => read(view)).toEqual([["12.000 ms", "300 µs"], ["20.000 ms", "45 µs"]].map((r) => r.map(nbsp)));
  await expect(details(view).locator(".cells .wrong")).toHaveCount(0);
  await expect(under(view)).toHaveAttribute("aria-pressed", "false");
  // A limit taken away takes its side with it.
  await under(view).click();
  await limit(view).fill("");
  await limit(view).press("Enter");
  await expect.poll(() => says(view)).toBe("all 38");
  await limit(view).fill("20");
  await limit(view).press("Enter");
  await expect(over(view)).toHaveText("2over");
  await expect.poll(async () => (await redBars())[0]).toBeGreaterThan(0.3);
});

test("the limit is dragged over the bars, steps by the arrow keys, and goes off the end", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  const line = list(view).locator(".spread .limit");
  const box = await spread(view);
  const x = async () => (await line.boundingBox())!.x;
  const was = await x();
  await page.mouse.move(was, box.y + box.height - 24);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + 40, { steps: 4 });
  // Between the 45 µs of request 20 and the 300 of request 12.
  await expect(over(view)).toHaveText(/^1over/);
  await page.mouse.up();
  await expect(limit(view)).toHaveValue(/^\d+\u00a0µs$/);
  const at = Number.parseInt(await limit(view).inputValue());
  expect(Math.abs((await x()) - (box.x + box.width * 0.6))).toBeLessThan(6);
  // What it is dragged to is as round as its place on screen.
  expect(at % 5).toBe(0);
  // A press alone types: the keys step it from there.
  await limit(view).click();
  await expect(limit(view)).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect.poll(async () => Number.parseInt(await limit(view).inputValue())).toBeGreaterThan(at);
  await page.keyboard.press("ArrowDown");
  await expect(limit(view)).toHaveValue(`${at}\u00a0µs`);
  await page.mouse.move(await x(), box.y + box.height - 24);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width + 40, box.y + 40, { steps: 4 });
  await page.mouse.up();
  await expect(limit(view)).toHaveValue("");
  await expect(over(view)).toBeHidden();
  expect(await x()).toBe(was);
});

test("the limit moves without a new read, and its scale stands still while it is in hand", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  await spread(view);
  await expect.poll(() => traces(view)).toBeGreaterThan(3);
  await settled(view);
  await page.evaluate(() => {
    const post = Worker.prototype.postMessage;
    const asked = ((window as unknown as { asked: string[] }).asked = []) as string[];
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string; requests?: { op: string }[] }, ...rest: unknown[]) {
      asked.push(...(m.op === "batch" ? m.requests!.map((r) => r.op) : [m.op ?? ""]));
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as typeof post;
  });
  const bars = () => list(view).locator(".spread .bars").evaluate((s) => [...s.querySelectorAll("path:not(.wrong):not(.some), text")].map((e) => e.getAttribute("d") ?? `${e.getAttribute("x")} ${e.textContent}`));
  const box = await spread(view);
  const was = await bars();
  await page.mouse.move((await list(view).locator(".spread .limit").boundingBox())!.x, box.y + box.height - 24);
  await page.mouse.down();
  for (const part of [0.9, 0.5, 0.2, 0.02]) {
    await page.mouse.move(box.x + box.width * part, box.y + 40);
    await expect(limit(view)).toHaveValue(/µs$/);
    expect(await bars()).toEqual(was);
  }
  await expect(over(view)).toHaveText(/^38over/);
  await page.mouse.up();
  const asked = await page.evaluate(() => (window as unknown as { asked: string[] }).asked);
  expect(new Set(asked)).toEqual(new Set(["pairsPast", "pairsUnder"]));
});

test("the sentence keeps to one line in the list's head beside a card, however long the wires' names", async ({ page }, info) => {
  await page.setViewportSize({ width: 1000, height: 800 });
  const { view } = await open(page, info);
  await view.evaluate((v) => void ((v as unknown as { names: Record<string, string> }).names = { REQ: "sensor-board/top.REQUEST", ACK: "second-board/top.HANDLER" }));
  await openList(view, "pairs");
  await expect(inHead(view, "wire 0")).toHaveAttribute("title", "sensor-board/top.REQUEST");
  await ask(view, 1, { wire: "second-board/top.HANDLER" });
  await expect.poll(() => says(view)).toBe("all 38");
  /** Each part's middle, from the middle of the list's head, and how far the last goes past the head's buttons. */
  const parts = () =>
    list(view).locator(".l1").evaluate((head) => {
      const box = (e: Element) => e.getBoundingClientRect();
      const middle = (e: Element) => (box(e).top + box(e).bottom) / 2;
      const all = [...head.querySelector(".pairing")!.children];
      return { off: Math.max(...all.map((e) => Math.abs(middle(e) - middle(head)))), over: box(all.at(-1)!).right - box(head.querySelector(".sq")!).left };
    });
  const kept = async () => {
    const { off, over } = await parts();
    expect(off).toBeLessThan(2);
    expect(over).toBeLessThanOrEqual(0);
  };
  await kept();
  await rows(view).first().click();
  await expect(details(view)).toBeVisible();
  await expect(list(view)).toBeVisible();
  await kept();
});

test("a recording whose only wire has no pair says so as the list opens, and which edge is left", async ({ page }, info) => {
  const { view } = await openWith(page, info, { WAKE: [1000] }, 2000, { window: [0, 2000] });
  await openList(view, "pairs");
  await expect(list(view).locator(".none")).toHaveText("No pairs of these edges.");
  await expect.poll(() => apart(view)).toEqual(["1 edge whose partner may not be recorded"]);
});

test("Every pair, slow to find the cursors' edges, opens nothing once the reader has gone on, even if back to where they were", async ({ page }, info) => {
  const { view, every } = await open(page, info);
  await onFirst(page, view);
  const { a, b } = await cursors(view);
  const set = (b: number) => view.evaluate((v, c) => void ((v as View).cursors = c), { a, b });
  const gone = [
    async () => (await tool(view, "measure").click(), await tool(view, "measure").click()),
    async () => (await set(b! + 7), await set(b!)),
  ];
  for (const on of gone) {
    const letGo = await holdCounts(page, ["edges"]);
    await every.click();
    await on();
    await letGo();
    await settled(view);
    await expect(shelf(view)).toBeHidden();
    expect(await cursors(view)).toEqual({ a, b });
  }
  await every.click();
  await expect.poll(() => says(view)).toBe("all 38");
});

test("a limit taken away while the pairs past it are counted leaves none of its figures", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  await expect(lone(view, "wider")).toBeVisible();
  const letGo = await holdCounts(page, ["pairsPast"]);
  await limit(view).fill("10");
  await limit(view).press("Enter");
  await limit(view).fill("");
  await limit(view).press("Enter");
  await letGo();
  await settled(view);
  await expect(view.locator("[part=notice]")).toBeHidden();
  expect((await apart(view)).at(-1)).toBe(`39 with both edges of REQ, the shortest ${nbsp("3 µs")}`);
  await expect(over(view)).toBeHidden();
});

test("the edges in no pair and the wider question are each a press away, and pressed again all are listed", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  await lone(view, "lone 0").click();
  await expect(lone(view, "lone 0")).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => read(view)).toEqual([[nbsp("25.000 ms"), "REQ rise, in no pair"]]);
  await rows(view).first().click();
  await expect(details(view).locator(".heading")).toHaveText("REQ rise, in no pair");
  await expect.poll(() => cellsOf(view)).toEqual(["REQ \u2191 25.000 ms"]);
  await lone(view, "lone 1").click();
  await expect.poll(() => read(view)).toEqual([[nbsp("30.500 ms"), "ACK rise, in no pair"]]);
  await lone(view, "unsure").click();
  await expect.poll(() => read(view)).toEqual([[nbsp("40.000 ms"), "REQ rise"]]);
  await lone(view, "unsure").click();
  await expect.poll(() => says(view)).toBe("all 38");
  await lone(view, "wider").click();
  await expect.poll(() => says(view)).toBe("all 39");
  expect(await sentence(view)).toEqual(["REQ", "\u2195 edges", "ACK", "\u2191 rises"]);
  await expect(lone(view, "wider")).toHaveText("39with both edges of REQ");
  await lone(view, "wider").click();
  await expect.poll(() => says(view)).toBe("all 38");
  expect(await sentence(view)).toEqual(["REQ", "\u2191 rises", "ACK", "\u2191 rises"]);
});

test("an edge in no pair gets the room its pair would need, and the window stays where it shows that", async ({ page }, info) => {
  const { view } = await open(page, info, { window: [0, END] });
  await openPairs(view);
  await lone(view, "lone 0").click();
  await expect.poll(() => read(view)).toEqual([[nbsp("25.000 ms"), "REQ rise, in no pair"]]);
  await rows(view).first().click();
  // The others are usually 10 µs long: about as many, as near as the view goes.
  await expect.poll(async () => { const w = await windowOf(view); return w.end - w.start; }).toBeLessThan(40);
  const { start, end } = await windowOf(view);
  expect(start).toBeLessThan(25_000);
  expect(end).toBeGreaterThan(25_010);
  // From an answer to the next request it's 990 µs: a window that has less of that shows the edge as well.
  await ask(view, 0, { wire: "ACK" });
  await ask(view, 1, { wire: "REQ" });
  await lone(view, "lone 1").click();
  await expect.poll(async () => (await read(view))[0]).toEqual([nbsp("26.000 ms"), "REQ rise, in no pair"]);
  for (const window of [{ start: 25_800, end: 30_000 }, { start: 25_900, end: 26_100 }]) {
    await view.evaluate((v, { start, end }) => (v as View).setWindow(start, end), window);
    await rows(view).first().click();
    await expect(place(view)).toHaveText(/^1 of/);
    await settled(view);
    expect(await windowOf(view)).toEqual(window);
  }
});

test("the rows go by length as they go by time, and are copied as they stand", async ({ page, browserName }, info) => {
  test.skip(browserName !== "chromium", "reads the clipboard");
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  const { view } = await open(page, info);
  await openPairs(view);
  const order = list(view).locator(".order select");
  await order.selectOption({ label: "Longest first" });
  await expect.poll(async () => (await read(view)).slice(0, 3)).toEqual([["12.000 ms", "300 µs"], ["20.000 ms", "45 µs"], ["1.000 ms", "10 µs"]].map((r) => r.map(nbsp)));
  await order.selectOption({ label: "Shortest first" });
  await expect.poll(async () => (await read(view))[0]).toEqual(["7.000 ms", "3 µs"].map(nbsp));
  await rows(view).first().click();
  await expect(place(view)).toHaveText("1 of 38");
  await limit(view).fill("10");
  await limit(view).press("Enter");
  await over(view).click();
  await expect.poll(() => says(view)).toMatch(/^2 of 38 /);
  await list(view).getByRole("button", { name: "Copy" }).click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(
    ["REQ rise (ms)\tACK rise (ms)\tlength (ms)\tover 10 µs", "20.000\t20.045\t0.045\tyes", "12.000\t12.300\t0.300\tyes", ""].join("\n"),
  );
});

test("another kind of edge asks again, and the list stays as the cursors move or go", async ({ page }, info) => {
  const { view, every } = await open(page, info);
  await onFirst(page, view);
  await every.click();
  await rows(view).first().click();
  await inHead(view, "kind 0").focus();
  await ask(view, 0, { kind: "edge" });
  await expect.poll(() => says(view)).toBe("all 39");
  expect(await figures(view)).toEqual(["3 µs", "10 µs", "400 µs"].map(nbsp));
  await expect(inHead(view, "kind 0")).toBeFocused();
  // The pair selected was an answer to the question before.
  await expect(details(view)).toBeHidden();
  // Off the edges, and to where the pairs between the cursors are fewer.
  await view.evaluate((v) => ((v as View).selection = { start: 5011, end: 8500 }));
  await tool(view, "clear").click();
  expect(await cursors(view)).toEqual({ a: null, b: null });
  expect(await says(view)).toBe("all 39");
  expect(await sentence(view)).toEqual(["REQ", "\u2195 edges", "ACK", "\u2191 rises"]);
});

test("beside each pair stand both its wires, or the channel chosen over them", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  await expect.poll(() => traces(view)).toBeGreaterThan(3);
  const over = list(view).locator(".beside select");
  expect(await over.locator("option").allTextContents()).toEqual(["both wires", "REQ", "ACK"]);
  // The lines along the first row: a level of a wire each, as every wire here has both.
  const levels = () => rows(view).first().locator("canvas").evaluate((c) => {
    const { width, height } = c as HTMLCanvasElement;
    const { data } = (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, width, height);
    const inked = (y: number) => Array.from({ length: width }, (_, x) => 4 * (y * width + x)).filter((i) => data[i] < 100 && data[i + 3] > 200).length > width / 25;
    return [...Array(height).keys()].filter((y) => inked(y) && (y === 0 || !inked(y - 1))).length;
  });
  await expect.poll(levels).toBe(4);
  await over.selectOption({ label: "ACK" });
  await expect.poll(levels).toBe(2);
  await ask(view, 1, { wire: "REQ" });
  await expect.poll(() => over.locator("option").allTextContents()).toEqual(["REQ", "ACK"]);
});

test("a channel moved while it is shaped has its pairs moved with it", async ({ page }, info) => {
  const { view, every } = await open(page, info, { query: "&shaping" });
  await onFirst(page, view);
  await every.click();
  await expect.poll(() => figures(view)).toEqual(["3 µs", "10 µs", "300 µs"].map(nbsp));
  await view.evaluate((v) => ((v as View).shape = { ACK: { offset: 5, keep: null } }));
  await expect.poll(() => figures(view)).toEqual(["8 µs", "15 µs", "305 µs"].map(nbsp));
});

for (const [size, width] of [["small phone", 320], ["phone", 390], ["article", 760], ["computer", 1280]] as const)
  test(`on a ${size}, nothing of the list lies past the view, and a figure pressed or a limit set moves nothing in it`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 });
    const { view } = await open(page, info);
    await onFirst(page, view);
    if (width < 400) await fromMenu(view, "cursor-tools", "Every pair of edges like these two");
    else await tool(view, "pairs").click();
    await expect.poll(() => says(view)).toBe("all 38");
    await risen(view);
    const at = () => list(view).evaluate((l) => [...l.querySelectorAll("select, .chips .chip, .count, .spread, .apart, [part~=list-rows]")].map((e) => { const { x, y, width } = e.getBoundingClientRect(); return [x, y, width].map(Math.round).join(); }));
    const was = await at();
    await limit(view).fill("20");
    await limit(view).press("Enter");
    await expect(over(view)).toBeVisible();
    expect(await at()).toEqual(was);
    const v = (await view.boundingBox())!;
    // A limit's own words are as long as it is typed, wherever its line stands.
    for (const typed of ["20", "3.0001", "10.0001", "40.0001", "299.9999", "40.000000001"]) {
      await limit(view).fill(typed);
      await limit(view).press("Enter");
      await expect(over(view)).toHaveAccessibleName(new RegExp(`over ${typed}`));
      const all = await list(view).locator("select, .chips .chip, .spread, .limit .chip, .limit input").evaluateAll((es) => es.filter((e) => e.getClientRects().length > 0).map((e) => { const b = e.getBoundingClientRect(); return [b.left, b.right]; }));
      for (const [left, right] of all) {
        expect(left, typed).toBeGreaterThanOrEqual(v.x);
        expect(right, typed).toBeLessThanOrEqual(v.x + v.width);
      }
      const beside = await list(view).locator(".limit input, .limit .chip").evaluateAll((es) => es.map((e) => e.getBoundingClientRect()).map((b) => [b.left, b.right]).sort((a, b) => a[0] - b[0]));
      expect(beside).toHaveLength(3);
      for (const i of [1, 2]) expect(beside[i][0], `${typed}: ${beside.join(" beside ")}`).toBeGreaterThan(beside[i - 1][1]);
    }
    // The counts stand alone where their words have no room.
    await expect(over(view).locator("span")).toBeVisible({ visible: width > 400 });
    await expect(over(view)).toHaveText("2over");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    if (width === 1280) return;
    // One panel at a time: the pair's card comes in front, and behind it the list is as it was.
    await chip(view, "longest").click();
    await expect(details(view)).toBeVisible();
    await expect(list(view)).toBeHidden();
    await details(view).getByRole("button", { name: /^Back/ }).click();
    await expect(chip(view, "longest")).toBeVisible();
    expect(await at()).toEqual(was);
  });

for (const width of [320, 390])
  test(`at ${width} px the buttons beside the count keep their line and their place, whatever is said there`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 });
    const often = Array.from({ length: 10_050 }, (_, i) => 10 * (i + 1));
    const { view } = await openWith(page, info, { REQ: often.flatMap((t) => [t, t + 5]), ACK: often.flatMap((t, i) => [t + (i < 3 ? 1 : 3), t + 7]) }, 100_520);
    await openList(view, "pairs");
    await ask(view, 0, { wire: "REQ" });
    await ask(view, 1, { wire: "ACK" });
    await expect.poll(() => says(view)).toBe("the first 10,000 of 10,050");
    // The count is the same for the question before, which has one wire.
    const wire = list(view).locator(".beside select");
    await expect(wire).toHaveValue("-1");
    // What it says may be cut short here: that leaves none of the room the whole words have.
    expect(await wire.evaluate((s: HTMLSelectElement) => {
      const [own, was] = [s.selectedOptions[0], s.offsetWidth];
      const [cut, style] = [own.text, s.style.cssText];
      own.text = "both wires";
      s.style.cssText = "";
      const whole = s.offsetWidth;
      [own.text, s.style.cssText] = [cut, style];
      return was - whole;
    })).toBe(0);
    /** The controls' places and the rows' in the list, as the page may scroll. */
    const at = () => list(view).evaluate((l) => {
      const from = l.getBoundingClientRect();
      return [...l.querySelectorAll(".l2 :is(select, button.sq), [part~=list-rows]")].map((e) => { const { x, y, width } = e.getBoundingClientRect(); return [x - from.x, y - from.y, width].map(Math.round).join(); });
    });
    /** Whether all of `what` is seen: in the count's room, and left of the first control beside it. */
    const whole = (what: string) => list(view).evaluate((l, what) => {
      const [e, line, next] = [what, ".l2", ".l2 select"].map((s) => l.querySelector(s)!.getBoundingClientRect());
      return e.width > 0 && e.left >= line.left && e.top >= line.top && e.bottom <= line.bottom && e.right <= next.left;
    }, what);
    const was = await at();
    expect(new Set(was.slice(0, -1).map((b) => b.split(",")[1])).size, `one line: ${was.join(" ")}`).toBeLessThanOrEqual(2);
    expect(await whole(".count b")).toBe(true);
    await limit(view).fill("2");
    await limit(view).press("Enter");
    await under(view).click();
    await expect.poll(() => says(view)).toBe("3 of 10,050 Show all");
    expect(await at()).toEqual(was);
    expect([await whole(".count b"), await whole(".count .link")]).toEqual([true, true]);
    await inHead(view, "show-all").click();
    await expect.poll(() => says(view)).toBe("the first 10,000 of 10,050");
    const saved = page.waitForEvent("download");
    await inHead(view, "save").click();
    await saved;
    await expect(list(view).locator(".said")).toHaveText(/^Saved /);
    expect(await at()).toEqual(was);
    expect(await whole(".said")).toBe(true);
    await expect(count(view)).toBeHidden();
  });

// A long recording -------------------------------------------------------------------------------

/** The list of how long one rise is from the next, of `file`'s first wire. A read takes a while of
 * `burst`, whose 10,000,179 pairs come in parts: what is `held` are those after the second. */
async function clocks(page: Page, file: "burst" | "swd-long", held: boolean, width = 1280): Promise<{ view: Locator; letGo: () => Promise<void> }> {
  await page.setViewportSize({ width, height: 900 });
  await page.goto(`/e2e/pages/view.html?open&editor&src=fixtures/${file}.tickwave`);
  const view = page.locator("#v");
  await settled(view);
  const letGo = held ? await holdCounts(page, ["pairsOn"], 2) : async () => {};
  await openList(view, "pairs");
  return { view, letGo };
}
const figure = async (view: Locator) => Number(/^([\d,]+)/.exec(await says(view))![1].replaceAll(",", ""));

test("while a long recording is read its pairs are counted and listed so far; Escape stops it there, and Read on takes it to its end", async ({ page }) => {
  const { view, letGo } = await clocks(page, "burst", true);
  await expect.poll(() => says(view)).toMatch(/^[\d,]+ so far/);
  await expect(inHead(view, "halt")).toHaveText("Stop");
  await expect(rows(view).first()).toBeVisible();
  for (const text of await figures(view)) expect(text).toMatch(/^[\d.]+\s[nµm]?s$/);
  await expect(list(view).locator(".spread .bars path").first()).toBeAttached();
  await list(view).locator('[part~="list-rows"]').press("Escape");
  await expect(inHead(view, "halt")).toHaveText("Read on");
  await letGo();
  const some = await figure(view);
  expect(some).toBeLessThan(10_000_179);
  // A second Escape goes back to the plot.
  await list(view).locator('[part~="list-rows"]').press("Escape");
  await expect(view.locator(".plot")).toBeFocused();
  expect(await figure(view)).toBe(some);
  await inHead(view, "halt").click();
  await expect.poll(() => says(view), { timeout: 30_000 }).toBe("the first 10,000 of 10,000,179");
  await expect(inHead(view, "halt")).toBeHidden();
});

test("on a small phone a count still going up is whole beside how far the read is and what stops it", async ({ page }) => {
  const { view, letGo } = await clocks(page, "burst", true, 320);
  await expect(inHead(view, "halt")).toHaveText("Stop");
  const { figure, room, stop, next } = await list(view).evaluate((l) => {
    const box = (s: string) => l.querySelector(s)!.getBoundingClientRect();
    return { figure: box(".count b").right, room: box(".count .tallied").right, stop: box(".count .link").right, next: box(".l2 select").left };
  });
  expect(figure).toBeLessThanOrEqual(room);
  expect(stop).toBeLessThanOrEqual(next);
  await letGo();
});

test("Escape on the plot too stops a read first, and takes the cursors once there is none to stop", async ({ page }) => {
  const { view, letGo } = await clocks(page, "burst", true);
  await expect.poll(() => says(view)).toMatch(/so far/);
  await view.evaluate((v) => ((v as View).selection = { start: 100, end: 200 }));
  await view.locator(".plot").press("Escape");
  await expect(inHead(view, "halt")).toHaveText("Read on");
  expect(await cursors(view)).toEqual({ a: 100, b: 200 });
  await view.locator(".plot").press("Escape");
  expect(await cursors(view)).toEqual({ a: null, b: null });
  await letGo();
});

test("the bars' scale stays while the limit is in hand though more is read, and is another once it's let go", async ({ page }) => {
  // A recording whose pairs are read as the test says: the longest comes with the second read.
  await page.goto("/e2e/pages/view.html?editor");
  await page.evaluate(async () => {
    const { registerLoader } = (await import("../../dist/tickwave.js" as string)) as typeof import("../src/index.ts");
    const more = new Promise<void>((resolve) => ((window as unknown as { more: () => void }).more = resolve));
    const lengths = [10, 10, 20, 40, 900];
    const read = (n: number) => {
      const pairs = lengths.slice(0, n).map((t, i) => [1000 * i, 1000 * i + t, t]);
      const by = (sign: number) => Float64Array.from([...pairs].sort((a, b) => sign * (a[2] - b[2])).flat());
      const none = { count: 0, first: new Float64Array(0) };
      return { done: n === lengths.length, part: n / lengths.length, count: n, median: 10, unit: { own: true, num: 1, den: 1 }, shortest: by(1), longest: by(-1), first: Float64Array.from(pairs.flat()), alone: [none, none] as const, unsure: none, wider: null };
    };
    registerLoader({
      accepts: (u: URL) => u.pathname.endsWith(".parts"),
      source: () => {
        let n = 0;
        const under = (t: number) => lengths.slice(0, n).filter((l) => l < t).length;
        return {
          info: async () => ({ title: "parts", timebase: { num: 1e6, den: 1 }, length: 10_000, bundled: false, channels: [{ kind: "digital", name: "D", end: 10_000 }] }),
          prefetch: async () => undefined,
          overview: async () => null,
          edges: async () => ({ level: 0, ticks: Float64Array.of(300, 600) }),
          samples: async () => ({ first: 0, values: new Float64Array(0) }),
          pairs: async () => ({
            on: async () => (n === 0 ? read((n = 4)) : more.then(() => read((n = 5)))),
            past: async (floor: number) => ({ under: under(floor), over: n - under(floor + 1), wider: null }),
            under: async (times: Float64Array) => times.map(under),
            close: () => {},
          }),
        };
      },
    } as unknown as Parameters<typeof registerLoader>[0]);
    const v = Object.assign(document.createElement("tickwave-view"), { editor: true });
    v.id = "parts";
    v.setAttribute("src", "/x.parts");
    v.setAttribute("open", "");
    document.body.prepend(v);
  });
  const view = page.locator("#parts");
  await settled(view);
  await openList(view, "pairs");
  await expect.poll(() => says(view)).toMatch(/^4 so far/);
  const scale = () => list(view).locator(".spread text").evaluateAll((all) => all.map((t) => `${t.getAttribute("x")} ${t.textContent}`));
  const was = await scale();
  const box = await spread(view);
  await page.mouse.move((await list(view).locator(".spread .limit").boundingBox())!.x, box.y + box.height - 24);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + 40, { steps: 3 });
  await expect(over(view)).toHaveText(/^1over/);
  await page.evaluate(() => (window as unknown as { more: () => void }).more());
  await expect.poll(() => says(view)).toBe("all 5");
  await expect(over(view)).toHaveText(/^2over/);
  expect(await scale()).toEqual(was);
  await page.mouse.up();
  await expect.poll(scale).not.toEqual(was);
});

test("shut while it is read, the list reads no further, and goes on where it stood once opened again", async ({ page }) => {
  const { view, letGo } = await clocks(page, "burst", true);
  await expect.poll(() => says(view)).toMatch(/so far/);
  await entry(view, "pairs").click();
  await expect(shelf(view)).toBeHidden();
  await letGo();
  const asked = await page.evaluateHandle(() => {
    const asked: string[] = [];
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string; requests?: { op: string }[] }, ...rest: unknown[]) {
      asked.push(...(m.op === "batch" ? m.requests!.map((r) => r.op) : [m.op ?? ""]));
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as typeof post;
    return asked;
  });
  await openList(view, "pairs");
  await expect.poll(() => says(view), { timeout: 30_000 }).toBe("the first 10,000 of 10,000,179");
  // The same read, not another from the start.
  expect(await asked.evaluate((a) => [a.includes("pairsOn"), a.includes("pairs")])).toEqual([true, false]);
});

test("of a long recording the first 10,000 pairs are listed, and the 1,000 longest or shortest, and it says so", async ({ page }) => {
  const { view } = await clocks(page, "swd-long", false);
  await expect.poll(() => says(view)).toBe("the first 10,000 of 192,159");
  const order = list(view).locator(".order select");
  await order.selectOption({ label: "Longest first" });
  await expect.poll(() => says(view)).toBe("the longest 1,000 of 192,159");
  await chip(view, "longest").click();
  await expect(place(view)).toHaveText("1 of 1,000");
  await order.selectOption({ label: "Shortest first" });
  await expect.poll(() => says(view)).toBe("the shortest 1,000 of 192,159");
  await order.selectOption({ label: "In order of time" });
  await expect.poll(() => says(view)).toBe("the first 10,000 of 192,159");
});

/** The list of CLK's 12,002 periods: 10,500 of 10 µs, then 1,500 of 20, one of 45 and another of 10.
 * `longest` is a point on the bar of the 45. */
async function many(page: Page, info: TestInfo): Promise<{ view: Locator; longest: readonly [number, number] }> {
  const periods = [...Array<number>(10_500).fill(10), ...Array<number>(1500).fill(20), 45, 10];
  const { view } = await openWith(page, info, { CLK: periods.reduce((at, p) => [...at, at.at(-2)! + p, at.at(-2)! + p + 5], [100, 105]) }, 150_000, { window: [100, 300] });
  await openList(view, "pairs");
  await expect.poll(() => says(view)).toBe("the first 10,000 of 12,002");
  const longest = await list(view).locator(".spread .some").evaluate((p) => { const b = p.getBoundingClientRect(); return [b.right - 1, b.bottom - 1] as const; });
  return { view, longest };
}

test("a pair looked for past the 10,000 listed isn't gone to once other edges are chosen", async ({ page }, info) => {
  const { view, longest } = await many(page, info);
  const letGo = await holdCounts(page, ["pairsOn"]);
  await page.mouse.click(...longest);
  await ask(view, 1, { kind: "fall" });
  await letGo();
  await expect.poll(() => figures(view)).toEqual(["5 µs", "5 µs", "5 µs"].map(nbsp));
  await expect(view.locator("[part=notice]")).toBeHidden();
  await expect(details(view)).toBeHidden();
});

test("a pair past the 10,000 listed is gone to by its bar, and all those over a limit are listed alone", async ({ page }, info) => {
  const { view, longest } = await many(page, info);
  await page.mouse.click(...longest);
  await expect.poll(() => cellsOf(view)).toEqual(["CLK \u2191 135.100 ms", "45 µs to the next", "CLK \u2191 135.145 ms"]);
  // It lies in none of the rows.
  await expect(place(view)).toHaveText("");
  await limit(view).fill("15");
  await limit(view).press("Enter");
  // Neither the first nor the longest hold them, so they are read for: till then the rows stay.
  const letGo = await holdCounts(page, ["pairsOn"]);
  await over(view).click();
  await expect(over(view)).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => says(view)).toMatch(/^1,501 of 12,002/);
  await expect.poll(async () => (await read(view)).length).toBeGreaterThan(2);
  await letGo();
  await expect(place(view)).toHaveText("1,501 of 1,501");
  await list(view).locator('[part~="list-rows"]').press("Home");
  await expect.poll(async () => (await read(view))[0]).toEqual(["105.100 ms", "20 µs"].map(nbsp));
  // More under it than are listed: the first of them in time, and by their length the shortest.
  await under(view).click();
  await expect.poll(() => says(view)).toMatch(/^the first 10,000 of 10,501/);
  const order = list(view).locator(".order select");
  await order.selectOption({ label: "Shortest first" });
  await expect.poll(() => says(view)).toMatch(/^the shortest 1,000 of 10,501/);
  await order.selectOption({ label: "Longest first" });
  await expect.poll(() => says(view)).toMatch(/^the longest 1,000 of 10,501/);
});

test("the figures keep their places while pairs of other edges are looked for", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  const lefts = () => list(view).locator(".chips .chip").evaluateAll((all) => all.map((c) => Math.round(c.getBoundingClientRect().left)));
  const were = await lefts();
  const letGo = await holdCounts(page, ["pairsOn"]);
  await ask(view, 1, { kind: "fall" });
  await expect.poll(() => figures(view)).toEqual(["\u2013", "\u2013", "\u2013"]);
  expect(await lefts()).toEqual(were);
  await letGo();
  await expect.poll(() => figures(view)).not.toContain("\u2013");
});

test("the keyboard goes through the sentence, the limit, the figures and the rows, and Escape back to the plot", async ({ page }, info) => {
  const { view } = await open(page, info);
  await openPairs(view);
  await limit(view).fill("10");
  await limit(view).press("Enter");
  await expect(over(view)).toBeVisible();
  await inHead(view, "wire 0").focus();
  const active = () => view.evaluate((v) => {
    const a = v.shadowRoot!.activeElement as HTMLElement;
    return a.classList.contains("rows") ? "rows" : (a.dataset.key ?? a.getAttribute("aria-label") ?? a.textContent!);
  });
  const stops = [await active()];
  for (let k = 0; k < 40 && stops.at(-1) !== "rows"; k++) {
    await page.keyboard.press("Tab");
    stops.push(await active());
  }
  expect(stops).toEqual(["wire 0", "kind 0", "wire 1", "kind 1", "order", "copy", "save", "shut", "under", "limit", "over", "narrows shortest", "narrows median", "narrows longest", "beside", "lone 0", "lone 1", "unsure", "wider", "rows"]);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(details(view)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(view.locator(".plot")).toBeFocused();
  await expect(list(view)).toBeVisible();
});

test("the pairs listed are marked along the strip, and those over a limit alone where they are listed alone", async ({ page }, info) => {
  const { view } = await open(page, info);
  const line = () => view.evaluate((v) => {
    const c = [...v.shadowRoot!.querySelectorAll<HTMLCanvasElement>("canvas")].find((c) => c.closest(".strip"))!;
    return [...new Uint32Array(c.getContext("2d")!.getImageData(0, 1, c.width, 1).data.buffer)];
  });
  const bare = await line();
  /** How many stretches of the strip's top are drawn otherwise than with no list open. */
  const marks = async () => (await line()).map((c, x) => c !== bare[x]).filter((on, x, all) => on && !all[x - 1]).length;
  await openPairs(view);
  await expect.poll(marks).toBe(38);
  await limit(view).fill("10");
  await limit(view).press("Enter");
  await over(view).click();
  await expect.poll(marks).toBe(2);
  await entry(view, "pairs").click();
  await expect.poll(marks).toBe(0);
});
