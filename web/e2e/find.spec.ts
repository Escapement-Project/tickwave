// The List's box in a decoded view's side panel, on e2e/pages/view.html: it finds what is typed
// among the listed analysis's items, over the whole capture or the span the List lists. swd-long
// has 2,000 pairs of a MEM-AP read and the DP read of its data after it, in blocks of 4 KiB, with a
// decode record (swd-long.record.tickwave) and without (swd-long.bundle.tickwave), where a find
// comes behind the pass. swd-longer has 16,000, which a find reads in pieces.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, statSync } from "node:fs";
import { fromMenu, pick } from "./menus.ts";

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

/** The view over `query`, drawn, its panel on the List; under the plot unless `beside`. */
async function list(page: Page, query: string, beside = false): Promise<Locator> {
  await page.addInitScript(() => {
    const copied: string[] = [];
    (window as unknown as { copied: string[] }).copied = copied;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void copied.push(t) } });
  });
  await page.goto(`/e2e/pages/view.html?open&${query}`);
  const view = page.locator("#v");
  if (!beside) await view.evaluate((v) => (v as HTMLElement).style.setProperty("--tickwave-panel-beside", "none"));
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  await view.locator(".toolbar button.panel-open").click();
  await view.locator("[role=tab][data-tab=list]").click();
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const win = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const item = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { start: number; end: number; label: string; kind: string } | null }).selectedItem);
const copied = (page: Page) => page.evaluate(() => (window as unknown as { copied: string[] }).copied);
const box = (view: Locator) => view.getByRole("textbox", { name: "Find", exact: true });
const line = (view: Locator) => view.locator(".panel .tab-note");
const rows = (view: Locator) => view.locator(".panel .rows .row");
const labels = (view: Locator) => rows(view).locator(".label").allTextContents();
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

/** Every frame from now on: where the panel's parts stand, its line and whether that is live, and the
 * row at the top of those on screen. */
const watch = (view: Locator) => view.evaluate((v) => {
  const root = v.shadowRoot!;
  const at = (s: string) => { const r = root.querySelector(s)!.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].join(" "); };
  const frames: { parts: string; line: string; live: string | null; top: string }[] = [];
  (window as unknown as { frames: typeof frames }).frames = frames;
  const frame = () => {
    const list = root.querySelector(".rows")!;
    const y = list.getBoundingClientRect().top;
    const top = [...list.querySelectorAll(".row")].find((r) => r.getBoundingClientRect().bottom > y + 1);
    const note = root.querySelector(".tab-note")!;
    frames.push({
      parts: [".find", ".tab-note", "[role=tablist]", ".panel", ".rows"].map(at).join(" | "),
      line: note.textContent!,
      live: note.getAttribute("aria-live"),
      top: top ? `${top.textContent} at ${top.getBoundingClientRect().top - y}` : "",
    });
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
});
const frames = (page: Page) => page.evaluate(() => (window as unknown as { frames: { parts: string; line: string; live: string | null; top: string }[] }).frames);

test("typed from the whole capture, which only counts its items, text finds its item; a click on the row zooms to it, selects it and leaves the row where it is", async ({ page }) => {
  const view = await list(page, `src=${RECORD}`);
  await expect(line(view)).toHaveText("Zoom in to list items.");
  await box(view).fill(`dp ${ONCE}`);
  await expect(line(view)).toHaveText("1 found in the whole capture");
  expect(await labels(view)).toEqual([`Read DP 0x0C: OK, ${ONCE}`]);
  await box(view).fill("0x0c");
  await expect(line(view)).toHaveText("4,000 found in the whole capture");
  // From tens of microseconds to hundreds, their kinds and labels stand in columns.
  await expect(rows(view).first().locator(".time")).toHaveText(/^\d\d\.\d+\sµs$/);
  await expect(rows(view).nth(8).locator(".time")).toHaveText(/^\d{3}\.\d+\sµs$/);
  const lefts = await rows(view).locator(".label").evaluateAll((l) => l.map((e) => e.getBoundingClientRect().left));
  expect(new Set(lefts).size).toBe(1);
  // Off the middle of the rows on screen, and far enough down to be brought there.
  await view.locator(".panel .rows").evaluate((r) => (r.scrollTop = 100 * 18 + 7));
  const row = view.locator(".panel .rows .row[aria-posinset='104']");
  await expect(row).toBeVisible();
  const label = (await row.locator(".label").textContent())!;
  expect(label).toMatch(/^Read DP 0x0C: OK, 0x/);
  // Found and measured in one go: the List can draw its rows afresh between the two.
  const place = () => view.locator(".panel .rows").evaluate((rows) => rows.querySelector(".row[aria-posinset='104']")!.getBoundingClientRect().top - rows.getBoundingClientRect().top);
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
  // The keys go on from there, as over the window's rows.
  await view.locator(".panel .rows").press("ArrowUp");
  await view.locator(".panel .rows").press("Enter");
  await expect.poll(async () => (await item(view))?.label).toBe("Read AP 0x0C: OK, 0x00000000");
  await expect(view.locator(".panel .rows .row[aria-posinset='103']")).toHaveAttribute("aria-selected", "true");
  await row.click();
  await view.locator("[role=tab][data-tab=selected]").click();
  await expect(view.locator(".panel .heading")).toHaveText(label);
});

test("from a window that holds items, a match far outside it is found, and its row's click pans there, the window keeping its span", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=40000000%2040100000`);
  await box(view).fill(ONCE);
  await expect(line(view)).toHaveText(/^\d found in the whole capture$/);
  await rows(view).first().click();
  await expect.poll(async () => (await item(view))?.label).toBe(`Read DP 0x0C: OK, ${ONCE}`);
  await settled(view);
  const [w, i] = [await win(view), (await item(view))!];
  expect(w.end - w.start).toBeCloseTo(100_000, 0);
  expect(i.start >= w.start && i.end <= w.end, `${i.start} to ${i.end} in ${w.start} to ${w.end}`).toBe(true);
});

for (const [how, src] of [["from the decode record", RECORD], ["behind the pass", PLAIN]]) {
  test(`${how}, items side by side are one match, whichever blocks they lie in`, async ({ page }) => {
    const view = await list(page, `src=${src}`);
    // Each MEM-AP read with the DP read after it.
    await box(view).fill("ap ok dp ok");
    await expect(line(view)).toHaveText("2,000 found in the whole capture", { timeout: 20_000 });
    expect((await labels(view))[0]).toBe("Read AP 0x0C: OK, 0x00000000 DP");
  });
}

test("a find in pieces misses no match that two of them share", async ({ page }) => {
  const view = await list(page, `src=${LONGER}&window=0%20100000`);
  await box(view).fill(`dp ${SOME}`);
  await expect(line(view)).toHaveText(/^\d+ found in the whole capture$/, { timeout: 20_000 });
  const reads = (await line(view).textContent())!;
  // Each of those reads comes after an AP's.
  await box(view).fill(`ap dp ${SOME}`);
  await expect.poll(() => labels(view)).toContainEqual(expect.stringMatching(/^Read AP .* DP$/));
  await expect(line(view)).toHaveText(reads, { timeout: 20_000 });
});

test("text typed on while a find runs leaves the last text's rows alone", async ({ page }) => {
  const view = await list(page, `src=${LONGER}&window=0%20100000&tag=${tag()}&${SLOW}`);
  await box(view).pressSequentially(SOME);
  await expect.poll(async () => (await labels(view)).length, { timeout: 20_000 }).toBeGreaterThan(3);
  await expect(line(view)).toHaveText(/ found, \d+ %$/);
  await box(view).fill("");
  await box(view).pressSequentially("write", { delay: 20 });
  await expect(line(view)).toHaveText("3 found in the whole capture", { timeout: 25_000 });
  const found = await labels(view);
  expect(found).toHaveLength(3);
  expect(found.filter((l) => !l.startsWith("Write "))).toEqual([]);
});

test("as rows come in, nothing in the panel moves, the rows on screen among it, and the line is read out once, as the find ends", async ({ page }) => {
  const view = await list(page, `src=${LONGER}&window=0%20100000&tag=${tag()}&${SLOW}`);
  await box(view).fill(SOME);
  await expect(line(view)).toHaveText("None found, 0 %");
  await watch(view);
  await expect(line(view)).toHaveText(/^[1-9]\d+ found, \d+ %$/, { timeout: 20_000 });
  await view.locator(".panel .rows").evaluate((r) => (r.scrollTop = 20 * 18 + 7));
  await expect(rows(view).first()).toHaveAttribute("aria-posinset", "21");
  const scrolled = (await frames(page)).length;
  await expect(line(view)).toHaveText(/^\d+ found in the whole capture$/, { timeout: 25_000 });
  const seen = await frames(page);
  const counts = new Set(seen.map((f) => f.line));
  expect(counts.size, `it counted as it went: ${[...counts].join("; ")}`).toBeGreaterThan(2);
  expect([...new Set(seen.map((f) => f.parts))]).toHaveLength(1);
  expect([...new Set(seen.slice(scrolled).map((f) => f.top))]).toEqual([expect.stringMatching(/ at -7$/)]);
  for (const f of seen) expect(f.live, f.line).toBe(f.line.endsWith("%") ? "off" : "polite");
});

test("Escape empties the box, which gives the List back its window, nothing in the panel moving; pressed again, it gives the focus back to the plot", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=40000000%2040100000`);
  await expect.poll(() => rows(view).count()).toBeGreaterThan(5);
  const before = await labels(view);
  await box(view).fill("write");
  await expect(line(view)).toHaveText("3 found in the whole capture");
  await watch(view);
  await box(view).press("Escape");
  await expect(box(view)).toHaveValue("");
  await expect.poll(() => labels(view)).toEqual(before);
  await expect(line(view)).toHaveText("");
  await expect(box(view)).toBeFocused();
  expect(new Set((await frames(page)).map((f) => f.parts)).size).toBe(1);
  await box(view).press("Escape");
  await expect(view.locator(".plot")).toBeFocused();
  await expect(view.locator(".panel")).toBeVisible();
});

test("none found says so, until more is typed; text of no word leaves the List as it is", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=40000000%2040100000`);
  await expect.poll(() => rows(view).count()).toBeGreaterThan(5);
  const before = await labels(view);
  await box(view).fill("no such thing");
  await expect(line(view)).toHaveText("None found in the whole capture");
  await expect(rows(view)).toHaveCount(0);
  /** Types `typed`, and gives all that the line and the first row say from then on. */
  const says = (typed: string) => box(view).evaluateHandle((b, typed) => {
    const panel = b.closest(".panel")!;
    const said: string[] = [];
    const say = () => said.push(panel.querySelector(".tab-note")!.textContent!, panel.querySelector(".rows .row .label")?.textContent ?? "");
    new MutationObserver(say).observe(panel, { subtree: true, childList: true, characterData: true });
    (b as HTMLInputElement).value = typed;
    b.dispatchEvent(new Event("input"));
    say();
    return said;
  }, typed);
  const write = await says("write");
  await expect(line(view)).toHaveText("3 found in the whole capture");
  await expect(rows(view)).toHaveCount(3);
  expect(await write.jsonValue()).not.toContain("None found in the whole capture");
  const first = (await labels(view))[0];
  const read = await says("read");
  await expect(line(view)).toHaveText("4,000 found in the whole capture");
  const said = await read.jsonValue();
  expect(said).not.toContain("3 found in the whole capture");
  expect(said).not.toContain(first);
  await box(view).fill(" , ");
  await expect.poll(() => labels(view)).toEqual(before);
  await expect(line(view)).toHaveText("");
});

test("Kinds narrows the rows found, and Copy the rows takes those shown", async ({ page }) => {
  const view = await list(page, `src=${RECORD}`);
  await box(view).fill("ok");
  await expect(line(view)).toHaveText(/ found in the whole capture$/);
  const all = await line(view).textContent();
  const kinds = new Set(await rows(view).locator(".kind").allTextContents());
  expect(kinds.size, [...kinds].join()).toBeGreaterThan(1);
  await pick(view, "list", "transfer", /^transfer$/);
  await page.keyboard.press("Escape");
  await expect(line(view)).not.toHaveText(all!);
  await expect(line(view)).toHaveText(/^4,003 found in the whole capture$/);
  expect(await rows(view).locator(".kind").allTextContents()).not.toContain("transfer");
  await box(view).fill("write");
  await pick(view, "list", "transfer", /^transfer$/);
  await page.keyboard.press("Escape");
  await expect(line(view)).toHaveText("3 found in the whole capture");
  await fromMenu(view, "list", "Copy the rows");
  await expect.poll(() => copied(page)).toHaveLength(1);
  const lines = (await copied(page))[0].trimEnd().split("\n");
  expect(lines[0]).toBe("time (ms)\tkind\tlabel\tmarked");
  expect(lines.slice(1).map((l) => l.split("\t")[2])).toEqual(await labels(view));
  await expect(view.locator(".panel .tab-bar .grow")).toHaveText("Copied 3 rows");
});

test("a changed setting of the decoder finds the text again, and set back, finds it as it did", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=40000000%2040100000`);
  await box(view).fill("ok");
  await expect(line(view)).toHaveText(/ found in the whole capture$/);
  const said = (await line(view).textContent())!;
  const [before, recipe] = [await labels(view), await view.evaluate((v) => (v as unknown as { recipe: string }).recipe)];
  const set = (r: string) => view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), r);
  await set(recipe.replace("[decode.settings]", "[decode.settings]\nturnaround = 2"));
  await expect.poll(async () => { const s = (await line(view).textContent())!; return s !== said && s.endsWith(" found in the whole capture"); }, { timeout: 20_000 }).toBe(true);
  expect(await labels(view)).not.toEqual(before);
  await expect(box(view)).toHaveValue("ok");
  await set(recipe);
  await expect(line(view)).toHaveText(said, { timeout: 20_000 });
  await expect.poll(() => labels(view)).toEqual(before);
});

test("the box keeps its text over the tabs and the analyses, and finds in the one listed; put away and opened again, it finds again", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=20000000%2020100000`);
  const recipe = await view.evaluate((v) => (v as unknown as { recipe: string }).recipe);
  const adi = '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${recipe}\n${adi}`);
  const which = view.locator(".panel select[data-key=analysis]");
  await expect(which).toBeVisible();
  await box(view).fill("read");
  await expect(line(view)).toHaveText("4,000 found in the whole capture");
  const wire = await labels(view);
  await which.selectOption({ index: 1 });
  await expect(line(view)).toHaveText(/ found in the whole capture$/, { timeout: 20_000 });
  await expect(box(view)).toHaveValue("read");
  await expect.poll(async () => (await labels(view)).length).toBeGreaterThan(0);
  expect(await labels(view)).not.toEqual(wire);
  await which.selectOption({ index: 0 });
  await expect.poll(() => labels(view)).toEqual(wire);
  await view.locator("[role=tab][data-tab=text]").click();
  await view.locator("[role=tab][data-tab=list]").click();
  await expect(box(view)).toHaveValue("read");
  await expect.poll(() => labels(view)).toEqual(wire);
  // Put away as a text is typed, with its answer still to come.
  await view.evaluate((v) => {
    const [box, control] = [".find", ".toolbar button.panel-open"].map((s) => v.shadowRoot!.querySelector<HTMLElement>(s)!);
    box.dispatchEvent(new Event("input"));
    control.click();
  });
  await expect(view.locator(".panel")).toBeHidden();
  await settled(view);
  await view.locator(".toolbar button.panel-open").click();
  await expect(box(view)).toHaveValue("read");
  await expect.poll(() => labels(view)).toEqual(wire);
  await expect(line(view)).toHaveText("4,000 found in the whole capture");
});

test("over a span, the List finds in that span alone, and lists it again once the box is emptied", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=20000000%2020400000`);
  const plot = (await view.locator(".plot").boundingBox())!;
  const y = plot.y + plot.height / 2;
  await page.keyboard.down("Shift");
  await page.mouse.move(plot.x + plot.width * 0.5, y);
  await page.mouse.down();
  await page.mouse.move(plot.x + plot.width * 0.7, y, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  const span = view.locator(".panel select[data-key=span]");
  const times = async () => (await rows(view).locator(".time").allTextContents()).map(parseFloat);
  const sel = (await view.evaluate((v) => (v as unknown as { selection: { start: number; end: number } }).selection))!;
  await span.selectOption("selection");
  await expect.poll(async () => (await times()).length).toBeGreaterThan(5);
  const listed = await labels(view);
  await box(view).fill("read");
  await expect(line(view)).toHaveText(/^\d+ found in the span$/);
  const found = await times();
  expect(found.length).toBeGreaterThan(3);
  // A transfer takes 12 µs, and one that runs into the span is in it.
  expect(found.filter((t) => t < sel.start / 1e6 - 0.013 || t > sel.end / 1e6)).toEqual([]);
  // Off to the capture's other end, a row brings its item back and stays where it is.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(40_000_000, 40_400_000));
  await settled(view);
  expect(await times()).toEqual(found);
  await rows(view).nth(2).click();
  await expect(rows(view).nth(2)).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await win(view)).end).toBeLessThan(21_000_000);
  // From the whole capture, which only counts its items, it zooms to it.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 48_000_000));
  await settled(view);
  await rows(view).nth(1).click();
  await expect.poll(async () => { const w = await win(view); return w.end - w.start; }).toBeLessThan(40_000);
  await span.selectOption("window");
  await expect(line(view)).toHaveText("4,000 found in the whole capture");
  await span.selectOption("selection");
  await expect(line(view)).toHaveText(/^\d+ found in the span$/);
  await box(view).press("Escape");
  await expect(line(view)).toHaveText("");
  await expect.poll(() => labels(view)).toEqual(listed);
});

test("a page that never types fetches no more for the List than for its tracks; typing fetches the rest of the capture once", async ({ page }) => {
  const at = tag();
  const view = await list(page, `src=${RECORD}&window=20000000%2020100000&tag=${at}`);
  await expect.poll(async () => (await rows(view).count())).toBeGreaterThan(5);
  const shown = await asked(page, at);
  await page.waitForTimeout(500);
  expect(await asked(page, at)).toEqual(shown);
  await box(view).fill("read");
  await expect(line(view)).toHaveText("4,000 found in the whole capture");
  const found = await asked(page, at);
  // What the decode didn't hold of the file, and no block twice.
  expect(found.bytes).toBeGreaterThan(shown.bytes + 100_000);
  expect(found.bytes).toBeLessThan(383_114 + shown.bytes);
  await box(view).fill("write");
  await expect(line(view)).toHaveText("3 found in the whole capture");
  expect(await asked(page, at)).toEqual(found);
});

test("a pan while a find runs goes first: the find's requests stop for it, and go on after", async ({ page }) => {
  const at = tag();
  const view = await list(page, `src=${LONGER}&window=0%20100000&tag=${at}&${SLOW}`);
  /** Where each read since a pan to `to` starts, as a share of the file, once it shows its items. */
  const pan = async (to: number) => {
    const { length } = await read(page, at);
    await view.evaluate((v, to) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(to, to + 100_000), to);
    await settled(view);
    return (await read(page, at)).slice(length).map((r) => Number(r[1]) / statSync(LONGER).size);
  };
  await pan(300_000_000);
  await box(view).fill(SOME);
  await expect(line(view)).toHaveText("None found, 0 %");
  const before = await asked(page, at);
  const since = await pan(200_000_000);
  // The pan's reads lie past a third of the file, which the find comes to seconds later. Few of the
  // find's go out before the last of them: its first piece alone has some 70.
  const last = since.findLastIndex((s) => s > 1 / 3);
  expect(last).toBeGreaterThan(5);
  expect(since.slice(0, last).filter((s) => s < 1 / 3).length).toBeLessThan(40);
  await expect(line(view)).toHaveText("None found, 0 %");
  await expect(line(view)).toHaveText(/^\d+ found in the whole capture$/, { timeout: 25_000 });
  expect((await asked(page, at)).reads - before.reads).toBeGreaterThan(100);
});

test("another recording opened as text is typed lists its own items, the box empty", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=20000000%2020100000`);
  await box(view).fill("read");
  await expect(line(view)).toHaveText("4,000 found in the whole capture");
  await view.evaluate((v, src) => {
    v.shadowRoot!.querySelector(".find")!.dispatchEvent(new Event("input"));
    v.setAttribute("src", src);
  }, `../../${LONGER}`);
  // The panel shows no List as the recording before goes, and the box goes with that.
  await expect(view.locator(".panel .find")).toHaveCount(0);
  await settled(view);
  if (await view.locator(".panel").isHidden()) await view.locator(".toolbar button.panel-open").click();
  await view.locator("[role=tab][data-tab=list]").click();
  await expect(box(view)).toHaveValue("");
  await expect.poll(() => rows(view).count(), { timeout: 20_000 }).toBeGreaterThan(5);
  await expect(line(view)).toHaveText("");
});

test("the box is named Find and says what it takes", async ({ page }) => {
  const view = await list(page, `src=${RECORD}&window=40000000%2040100000`);
  await expect(box(view)).toHaveAccessibleDescription('Items side by side that hold these words, such as 0x1A 0x20. "Text" in quotes is its bytes.');
});

for (const [width, beside] of [[1440, true], [390, false], [320, false]] as const) {
  test(`at ${width}, the box is the panel's whole width, between the dropdowns and the line, and stays there whatever the bar says`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const view = await list(page, `src=${RECORD}&window=20000000%2020100000`, beside);
    await expect.poll(async () => (await rows(view).count())).toBeGreaterThan(5);
    const at = () => view.evaluate((v) => {
      const [body, bar, box, line] = [".body", ".tab-bar", ".find", ".tab-note"].map((s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect());
      return { left: box.left - body.left, right: body.right - box.right, top: box.top - body.top, under: box.top >= bar.bottom, over: box.bottom <= line.top };
    });
    const before = await at();
    expect(before).toMatchObject({ left: 0, right: 0, under: true, over: true });
    await fromMenu(view, "list", "Copy the rows");
    await expect(view.locator(".panel .tab-bar .grow")).toHaveText(/^Copied/);
    expect(await at()).toEqual(before);
  });
}
