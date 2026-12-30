// The find of a view's foot, on e2e/pages/view.html: it looks for what is typed in every decoder's
// items, the notes' words and the channels' names, over the whole capture, and takes a time.
// swd-long has 2,000 pairs of a MEM-AP read and the DP read of its data after it, in blocks of
// 4 KiB, with a decode record (swd-long.record.tickwave) and without (swd-long.bundle.tickwave),
// where a find comes behind the pass. swd-longer has 16,000, which a find reads in pieces.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, statSync } from "node:fs";
import { count, details, entry, inHead, list, openList, pressAsItGrows, rows, shelf, traces } from "./shelf.ts";

const RECORD = "fixtures/swd-long.record.tickwave";
const PLAIN = "fixtures/swd-long.bundle.tickwave";
const LONGER = "fixtures/swd-longer.record.tickwave";
/** Data one DP read gives, at 98 µs, and no other. */
const ONCE = "0x3C6EF362";
/** Each of the longer recording's reads past those of its open waits, so a find takes seconds. */
const SLOW = "after=30&stall=150";
/** In the data of a few hundred of its reads, and in no other row. */
const SOME = "9e";

test.skip(![RECORD, PLAIN, LONGER].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

/** The view over `query`, drawn, its find open. */
async function finding(page: Page, query: string): Promise<Locator> {
  await page.addInitScript(() => {
    const copied: string[] = [];
    (window as unknown as { copied: string[] }).copied = copied;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void copied.push(t) } });
  });
  await page.goto(`/e2e/pages/view.html?open&editor&${query}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  await openList(view, "find");
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const win = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const item = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { start: number; end: number; label: string; kind: string } | null }).selectedItem);
const copied = (page: Page) => page.evaluate(() => (window as unknown as { copied: string[] }).copied);
const box = (view: Locator) => view.getByRole("textbox", { name: "Find", exact: true });
const words = (view: Locator) => rows(view).locator(".words").allTextContents();
/** Waits until `n` are found and nothing more is looked at. */
const found = (view: Locator, n: string, timeout = 5_000) => expect(count(view)).toHaveText(`all ${n}`, { timeout });
const tag = () => `find-${test.info().testId}-${test.info().repeatEachIndex}-${Date.now()}`;
/** The ranges of the recording the page of `tag` has asked the server for, in order. */
async function read(page: Page, tag: string): Promise<RegExpExecArray[]> {
  const log = (await (await page.request.get(`/__log?tag=${tag}`)).json()) as { url: string; range: string | null }[];
  return log.flatMap((e) => (e.range ? [/bytes=(\d*)-(\d*)/.exec(e.range)!] : []));
}

/** How many times it has, and for how many bytes. */
async function asked(page: Page, tag: string): Promise<{ reads: number; bytes: number }> {
  const ranges = await read(page, tag);
  return { reads: ranges.length, bytes: ranges.reduce((n, m) => n + (m[1] === "" ? Number(m[2]) : Number(m[2]) - Number(m[1]) + 1), 0) };
}

/** Every frame from now on: where the shelf's parts stand, what the count says and whether that is
 * live, and the row at the top of those on screen. */
const watch = (view: Locator) => view.evaluate((v) => {
  const root = v.shadowRoot!;
  const at = (s: string) => { const r = root.querySelector(s)!.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].join(" "); };
  const frames: { parts: string; line: string; live: string | null; top: string }[] = [];
  (window as unknown as { frames: typeof frames }).frames = frames;
  const frame = () => {
    const list = root.querySelector(".list .rows")!;
    const y = list.getBoundingClientRect().top;
    const top = [...list.querySelectorAll("[role=option]")].map((r) => [r, r.getBoundingClientRect()] as const).filter(([, b]) => b.bottom > y + 1).sort(([, a], [, b]) => a.top - b.top)[0];
    const count = root.querySelector(".list .count")!;
    frames.push({
      parts: ["input.find", ".list .l1", ".list .seg", ".shelf", ".foot"].map(at).join(" | "),
      line: count.textContent!,
      live: count.getAttribute("aria-live"),
      top: top ? `${top[0].getAttribute("aria-label")} at ${top[1].top - y}` : "",
    });
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
});
const frames = (page: Page) => page.evaluate(() => (window as unknown as { frames: { parts: string; line: string; live: string | null; top: string }[] }).frames);

test("typed over the whole capture, text finds its item; a press on the row zooms to it, selects it and leaves the row where it is", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await finding(page, `src=${RECORD}`);
  await box(view).fill(`dp ${ONCE}`);
  await found(view, "1");
  expect(await words(view)).toEqual([`Read DP 0x0C: OK, ${ONCE}`]);
  await box(view).fill("0x0c");
  await found(view, "4,000");
  // From tens of microseconds to hundreds, the words stand in a column.
  await expect(rows(view).first().locator(".time")).toHaveText(/^\d\d\.\d+\sµs$/);
  const scroll = list(view).locator(".rows");
  // Off the middle of the rows on screen, and far enough down to be brought there.
  await scroll.evaluate((r) => (r.scrollTop = 100 * 27 + 7));
  const row = list(view).locator("[role=option][aria-posinset='104']");
  await expect(row).toBeVisible();
  const lefts = await rows(view).locator(".words").evaluateAll((l) => l.map((e) => e.getBoundingClientRect().left));
  expect(new Set(lefts).size).toBe(1);
  const label = (await row.locator(".words").textContent())!;
  expect(label).toMatch(/^Read DP 0x0C: OK, 0x/);
  // Found and measured in one go: the list can draw its rows afresh between the two.
  const place = () => scroll.evaluate((rows) => rows.querySelector("[aria-posinset='104']")!.getBoundingClientRect().top - rows.getBoundingClientRect().top);
  const at = await place();
  await row.click();
  await expect.poll(async () => (await item(view))?.label).toBe(label);
  await expect(row).toHaveAttribute("aria-selected", "true");
  expect(await place()).toBe(at);
  await settled(view);
  const [w, i] = [await win(view), (await item(view))!];
  // As "Zoom to it" shows an item: a quarter of its length either side.
  expect(w.start).toBeCloseTo(i.start - (i.end - i.start) / 4, -1);
  expect(w.end).toBeCloseTo(i.end + (i.end - i.start) / 4, -1);
  await expect(details(view).locator(".heading")).toHaveText(label);
  // The keys go on from there.
  await scroll.press("ArrowUp");
  await scroll.press("Enter");
  await expect.poll(async () => (await item(view))?.label).toBe("Read AP 0x0C: OK, 0x00000000");
  await expect(list(view).locator("[role=option][aria-posinset='103']")).toHaveAttribute("aria-selected", "true");
});

test("from a window that holds items, a match far outside it is found, and a press on its row pans there, the window keeping its span", async ({ page }) => {
  const view = await finding(page, `src=${RECORD}&window=40000000%2040100000`);
  await box(view).fill(ONCE);
  await expect(count(view)).toHaveText(/^all \d$/);
  await rows(view).first().click();
  await expect.poll(async () => (await item(view))?.label).toBe(`Read DP 0x0C: OK, ${ONCE}`);
  await settled(view);
  const [w, i] = [await win(view), (await item(view))!];
  expect(w.end - w.start).toBeCloseTo(100_000, 0);
  expect(i.start >= w.start && i.end <= w.end, `${i.start} to ${i.end} in ${w.start} to ${w.end}`).toBe(true);
});

for (const [how, src] of [["from the decode record", RECORD], ["behind the pass", PLAIN]]) {
  test(`${how}, items side by side are one match, whichever blocks they lie in`, async ({ page }) => {
    const view = await finding(page, `src=${src}`);
    // Each MEM-AP read with the DP read after it.
    await box(view).fill("ap ok dp ok");
    await found(view, "2,000", 20_000);
    // The count can stand a frame before the first rows do.
    await expect.poll(async () => (await words(view))[0]).toBe("Read AP 0x0C: OK, 0x00000000 DP");
  });
}

test("nothing is said to have what is typed only once it has looked everywhere", async ({ page }) => {
  const view = await finding(page, `src=${LONGER}&${SLOW}`);
  const none = list(view).locator(".none");
  await box(view).fill("no such thing");
  await expect(none).toHaveText("None so far.");
  await expect(none).toHaveText("Nothing has that on it.", { timeout: 60_000 });
  await expect(count(view)).not.toContainText("%");
});

test("a find in pieces misses no match that two of them share", async ({ page }) => {
  const view = await finding(page, `src=${LONGER}&window=0%20100000`);
  await box(view).fill(`dp ${SOME}`);
  await expect(count(view)).toHaveText(/^all \d+$/, { timeout: 20_000 });
  const reads = (await count(view).textContent())!;
  // Each of those reads comes after an AP's.
  await box(view).fill(`ap dp ${SOME}`);
  await expect.poll(() => words(view)).toContainEqual(expect.stringMatching(/^Read AP .* DP$/));
  await expect(count(view)).toHaveText(reads, { timeout: 20_000 });
});

test("text typed on while a find runs leaves the last text's rows alone", async ({ page }) => {
  const view = await finding(page, `src=${LONGER}&window=0%20100000&tag=${tag()}&${SLOW}`);
  await box(view).pressSequentially(SOME);
  await expect.poll(async () => (await words(view)).length, { timeout: 20_000 }).toBeGreaterThan(3);
  await expect(count(view)).toHaveText(/ so far \d+ %$/);
  await box(view).fill("");
  await box(view).pressSequentially("write", { delay: 20 });
  await found(view, "3", 25_000);
  const writes = await words(view);
  expect(writes).toHaveLength(3);
  expect(writes.filter((l) => !l.startsWith("Write "))).toEqual([]);
});

test("a chip narrows to its group, pressed as its count goes up", async ({ page }) => {
  test.slow();
  const view = await finding(page, `src=${LONGER}&window=0%20100000&tag=${tag()}&${SLOW}`);
  await box(view).fill(SOME);
  const chip = list(view).locator(".chip").first();
  await expect(chip).toBeVisible({ timeout: 20_000 });
  await pressAsItGrows(chip, chip.locator("b"));
  await expect(chip).toHaveAttribute("aria-pressed", "true");
});

test("as rows come in, nothing in the shelf moves, the rows on screen among it, and the count is read out once, as the find ends", async ({ page }) => {
  const view = await finding(page, `src=${LONGER}&window=0%20100000&tag=${tag()}&${SLOW}`);
  await box(view).fill(SOME);
  await expect.poll(() => rows(view).count(), { timeout: 20_000 }).toBeGreaterThan(5);
  await watch(view);
  await expect(count(view)).toHaveText(/^\d\d+ so far \d+ %$/, { timeout: 20_000 });
  await list(view).locator(".rows").evaluate((r) => (r.scrollTop = 7));
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const scrolled = (await frames(page)).length;
  await expect(count(view)).toHaveText(/^all \d+$/, { timeout: 25_000 });
  const seen = await frames(page);
  const counts = new Set(seen.map((f) => f.line));
  expect(counts.size, `it counted as it went: ${[...counts].join("; ")}`).toBeGreaterThan(2);
  expect([...new Set(seen.map((f) => f.parts))]).toHaveLength(1);
  expect([...new Set(seen.slice(scrolled).map((f) => f.top))]).toEqual([expect.stringMatching(/ at -7$/)]);
  for (const f of seen) expect(f.live, f.line).toBe(f.line.endsWith("%") ? "off" : "polite");
});

test("Escape empties the field, the focus staying there; pressed again, it gives the focus back to the plot, the shelf staying open", async ({ page }) => {
  const view = await finding(page, `src=${RECORD}&window=40000000%2040100000`);
  await box(view).fill("write");
  await found(view, "3");
  await box(view).press("Escape");
  await expect(box(view)).toHaveValue("");
  await expect(rows(view)).toHaveCount(0);
  await expect(box(view)).toBeFocused();
  await box(view).press("Escape");
  await expect(view.locator(".plot")).toBeFocused();
  await expect(shelf(view)).toBeVisible();
});

test("none found says so, until more is typed", async ({ page }) => {
  const view = await finding(page, `src=${RECORD}&window=40000000%2040100000`);
  const none = list(view).locator(".none");
  await box(view).fill("no such thing");
  await expect(none).toHaveText("Nothing has that on it.");
  await expect(rows(view)).toHaveCount(0);
  await box(view).fill("write");
  await found(view, "3");
  await expect(none).toBeHidden();
  await expect(rows(view)).toHaveCount(3);
  // What stands beside them is drawn again, too.
  await expect.poll(() => traces(view)).toBe(3);
});

test("the groups say how many of each kind there are; one pressed keeps to its rows, Show all brings the others back, and Copy takes those shown", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await finding(page, `src=${RECORD}`);
  await box(view).fill("ok");
  await expect(count(view)).toHaveText(/^all [\d,]+$/);
  const all = (await count(view).textContent())!.slice(4);
  const chips = list(view).locator(".chip");
  const groups = () => chips.evaluateAll((c) => c.map((e) => [e.querySelector("span")!.textContent!, Number(e.querySelector("b")!.textContent!.replace(",", ""))] as const));
  await expect.poll(async () => (await groups()).reduce((n, [, k]) => n + k, 0)).toBe(Number(all.replace(",", "")));
  const said = await groups();
  expect(said.length).toBeGreaterThan(1);
  // The largest first.
  expect(said.map(([, k]) => k)).toEqual(said.map(([, k]) => k).sort((a, b) => b - a));
  await box(view).fill("write");
  await found(view, "3");
  const written = await words(view);
  await box(view).fill("ok");
  await expect(count(view)).toHaveText(`all ${all}`);
  const [name, n] = said[1];
  await chips.nth(1).click();
  await expect(count(view)).toContainText(`${n.toLocaleString("en-US")} of ${all}`);
  await expect(chips.nth(1)).toHaveAttribute("aria-pressed", "true");
  expect(await rows(view).first().getAttribute("aria-label")).toContain(name.split(" ").slice(1).join(" "));
  await inHead(view, "show-all").click();
  await expect(count(view)).toHaveText(`all ${all}`);
  await expect(chips.nth(1)).toHaveAttribute("aria-pressed", "false");
  await box(view).fill("write");
  await found(view, "3");
  await inHead(view, "copy").click();
  await expect.poll(() => copied(page)).toHaveLength(1);
  const lines = (await copied(page))[0].trimEnd().split("\n");
  expect(lines[0]).toBe("time (ms)\tkind\tlabel\tmarked");
  expect(lines.slice(1).map((l) => l.split("\t")[2])).toEqual(written);
  await expect(list(view).locator(".l2 .said")).toHaveText("Copied 3 rows");
});

test("a group chosen stays chosen as other text is typed; where none of it is found all are shown, until some of it is again", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await finding(page, `src=${RECORD}`);
  await box(view).fill("ok");
  await expect(count(view)).toHaveText(/^all [\d,]+$/);
  const chips = list(view).locator(".chip");
  const on = list(view).locator('.chip[aria-pressed="true"]');
  const [name, n] = await chips.nth(1).evaluate((c) => [c.querySelector("span")!.textContent!, c.querySelector("b")!.textContent!]);
  await chips.nth(1).click();
  const narrowed = new RegExp(`^${n} of [\\d,]+ `);
  await expect(count(view)).toHaveText(narrowed);
  // Fewer letters find more, of that group too.
  await box(view).press("Backspace");
  await expect(on.locator("span")).toHaveText(name);
  await expect(count(view)).toHaveText(/^[\d,]+ of [\d,]+ /);
  await box(view).fill(ONCE);
  await found(view, "1");
  await expect(on).toHaveCount(0);
  await expect(rows(view)).toHaveCount(1);
  await box(view).fill("ok");
  await expect(count(view)).toHaveText(narrowed);
  await expect(on.locator("span")).toHaveText(name);
  await box(view).press("Escape");
  await expect(list(view).locator(".chip[aria-pressed]")).toHaveCount(0);
  await expect(count(view)).toHaveText("");
  await box(view).fill("ok");
  await expect(count(view)).toHaveText(narrowed);
  // Pressed again, it lets go of it for good.
  await on.click();
  await box(view).fill("write");
  await found(view, "3");
  await expect(on).toHaveCount(0);
});

test("a changed setting of the decoder finds the text again, and set back, finds it as it did", async ({ page }) => {
  const view = await finding(page, `src=${RECORD}&window=40000000%2040100000`);
  await box(view).fill("ok");
  await expect(count(view)).toHaveText(/^all [\d,]+$/);
  const said = (await count(view).textContent())!;
  // From the first: where the list stands is by the rows there were meanwhile.
  const first = async () => {
    await view.locator('[part~="list-rows"]').evaluate((l) => void (l.scrollTop = 0));
    return words(view);
  };
  await first();
  await expect(view.locator("#list-row-0")).toBeVisible();
  const [before, recipe] = [await words(view), await view.evaluate((v) => (v as unknown as { recipe: string }).recipe)];
  const set = (r: string) => view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), r);
  await set(recipe.replace("[decode.settings]", "[decode.settings]\nturnaround = 2"));
  await expect.poll(async () => { const s = (await count(view).textContent())!; return s !== said && /^all [\d,]+$/.test(s); }, { timeout: 20_000 }).toBe(true);
  await expect.poll(first).not.toEqual(before);
  await expect(box(view)).toHaveValue("ok");
  await set(recipe);
  await expect(count(view)).toHaveText(said, { timeout: 20_000 });
  await expect.poll(first).toEqual(before);
});

test("a decoder added while the find stands open is looked in, too", async ({ page }) => {
  const view = await finding(page, "src=fixtures/identify-swd.tickwave&window=377000000%20377200000");
  await box(view).fill("read dp");
  await expect(list(view).locator(".none")).toHaveText("Nothing has that on it.");
  await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n'));
  await expect(rows(view).first()).toContainText("Read DP", { timeout: 20_000 });
});

test("it looks in every decoder at once, and keeps its text while it is shut", async ({ page }) => {
  const view = await finding(page, `src=${RECORD}&window=20000000%2020100000`);
  const recipe = await view.evaluate((v) => (v as unknown as { recipe: string }).recipe);
  const adi = '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  await box(view).fill("read");
  await expect(count(view)).toHaveText(/^all [\d,]+$/);
  const wire = await words(view);
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${recipe}\n${adi}`);
  await expect(list(view).locator(".chip", { hasText: "ADIv5" }).first()).toBeVisible({ timeout: 20_000 });
  await expect(list(view).locator(".chip", { hasText: "SWD" }).first()).toBeVisible();
  await expect.poll(() => words(view)).not.toEqual(wire);
  const both = await words(view);
  // Shut as a text is typed, with its answer still to come.
  await view.evaluate((v) => {
    const [box, control] = ["input.find", '[part~="foot-button"][data-key="find"]'].map((s) => v.shadowRoot!.querySelector<HTMLElement>(s)!);
    box.dispatchEvent(new Event("input"));
    control.click();
  });
  await expect(shelf(view)).toBeHidden();
  await settled(view);
  await openList(view, "find");
  await expect(box(view)).toHaveValue("read");
  await expect.poll(() => words(view), { timeout: 20_000 }).toEqual(both);
});

test("a time typed is offered to go to, a channel by its name, and a note by its words", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await finding(page, "src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  const plot = view.locator(".plot");
  await box(view).fill("377.12 ms");
  await expect(rows(view)).toHaveCount(1);
  await expect(rows(view).first()).toContainText("go to this time");
  await box(view).press("Enter");
  await expect.poll(async () => { const w = await win(view); return w.start < 377_120_000 && 377_120_000 < w.end && (w.start + w.end) / 2; }).toBeCloseTo(377_120_000, -4);
  await box(view).fill("swdio");
  await expect(rows(view).filter({ hasText: "SWDIO" }).first()).toBeVisible();
  await box(view).fill("ID register");
  const note = rows(view).filter({ hasText: "ID register" }).first();
  await expect(note).toBeVisible();
  await note.click();
  await expect(details(view)).toContainText("ID register");
  await expect(plot).toBeVisible();
});

test("a note copied from a find has its time as the items beside it do", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await finding(page, "src=fixtures/decoding.record.tickwave");
  await box(view).fill("read");
  await expect(count(view)).toHaveText(/^all [\d,]+$/);
  await inHead(view, "copy").click();
  await expect.poll(() => copied(page)).toHaveLength(1);
  const lines = (await copied(page))[0].split("\n");
  expect(lines[0]).toBe("time (ms)\tkind\tlabel\tmarked");
  expect(lines).toContain("377.094557\ttransfer\tRead DP 0x00: OK, 0x6BA02477\t");
  expect(lines).toContain("377.094557\tnote\tReading the debug port's ID register\t");
});

test("a find where nothing is decoded copies the notes it finds", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await finding(page, "src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  await box(view).fill("ID register");
  await expect(rows(view).first()).toBeVisible();
  await inHead(view, "copy").click();
  await expect.poll(() => copied(page)).toHaveLength(1);
  expect((await copied(page))[0]).toBe("time (ms)\tkind\tlabel\tmarked\n377.094557\tnote\tReading the debug port's ID register\t\n");
});

test("the find's field stands for its name in the head: one magnifier", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await finding(page, `src=${RECORD}`);
  await expect(box(view)).toBeVisible();
  const heads = () => list(view).locator(".l1").evaluate((l) => [...l.querySelectorAll("svg, b")].filter((e) => e.getClientRects().length > 0 && !e.closest("button")).map((e) => e.localName));
  expect(await heads()).toEqual(["svg"]);
  await openList(view, "wire");
  expect(await heads()).toEqual(["svg", "b"]);
});

test("/ opens it with the caret in its field, from the plot and from a list, and types itself in a field", async ({ page }) => {
  await page.goto(`/e2e/pages/view.html?open&editor&src=${RECORD}&window=20000000%2020100000`);
  const view = page.locator("#v");
  await expect(entry(view, "wire")).toBeVisible({ timeout: 20_000 });
  await view.locator(".plot").focus();
  await page.keyboard.press("/");
  await expect(box(view)).toBeFocused();
  await expect(box(view)).toHaveValue("");
  await page.keyboard.type("1/2");
  await expect(box(view)).toHaveValue("1/2");
  await openList(view, "wire");
  await list(view).locator(".rows").focus();
  await page.keyboard.press("/");
  await expect(box(view)).toBeFocused();
  // Its words are taken whole, so typing begins anew.
  await page.keyboard.type("w");
  await expect(box(view)).toHaveValue("w");
});

test("a page that never types fetches no more for the find than for its tracks; typing fetches the rest of the capture once", async ({ page }) => {
  const at = tag();
  const view = await finding(page, `src=${RECORD}&window=20000000%2020100000&tag=${at}`);
  const shown = await asked(page, at);
  await page.waitForTimeout(500);
  expect(await asked(page, at)).toEqual(shown);
  await box(view).fill("read");
  await found(view, "4,000");
  const once = await asked(page, at);
  // What the decode didn't hold of the file, and no block twice.
  expect(once.bytes).toBeGreaterThan(shown.bytes + 100_000);
  expect(once.bytes).toBeLessThan(383_114 + shown.bytes);
  await box(view).fill("write");
  await found(view, "3");
  // No more than the blocks the traces beside these rows draw.
  await page.waitForTimeout(500);
  expect((await asked(page, at)).bytes).toBeLessThan(once.bytes + 10_000);
});

test("a pan while a find runs goes first: the find's requests stop for it, and go on after", async ({ page }) => {
  const at = tag();
  const view = await finding(page, `src=${LONGER}&window=0%20100000&tag=${at}&${SLOW}`);
  /** Where each read since a pan to `to` starts, as a share of the file, once it shows its items. */
  const pan = async (to: number) => {
    const { length } = await read(page, at);
    await view.evaluate((v, to) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(to, to + 100_000), to);
    await settled(view);
    return (await read(page, at)).slice(length).map((r) => Number(r[1]) / statSync(LONGER).size);
  };
  await pan(300_000_000);
  await box(view).fill(SOME);
  await expect(count(view)).toHaveText("0 so far 0 %");
  const before = await asked(page, at);
  const since = await pan(200_000_000);
  // The pan's reads lie past a third of the file, which the find comes to seconds later. Few of the
  // find's go out before the last of them: its first piece alone has some 70.
  const last = since.findLastIndex((s) => s > 1 / 3);
  expect(last).toBeGreaterThan(5);
  expect(since.slice(0, last).filter((s) => s < 1 / 3).length).toBeLessThan(40);
  await expect(count(view)).toHaveText("0 so far 0 %");
  await expect(count(view)).toHaveText(/^all \d+$/, { timeout: 25_000 });
  expect((await asked(page, at)).reads - before.reads).toBeGreaterThan(100);
});

test("another recording opened as text is typed shuts it, and it opens empty", async ({ page }) => {
  const view = await finding(page, `src=${RECORD}&window=20000000%2020100000`);
  await box(view).fill("read");
  await found(view, "4,000");
  await view.evaluate((v, src) => {
    v.shadowRoot!.querySelector("input.find")!.dispatchEvent(new Event("input"));
    v.setAttribute("src", src);
  }, `../../${LONGER}`);
  await expect(shelf(view)).toBeHidden();
  await settled(view);
  await openList(view, "find");
  await expect(box(view)).toHaveValue("");
  await expect(rows(view)).toHaveCount(0);
});

test("the field is named Find and says what it takes", async ({ page }) => {
  const view = await finding(page, `src=${RECORD}&window=40000000%2040100000`);
  await expect(box(view)).toHaveAccessibleDescription('Items side by side that hold these words, such as 0x1A 0x20. "Text" in quotes is its bytes.');
});
