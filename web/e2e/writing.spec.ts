// A note written on the card of the site's Open page: where it can be, what it begins as, its ends,
// which are cursors A and B, the ways out of it, and the marks that change one or take it out.
// editor.spec.ts has what goes into the sidecar's file.

import { expect, test, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { fromName, linkOf } from "./corner.ts";
import { holdable } from "./held.ts";
import { notesBeside } from "./lists.ts";
import { asks, channel, ends, form, id, kind, label, noteButton, press, put, spread, text, typeEnd, UNPLACED, wrong } from "./note.ts";
import { rowMiddle, traceMiddle } from "./rows.ts";
import { details, entry, inHead, list, openList, risen, rows, tool } from "./shelf.ts";

const PAGE = "/dist/site/open.html";
const UART = "fixtures/uart.tickwave";
const SWD = "src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml";
/** The same with no notes, so no lane for them. */
const BARE = "src=fixtures/identify-swd.tickwave";
test.skip(![UART, "dist/site/open.html"].every(existsSync), "scripts/generate.ts writes the recording with a release build of the CLI, and the site built");

/** One note, and a decoder that reads TX at 115,200 baud, as it was sent. */
const SIDECAR = `# Kept as it is.
format = "tickwave-annotations/1.1"
recording_id = "blake3:3c5eabd275573da6dcbef563a0bca6b27646466225b3f4127ee1a70193ae4c6c"

[[annotation]]
id = "first"   # by hand
start = "10 us"
end = "60 us"
label = "The first"
kind = "fault"

[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { baud = 115200 }
`;

type Item = { citation: string; kind: string; start: number; end: number; label: string };
type Marks = { a: number | null; b: number | null };
type Viewer = {
  settled(): Promise<void>;
  show(id: string): Promise<void>;
  tickAt(x: number): number;
  setWindow(start: number, end: number): void;
  window: { start: number; end: number };
  selectedItem: Item | null;
  cursors: Marks;
  selection: { start: number; end: number } | null;
  annotationsText: string | null;
};

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).settled());
const item = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).selectedItem);
const marks = (view: Locator) => view.evaluate((v) => [(v as unknown as Viewer).cursors, (v as unknown as Viewer).selection] as const);
const file = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).annotationsText);
const heading = (view: Locator) => details(view).locator(".heading:visible");
const mark = (view: Locator, name: string) => details(view).getByRole("button", { name, exact: true });

async function open(page: Page, query: string, width = 1280, height = 900): Promise<Locator> {
  await page.setViewportSize({ width, height });
  await page.route("**/fixtures/uart.annotations.toml", (route) => route.fulfill({ body: SIDECAR, contentType: "application/toml" }));
  await page.goto(`${PAGE}?${query}`);
  const view = page.locator("tickwave-view");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  return view;
}

/** The recording with a decoder, its fourth byte selected. */
async function onItem(page: Page, width?: number, height?: number): Promise<{ view: Locator; byte: Item }> {
  const view = await open(page, `src=../../${UART}&annotations=fixtures/uart.annotations.toml`, width, height);
  await openList(view, "tx");
  await inHead(view, "kinds").selectOption({ label: "bytes" });
  await rows(view).nth(3).click();
  await expect.poll(async () => (await item(view))?.kind).toBe("byte");
  await settled(view);
  return { view, byte: (await item(view))! };
}

/** What the lane at the plot's top has drawn. */
const lane = (view: Locator) =>
  view.locator(".plot").evaluate((p) => {
    const c = (p.getRootNode() as ShadowRoot).querySelector<HTMLCanvasElement>(".drawing")!;
    const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, Math.round((c.height / c.clientHeight) * 60));
    return new Uint32Array(data.buffer).reduce((h, x) => (Math.imul(h, 31) + x) | 0, 7);
  });

/** Where `tick` is across the page. */
const xOf = (view: Locator, tick: number) =>
  view.evaluate((v, t) => {
    const box = v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect();
    let [lo, hi] = [box.left, box.right];
    while (hi - lo > 0.25) {
      const mid = (lo + hi) / 2;
      if ((v as unknown as Viewer).tickAt(mid) < t) lo = mid;
      else hi = mid;
    }
    return lo;
  }, tick);

/** A time as a reading of identify-swd has it: its ticks are nanoseconds. */
const ms = (tick: number) => `${(tick / 1e6).toFixed(6)} ms`;

/** The view is read and drawn, with what a note being written brings a frame later. */
async function drawn(view: Locator): Promise<void> {
  await settled(view);
  await view.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
}

/** What a note that has no place yet leaves as it was: the cursors, the lane, and where the rows are. */
async function standing(view: Locator) {
  // The row under the pointer has a wash.
  await view.page().mouse.move(1, 1);
  await drawn(view);
  return { marks: await marks(view), lane: await lane(view), rows: [await rowMiddle(view, "SWCLK"), await rowMiddle(view, "SWDIO")] };
}

/** The recording with no notes and nothing selected, about a burst of its clock: between 377.15 and
 * 377.22 ms neither wire changes. */
async function onBurst(page: Page): Promise<Locator> {
  const view = await open(page, BARE);
  await view.evaluate((v) => (v as unknown as Viewer).setWindow(377_080_000, 377_260_000));
  await settled(view);
  return view;
}

/** On the page, over `tick` on what the row `name` draws, or without one on the first line of the notes' lane. */
async function spot(view: Locator, tick: number, name?: string): Promise<[number, number]> {
  const y = name === undefined ? 36 : await traceMiddle(view, name);
  return [Math.round(await xOf(view, tick)), (await view.locator(".plot").boundingBox())!.y + y];
}

const tickAt = (view: Locator, x: number) => view.evaluate((v, x) => Math.round((v as unknown as Viewer).tickAt(x)), x);

/** Clicks the plot at `tick`, `by` px past it, on SWCLK's row: the tick there. */
async function clickAt(page: Page, view: Locator, tick: number, by = 0): Promise<number> {
  const x = Math.round(await xOf(view, tick)) + by;
  await page.mouse.click(x, (await view.locator(".plot").boundingBox())!.y + (await traceMiddle(view, "SWCLK")));
  return view.evaluate((v, x) => Math.round((v as unknown as Viewer).tickAt(x)), x);
}

test("a page that only shows a recording has no way to write: no Note on an item, nor a mark that changes a note or takes it out", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.route("**/fixtures/uart.annotations.toml", (route) => route.fulfill({ body: SIDECAR, contentType: "application/toml" }));
  await page.goto(`/e2e/pages/view.html?open&editor&src=${UART}&annotations=fixtures/uart.annotations.toml`);
  const view = page.locator("#v");
  for (const from of ["tx", "notes"]) {
    await openList(view, from);
    await rows(view).first().click();
    await expect(details(view)).toBeVisible();
    await settled(view);
    await expect(mark(view, "Next")).toBeVisible();
    for (const name of ["Note", "Change the note", "Remove the note"]) await expect(mark(view, name)).toBeHidden();
  }
});

test("a note on an item covers it, on the wires its decoder reads, and the item stays on the card with the note among its lines", async ({ page }) => {
  const { view, byte } = await onItem(page);
  const was = await heading(view).textContent();
  await mark(view, "Note").click();
  await expect(label(view)).toBeFocused();
  await expect(channel(view, "TX")).toBeChecked();
  await expect(channel(view, "RX")).not.toBeChecked();
  expect((await marks(view))[0]).toEqual({ a: byte.start, b: byte.end });
  // The kinds the notes have already are offered.
  expect(await kind(view).evaluate((k) => [...(k as HTMLInputElement).list!.options].map((o) => o.value))).toEqual(["fault"]);
  await page.keyboard.type("The fourth byte");
  await page.keyboard.press("Enter");
  await expect(form(view)).toBeHidden();
  await expect(heading(view)).toHaveText(was!);
  expect((await item(view))?.citation).toBe(byte.citation);
  await expect(details(view).getByRole("button", { name: /The fourth byte/ })).toBeVisible();
  const added = (await file(view))!;
  expect(added.startsWith(SIDECAR.slice(0, SIDECAR.indexOf("[[decode]]")))).toBe(true);
  expect(added).toMatch(/\[\[annotation\]\]\nid = "the-fourth-byte"\nstart = "[\d.]+ µs"\nend = "[\d.]+ µs"\nchannels = \["TX"\]\nlabel = "The fourth byte"\n/);
  // A press on its line opens it.
  await details(view).getByRole("button", { name: /The fourth byte/ }).click();
  await expect(heading(view)).toHaveText("The fourth byte");
});

test("a right click on a row of a list begins a note about it, whichever is selected, and one about a program's note, which it can't change", async ({ page }) => {
  const { view, byte } = await onItem(page);
  const menu = (name: string) => view.locator('[part~="context-menu"]').getByRole("menuitem", { name });
  await rows(view).nth(6).click({ button: "right" });
  await menu("Note this…").click();
  await expect(form(view)).toBeVisible();
  await press(view, "more").click();
  const names = await press(view, "names").textContent();
  expect(names).toMatch(/^tx\/byte\//);
  expect(names).not.toBe(byte.citation);
  expect((await marks(view))[0].a).toBe(Number(names!.split("/")[2]));
  await expect(channel(view, "TX")).toBeChecked();
  await press(view, "cancel").click();
  // It gives back the item that was there.
  await expect.poll(async () => (await item(view))?.citation).toBe(byte.citation);

  const swd = await open(page, SWD);
  await openList(swd, "notes");
  const entries = swd.locator('[part~="context-menu"] [role=menuitem] .label');
  await rows(swd).filter({ hasText: "Attaching" }).click({ button: "right" });
  expect((await entries.allTextContents())[0]).toBe("Edit…");
  await page.keyboard.press("Escape");
  const program = rows(swd).filter({ hasText: "DPIDR read" });
  await program.click({ button: "right" });
  expect((await entries.allTextContents())[0]).toBe("Note this…");
  await menu("Note this…").click();
  await expect(press(swd, "names")).toHaveAttribute("aria-pressed", "true");
});

test("a note on a pair of edges covers it, on the wires of both, and left off, the pair's card is there again", async ({ page }) => {
  const { view } = await onItem(page);
  await openList(view, "pairs");
  await inHead(view, "wire 0").selectOption({ label: "TX" });
  await inHead(view, "wire 1").selectOption({ label: "RX" });
  await rows(view).first().click();
  await expect(heading(view)).toHaveText("TX to RX");
  const ends = (await details(view).locator(".cells .cell small").allTextContents()).map((t) => t.replaceAll("\u00a0", " "));
  await mark(view, "Note").click();
  await expect(label(view)).toBeFocused();
  for (const name of ["TX", "RX"]) await expect(channel(view, name)).toBeChecked();
  await press(view, "cancel").click();
  await expect(heading(view)).toHaveText("TX to RX");
  await mark(view, "Note").click();
  await expect(label(view)).toBeFocused();
  await page.keyboard.type("Its answer");
  await page.keyboard.press("Enter");
  await expect(heading(view)).toHaveText("Its answer");
  const added = /id = "its-answer"\n(.*?)\n\n/s.exec(`${(await file(view))!}\n\n`)![1];
  expect(added).toBe(`start = "${ends[0]}"\nend = "${ends[2]}"\nchannels = ["TX", "RX"]\nlabel = "Its answer"`);
});

test("a note can name the item it is about, and then takes its span and its channels; moving A lets go of it", async ({ page }) => {
  const { view, byte } = await onItem(page);
  await mark(view, "Note").click();
  await label(view).fill("Named");
  await press(view, "more").click();
  const names = press(view, "names");
  await expect(names).toHaveText(byte.citation);
  await expect(names).toHaveAttribute("aria-pressed", "false");
  await names.click();
  await expect(names).toHaveAttribute("aria-pressed", "true");
  await expect(channel(view, "RX")).toBeDisabled();
  await typeEnd(view, "A", "20 us");
  await expect(names).toHaveAttribute("aria-pressed", "false");
  await expect(channel(view, "RX")).toBeEnabled();
  // Pressed again, it is over the item again.
  await names.click();
  expect((await marks(view))[0]).toEqual({ a: byte.start, b: byte.end });
  await put(view);
  await expect.poll(() => file(view)).toContain(`[[annotation]]\nid = "named"\nref = "${byte.citation}"\nlabel = "Named"\n`);
});

test("A and B are the ends of a note being written, however they move, and the lane draws it as it is so far", async ({ page }) => {
  const view = await open(page, SWD);
  const before = await marks(view);
  await notesBeside(page);
  await settled(view);
  const plain = await lane(view);
  await noteButton(view).click();
  await spread(view);
  await expect.poll(() => lane(view)).not.toBe(plain);
  const begun = await lane(view);
  await typeEnd(view, "A", "100 ms");
  await typeEnd(view, "B", "200 ms");
  await expect(ends(view)).toHaveText(/^100\.000000\sms to 200\.000000\sms$/);
  expect(await ends(view).evaluate((e) => e.scrollWidth - e.clientWidth), "it stands whole in the form").toBe(0);
  await expect.poll(() => lane(view)).not.toBe(begun);
  // B dragged past the other end, by its line on the plot.
  const top = (await view.locator(".plot").boundingBox())!.y;
  const [axis, y] = [top + 12, top + (await rowMiddle(view, "SWCLK"))];
  const at = (tick: number) => xOf(view, tick);
  await page.mouse.move(await at(200_000_000), y);
  await page.mouse.down();
  await page.mouse.move(await at(50_000_000), y, { steps: 5 });
  await page.mouse.up();
  await expect(ends(view)).toHaveText(/^(4\d|50)\.\d{6}\sms to 100\.000000\sms$/);
  // A stretch selected puts them round it.
  await page.mouse.move(await at(300_000_000), axis);
  await page.mouse.down();
  await page.mouse.move(await at(400_000_000), axis, { steps: 5 });
  await page.mouse.up();
  await expect(ends(view)).toHaveText(/^(29|30)\d\.\d{6}\sms to (39|40)\d\.\d{6}\sms$/);
  // Untouched but for its ends, it goes with no question after them, and all is as it was.
  await label(view).press("Escape");
  await expect(ends(view)).toHaveText(UNPLACED);
  await label(view).press("Escape");
  await expect(form(view)).toBeHidden();
  expect(await marks(view)).toEqual(before);
  await page.mouse.move(1, 1);
  await expect.poll(() => lane(view)).toBe(plain);
});

test("a note begun with nothing selected and no cursor has no place: the form says to click, it can't be added, and nothing of it is drawn", async ({ page }) => {
  const view = await onBurst(page);
  const before = await standing(view);
  expect(before.marks).toEqual([{ a: null, b: null }, null]);
  await noteButton(view).click();
  await expect(label(view)).toBeFocused();
  await page.keyboard.type("A glitch");
  await expect(ends(view)).toHaveText(UNPLACED);
  await expect(press(view, "add")).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Enter");
  await press(view, "add").click({ force: true });
  expect(await standing(view)).toEqual(before);
  await expect(label(view)).toHaveValue("A glitch");
  await expect(wrong(view)).toBeEmpty();
  await expect(page.locator("#notes .pick")).toHaveCount(0);
});

test("a click on the plot places a note that has no place where it would place A without one, on an edge within reach, and nothing of the form moves", async ({ page }) => {
  const view = await onBurst(page);
  const clicks = [[377_230_600, 4], [377_180_000, 0]] as const;
  const placed: number[] = [];
  for (const [tick, by] of clicks) {
    const under = await clickAt(page, view, tick, by);
    const [{ a }] = await marks(view);
    expect(a === under, "the second is clear of any edge").toBe(by === 0);
    placed.push(a!);
    await page.keyboard.press("Escape");
  }
  await noteButton(view).click();
  await label(view).fill("A glitch");
  const parts = [ends(view), press(view, "add"), press(view, "cancel"), label(view), text(view), kind(view)];
  const boxes = async () => [(await details(view).boundingBox())!.height, ...(await Promise.all(parts.map(async (p) => ((b) => [b.x, b.y, b.height])((await p.boundingBox())!))))];
  await risen(view);
  const stood = await boxes();
  const without = await standing(view);
  for (const [i, [tick, by]] of clicks.entries()) {
    await expect(ends(view)).toHaveText(UNPLACED);
    await clickAt(page, view, tick, by);
    expect((await marks(view))[0]).toEqual({ a: placed[i], b: null });
    await expect(ends(view)).toHaveText(ms(placed[i]));
    await expect(press(view, "add")).not.toHaveAttribute("aria-disabled", "true");
    await expect.poll(() => lane(view)).not.toBe(without.lane);
    expect(await boxes()).toEqual(stood);
    if (i === 0) await page.keyboard.press("Escape");
  }
  await put(view);
  expect(await file(view)).toContain(`[[annotation]]\nid = "a-glitch"\nstart = "${ms(placed[1])}"\nlabel = "A glitch"\n`);
});

/** The recording with a note and a decoder, over its first bytes: what a press at each of `ON` selects. */
async function onBytes(page: Page, width?: number): Promise<Locator> {
  const view = await open(page, `src=../../${UART}&annotations=fixtures/uart.annotations.toml`, width, 844);
  await view.evaluate((v) => (v as unknown as Viewer).setWindow(0, 400_000));
  await settled(view);
  return view;
}
const ON = [["a decoded item", 230_000, "UART", /^0x65/], ["another note's label", 30_000, undefined, "The first"]] as const;

for (const [what, tick, row, says] of ON)
  test(`a click on ${what} places a note that has no place, selects nothing and keeps the form, and so does a double click; once placed, it asks as ever`, async ({ page }) => {
    const view = await onBytes(page);
    const click = async (clickCount: number) => {
      const [x, y] = await spot(view, tick, row);
      await page.mouse.click(x, y, { clickCount });
      return tickAt(view, x);
    };
    const hand = async () => {
      await page.mouse.move(...(await spot(view, tick, row)));
      return view.locator(".plot").evaluate((p) => (p as HTMLElement).style.cursor);
    };
    await expect.poll(hand).toBe("pointer");
    await click(1);
    await expect(heading(view)).toHaveText(says);
    await view.evaluate((v) => void ((v as unknown as Viewer).selectedItem = null));
    await noteButton(view).click();
    await label(view).fill("Unfinished");
    await expect.poll(hand).toBe("");
    const shown = await view.evaluate((v) => (v as unknown as Viewer).window);
    for (const count of [1, 2]) {
      await expect(ends(view)).toHaveText(UNPLACED);
      const at = await click(count);
      await drawn(view);
      expect((await marks(view))[0], `${count} clicks`).toEqual({ a: at, b: null });
      await expect(label(view)).toHaveValue("Unfinished");
      await expect(asks(view)).toBeHidden();
      expect(await item(view)).toBeNull();
      expect(await view.evaluate((v) => (v as unknown as Viewer).window)).toEqual(shown);
      if (count === 1) await view.locator(".plot").press("Escape");
    }
    // Past what makes a double click.
    await page.waitForTimeout(600);
    await click(1);
    await expect(asks(view)).toContainText("Drop the note you're writing?");
  });

test("a click right after Escape took a note's place gives it one again, where the last click was too", async ({ page }) => {
  const view = await onBytes(page);
  await noteButton(view).click();
  await expect(ends(view)).toHaveText(UNPLACED);
  const [x, y] = await spot(view, 230_000, "UART");
  await page.mouse.click(x, y);
  await page.keyboard.press("Escape");
  await page.mouse.click(x, y);
  await drawn(view);
  expect((await marks(view))[0]).toEqual({ a: await tickAt(view, x), b: null });
});

test("a click on a decoder's row that is shut, on its count of items, on the time axis or between the rows places a note that has no place, and a double click does no more", async ({ page }) => {
  const view = await open(page, "src=../../fixtures/decoding.record.tickwave");
  await view.getByRole("button", { name: "The rows of SWD", exact: true }).click();
  await expect(view.getByRole("button", { name: "The rows of SWD", exact: true })).toHaveAttribute("aria-expanded", "false");
  await view.locator(".plot").press("Escape");
  await noteButton(view).click();
  await label(view).fill("Unfinished");
  const whole = await view.evaluate((v) => (v as unknown as Viewer).window);
  for (const [start, end] of [[377_000_000, 377_150_000], [whole.start, whole.end]]) {
    await view.evaluate((v, [start, end]) => (v as unknown as Viewer).setWindow(start, end), [start, end]);
    await settled(view);
    const [x, y] = await spot(view, 377_120_000, "SWD");
    const top = (await view.locator(".plot").boundingBox())!.y;
    for (const at of [y, top + 12, top + 25]) {
      await expect(ends(view)).toHaveText(UNPLACED);
      await page.mouse.click(x, at, { clickCount: 2 });
      await drawn(view);
      expect((await marks(view))[0], `${at - top} px down`).toEqual({ a: await tickAt(view, x), b: null });
      expect(await view.evaluate((v) => (v as unknown as Viewer).window)).toEqual({ start, end });
      expect(await item(view)).toBeNull();
      await expect(asks(view)).toBeHidden();
      await view.locator(".plot").press("Escape");
    }
  }
});

test("a second click makes a stretch of a note placed by the first, and so does a drag, from no place too", async ({ page }) => {
  const view = await onBurst(page);
  await noteButton(view).click();
  await label(view).fill("The gap");
  await risen(view);
  const stood = await press(view, "add").boundingBox();
  const from = await clickAt(page, view, 377_170_000);
  const to = await clickAt(page, view, 377_200_000);
  expect(await press(view, "add").boundingBox()).toEqual(stood);
  await expect(ends(view)).toHaveText(`${ms(from)} to ${ms(to)}`);
  expect((await marks(view))[1]).toEqual({ start: from, end: to });
  await page.keyboard.press("Escape");
  await expect(ends(view)).toHaveText(UNPLACED);
  const axis = (await view.locator(".plot").boundingBox())!.y + 12;
  await page.mouse.move(await xOf(view, 377_160_000), axis);
  await page.mouse.down();
  await page.mouse.move(await xOf(view, 377_210_000), axis, { steps: 5 });
  // Let go of with Escape, it leaves the note where it was: nowhere.
  await page.keyboard.press("Escape");
  await expect(ends(view)).toHaveText(UNPLACED);
  await page.mouse.up();
  await page.mouse.move(await xOf(view, 377_160_000), axis);
  await page.mouse.down();
  await page.mouse.move(await xOf(view, 377_210_000), axis, { steps: 5 });
  await page.mouse.up();
  await expect(ends(view)).toHaveText(/^377\.1(59|60)\d{3}\sms to 377\.2(09|10)\d{3}\sms$/);
  await put(view);
  await expect(heading(view)).toHaveText("The gap");
});

test("a drag that gives a note its place goes by the edges of the row it is on, and the lane that comes for the note moves no row until it ends", async ({ page }) => {
  const view = await open(page, BARE);
  await view.evaluate((v) => (v as unknown as Viewer).setWindow(377_094_000, 377_104_000));
  await settled(view);
  // An edge of SWCLK, with none of SWDIO within reach.
  const edge = 377_098_557;
  const [from, to] = [await xOf(view, 377_097_200), (await xOf(view, edge)) + 3];
  const drag = async (on: string) => {
    const row = await rowMiddle(view, on);
    const y = (await view.locator(".plot").boundingBox())!.y + row;
    await page.keyboard.down("Shift");
    await page.mouse.move(from, y);
    await page.mouse.down();
    await page.mouse.move(to - 20, y, { steps: 3 });
    await drawn(view);
    expect(await rowMiddle(view, on)).toBe(row);
    await page.mouse.move(to, y);
    await page.mouse.up();
    await page.keyboard.up("Shift");
    return (await marks(view))[1]!;
  };
  expect((await drag("SWCLK")).end).toBe(edge);
  const without = await drag("SWDIO");
  expect(without.end).not.toBe(edge);
  await page.keyboard.press("Escape");
  await noteButton(view).click();
  await risen(view);
  const row = await rowMiddle(view, "SWDIO");
  expect(await drag("SWDIO")).toEqual(without);
  await expect(ends(view)).toHaveText(`${ms(without.start)} to ${ms(without.end)}`);
  await expect.poll(() => rowMiddle(view, "SWDIO"), "the lane is there").toBeGreaterThan(row);
});

test("the keys that place a cursor place a note that has no place, a decoder's items in sight or not, and none lets go of it", async ({ page }) => {
  for (const shown of [onBurst, (p: Page) => open(p, `src=../../${UART}&annotations=fixtures/uart.annotations.toml`)]) {
    const view = await shown(page);
    const plot = view.locator(".plot");
    await noteButton(view).click();
    await label(view).fill("Unfinished");
    const middle = await view.evaluate((v) => (({ start, end }) => Math.round((start + end) / 2))((v as unknown as Viewer).window));
    for (const [key, there] of [["Enter", (a: number) => a === middle], ["Shift+Enter", (a: number) => a === middle], [".", (a: number) => a > middle], [">", (a: number) => a > middle]] as const) {
      await expect(ends(view), key).toHaveText(UNPLACED);
      await plot.press(key);
      await expect.poll(async () => (await marks(view))[0].a, key).not.toBeNull();
      expect(there((await marks(view))[0].a!), key).toBe(true);
      await expect(ends(view), key).not.toHaveText(UNPLACED);
      await expect(asks(view), key).toBeHidden();
      await expect(label(view), key).toHaveValue("Unfinished");
      await plot.press("Escape");
    }
    expect(await item(view)).toBeNull();
  }
});

test("where nothing is decoded, Enter on the plot again makes a stretch of a note being written", async ({ page }) => {
  const view = await onBurst(page);
  const plot = view.locator(".plot");
  await noteButton(view).click();
  await plot.press("Enter");
  await expect(ends(view)).toHaveText(ms(377_170_000));
  await view.evaluate((v) => (v as unknown as Viewer).setWindow(377_090_000, 377_270_000));
  await settled(view);
  await plot.press("Enter");
  await expect(ends(view)).toHaveText(`${ms(377_170_000)} to ${ms(377_180_000)}`);
});

test("Escape on the plot and the cross beside the flags take a note's place and keep its words; a second Escape lets go of it, and asks first where something is written", async ({ page }) => {
  const view = await onBurst(page);
  await noteButton(view).click();
  const without = await standing(view);
  const plot = view.locator(".plot");
  for (const away of [() => plot.press("Escape"), () => tool(view, "clear").click()]) {
    await label(view).fill("Unfinished");
    await clickAt(page, view, 377_180_000);
    await clickAt(page, view, 377_200_000);
    await expect(ends(view)).toHaveText(/ to /);
    await away();
    await expect(ends(view)).toHaveText(UNPLACED);
    await expect(press(view, "add")).toHaveAttribute("aria-disabled", "true");
    await expect(asks(view)).toBeHidden();
    await expect(label(view)).toHaveValue("Unfinished");
    expect(await standing(view)).toEqual(without);
    await plot.press("Escape");
    await expect(asks(view)).toContainText("Drop the note you're writing?");
    await asks(view).getByRole("button", { name: "Keep writing" }).click();
    await expect(label(view)).toHaveValue("Unfinished");
  }
  // With nothing in it, it goes with no question.
  await label(view).fill("");
  await clickAt(page, view, 377_180_000);
  await plot.press("Escape");
  await expect(ends(view)).toHaveText(UNPLACED);
  await plot.press("Escape");
  await expect(form(view)).toBeHidden();
  expect((await standing(view)).marks).toEqual([{ a: null, b: null }, null]);
});

test("Escape in the form takes a note's place first and keeps the focus and the words; the next one leaves the note", async ({ page }) => {
  const view = await onBurst(page);
  await noteButton(view).click();
  await press(view, "more").click();
  await label(view).fill("Unfinished");
  await text(view).fill("Half a tho");
  for (const [what, at] of [["the label", label(view)], ["the text", text(view)], ["a figure", press(view, "figure rate")]] as const) {
    await clickAt(page, view, 377_180_000);
    await clickAt(page, view, 377_200_000);
    await expect(ends(view)).toHaveText(/ to /);
    await expect(press(view, "figure rate")).toBeEnabled();
    await at.focus();
    await page.keyboard.press("Escape");
    await expect(ends(view), what).toHaveText(UNPLACED);
    expect((await marks(view))[0]).toEqual({ a: null, b: null });
    await expect(asks(view)).toBeHidden();
    // A figure can't be pressed with no place.
    const kept = what === "a figure" ? label(view) : at;
    await expect(kept).toBeFocused();
    await expect(label(view)).toHaveValue("Unfinished");
    await expect(text(view)).toHaveValue("Half a tho");
    await page.keyboard.press("Escape");
    await expect(asks(view)).toContainText("Drop the note you're writing?");
    await asks(view).getByRole("button", { name: "Keep writing" }).click();
    await expect(kept).toBeFocused();
  }
});

test("the figures of a note wait for its place, and the one pressed stays pressed while it has none", async ({ page }) => {
  const view = await onBurst(page);
  await noteButton(view).click();
  await press(view, "more").click();
  const rate = press(view, "figure rate");
  for (const what of ["duration", "rate", "period"]) {
    await expect(press(view, `figure ${what}`).locator("b")).toHaveText("\u2013");
    await expect(press(view, `figure ${what}`)).toBeDisabled();
  }
  const burst = () => view.evaluate((v) => void ((v as unknown as Viewer).selection = { start: 377_094_557, end: 377_130_000 }));
  await burst();
  await expect(rate.locator("b")).toHaveText(/^[\d.]+\s[kM]Hz$/);
  const says = (await rate.locator("b").textContent())!;
  await rate.click();
  await view.locator(".plot").press("Escape");
  await expect(rate.locator("b")).toHaveText("\u2013");
  await expect(rate).toHaveAttribute("aria-pressed", "true");
  // It is something written: the note isn't let go with no question.
  await view.locator(".plot").press("Escape");
  await expect(asks(view)).toContainText("Drop the note you're writing?");
  await asks(view).getByRole("button", { name: "Keep writing" }).click();
  await burst();
  await expect(rate.locator("b")).toHaveText(says);
  await label(view).fill("The clock");
  await put(view);
  expect(await file(view)).toContain('measure = { channel = "SWCLK", what = "rate" }');
});

test("while a note waits for its place, the picture and the link are as without one", async ({ page }) => {
  const view = await onBurst(page);
  const both = async () => {
    const link = await linkOf(page);
    const [picture] = await Promise.all([page.waitForEvent("download"), fromName(page, "Save a picture")]);
    return [Buffer.from(link), readFileSync((await picture.path())!)];
  };
  const [link, picture] = await both();
  await noteButton(view).click();
  await expect(ends(view)).toHaveText(UNPLACED);
  const [now, seen] = await both();
  expect(now.equals(link), "the link").toBe(true);
  expect(seen.equals(picture), "the picture").toBe(true);
  await expect(ends(view)).toHaveText(UNPLACED);
});

test("Escape takes no place from a note that is on its way into the file", async ({ page }) => {
  const { hold, release } = await holdable(page);
  const view = await onBurst(page);
  await noteButton(view).click();
  await label(view).fill("On its way");
  const at = await clickAt(page, view, 377_180_000);
  await hold();
  await press(view, "add").click();
  await view.locator(".plot").press("Escape");
  expect((await marks(view))[0]).toEqual({ a: at, b: null });
  await release();
  await expect(form(view)).toBeHidden();
  expect(await file(view)).toContain(`start = "${ms(at)}"\nlabel = "On its way"\n`);
});

test.describe("by finger", () => {
  test.use({ hasTouch: true });
  for (const width of [390, 320]) {
    test(`at ${width} px a tap on the plot over the form places a note that has no place, and one more makes a stretch of it`, async ({ page }) => {
      const view = await open(page, BARE, width, 844);
      await fromName(page, "Write a note");
      await expect(ends(view)).toHaveText(UNPLACED);
      await risen(view);
      const stood = await press(view, "add").boundingBox();
      const tap = async (part: number) => {
        const plot = (await view.locator(".plot").boundingBox())!;
        const [x, y] = [plot.x + plot.width * part, plot.y + (await traceMiddle(view, "SWCLK"))];
        expect(y, "over the form").toBeLessThan((await details(view).boundingBox())!.y);
        await page.touchscreen.tap(x, y);
      };
      await tap(0.3);
      await expect(ends(view)).toHaveText(/^\d+\.\d{6}\sms$/);
      expect(await press(view, "add").boundingBox()).toEqual(stood);
      await label(view).fill("By a tap");
      await tap(0.6);
      await expect(ends(view)).toHaveText(/^\d+\.\d{6}\sms to \d+\.\d{6}\sms$/);
      await put(view);
      await expect(heading(view)).toHaveText("By a tap");
    });
  }
});

test.describe("by finger, over what a tap selects", () => {
  test.use({ hasTouch: true });
  for (const [what, tick, row, says] of ON)
    test(`at 390 px a tap on ${what} places a note that has no place, a double tap too, and the form stays`, async ({ page }) => {
      const view = await onBytes(page, 390);
      const tap = async (times: number) => {
        const [x, middle] = await spot(view, tick, row);
        // On a phone a decoder's items stand lower than a channel's trace.
        const y = middle + (row ? 17 : 0);
        if (await details(view).isVisible()) expect(y, "over the form").toBeLessThan((await details(view).boundingBox())!.y);
        for (let i = 0; i < times; i++) await page.touchscreen.tap(x, y);
        return tickAt(view, x);
      };
      await tap(1);
      await expect(heading(view)).toHaveText(says);
      await view.evaluate((v) => void ((v as unknown as Viewer).selectedItem = null));
      await fromName(page, "Write a note");
      await label(view).fill("Unfinished");
      await risen(view);
      for (const times of [1, 2]) {
        await expect(ends(view)).toHaveText(UNPLACED);
        const at = await tap(times);
        await drawn(view);
        expect((await marks(view))[0], `${times} taps`).toEqual({ a: at, b: null });
        expect(await item(view)).toBeNull();
        await expect(asks(view)).toBeHidden();
        await expect(label(view)).toHaveValue("Unfinished");
        if (times === 1) await tool(view, "clear").click();
      }
    });
});

test("Escape and Cancel put the cursors and the file back; Escape asks first where something was written", async ({ page }) => {
  const { view, byte } = await onItem(page);
  await view.evaluate((v) => ((v as unknown as Viewer).selection = { start: 20_000, end: 30_000 }));
  const before = [await marks(view), await file(view)];
  await mark(view, "Note").click();
  expect((await marks(view))[0]).toEqual({ a: byte.start, b: byte.end });
  await label(view).fill("Half a tho");
  await text(view).press("Escape");
  await expect(asks(view)).toContainText("Drop the note you're writing?");
  await expect(asks(view).getByRole("button", { name: "Keep writing" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(text(view)).toBeFocused();
  await expect(label(view)).toHaveValue("Half a tho");
  await page.keyboard.press("Escape");
  await asks(view).getByRole("button", { name: "Drop it" }).click();
  await expect(form(view)).toBeHidden();
  expect([await marks(view), await file(view)]).toEqual(before);
  expect((await item(view))?.citation).toBe(byte.citation);
  // Cancel says what it does: it asks nothing.
  await mark(view, "Note").click();
  await label(view).fill("Another");
  await press(view, "cancel").click();
  await expect(form(view)).toBeHidden();
  expect([await marks(view), await file(view)]).toEqual(before);
});

test("the cross beside the flags takes A and B from a note being written once its question is answered", async ({ page }) => {
  const { view, byte } = await onItem(page);
  const before = await marks(view);
  await mark(view, "Note").click();
  await label(view).fill("Unfinished");
  const clear = async () => {
    await view.evaluate((v, { start, end }) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(start - (end - start) / 4, end + (end - start) / 4), byte);
    await tool(view, "clear").click();
  };
  await clear();
  await expect(asks(view)).toContainText("Drop the note you're writing?");
  expect((await marks(view))[0]).toEqual({ a: byte.start, b: byte.end });
  await asks(view).getByRole("button", { name: "Keep writing" }).click();
  await expect(label(view)).toHaveValue("Unfinished");
  await clear();
  await asks(view).getByRole("button", { name: "Drop it" }).click();
  await expect(form(view)).toBeHidden();
  expect(await marks(view)).toEqual(before);
});

test("whatever would take the card from a note being written asks first, and does it once the note is dropped", async ({ page }) => {
  const { view, byte } = await onItem(page);
  const ways: [string, () => Promise<void>, () => Promise<void>][] = [
    ["a row of the list", () => rows(view).nth(5).click(), async () => void (await expect.poll(async () => (await item(view))!.start).toBeGreaterThan(byte.start))],
    ["a pair of edges", async () => {
      await openList(view, "pairs");
      await rows(view).first().click();
    }, () => expect(heading(view)).toHaveText(/ period$/)],
    ["the longest of them", () => list(view).getByRole("button", { name: "longest" }).click(), () => expect(heading(view)).toHaveText(/ period$/)],
    ["the page's own list", async () => {
      await notesBeside(page);
      await page.locator("#notes .pick").first().click();
    }, () => expect(heading(view)).toHaveText("The first")],
    ["Note pressed again", () => noteButton(view).click(), () => expect(form(view)).toBeHidden()],
  ];
  for (const [way, go, went] of ways) {
    await test.step(way, async () => {
      if (await form(view).isVisible()) await press(view, "cancel").click();
      await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), byte.citation);
      await expect.poll(async () => (await item(view))?.citation).toBe(byte.citation);
      await expect(mark(view, "Note")).toBeVisible();
      await mark(view, "Note").click();
      await label(view).fill("Unfinished");
      // The keys of the arrows go nowhere from it.
      await view.locator(".plot").press("n");
      await go();
      await expect(asks(view)).toContainText("Drop the note you're writing?");
      expect((await item(view))?.citation).toBe(byte.citation);
      await asks(view).getByRole("button", { name: "Keep writing" }).click();
      await expect(label(view)).toHaveValue("Unfinished");
      await go();
      await asks(view).getByRole("button", { name: "Drop it" }).click();
      await went();
    });
  }
  expect(await file(view)).toBe(SIDECAR);
});

test("the page asks before it leaves a note being written, and keeps it where the reader stays", async ({ page }) => {
  const { view } = await onItem(page);
  const asked: string[] = [];
  page.on("dialog", (d) => {
    asked.push(d.type());
    void d.dismiss();
  });
  await mark(view, "Note").click();
  await label(view).fill("Unfinished");
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  await expect.poll(() => asked).toEqual(["confirm"]);
  await expect(label(view)).toHaveValue("Unfinished");
  // One with nothing in it isn't asked about.
  await label(view).fill("");
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  await expect(page.locator("h1, #stage")).toContainText(["energy"]);
  expect(asked).toEqual(["confirm"]);
});

test("Remove asks, and takes the note out with nothing else of the file; Escape leaves it", async ({ page }) => {
  const { view, byte } = await onItem(page);
  await openList(view, "notes");
  await rows(view).first().click();
  await expect(heading(view)).toHaveText("The first");
  await mark(view, "Remove the note").click();
  await expect(asks(view)).toContainText("Remove this note?");
  await page.keyboard.press("Escape");
  await expect(asks(view)).toHaveCount(0);
  await expect(mark(view, "Remove the note")).toBeFocused();
  await mark(view, "Remove the note").click();
  await mark(view, "Remove it").click();
  await expect.poll(() => file(view)).not.toBeNull();
  // What was selected before it is on the card again.
  await expect(heading(view)).toHaveText(byte.label);
  const [head, , tail] = SIDECAR.split(/(?=\[\[)/);
  expect(await file(view)).toBe(head + tail);
});

test("a note taken out leaves the reader in the find they have gone on to", async ({ page }) => {
  const { hold, release } = await holdable(page);
  const { view, byte } = await onItem(page);
  await openList(view, "notes");
  await rows(view).first().click();
  await mark(view, "Remove the note").click();
  await hold();
  await mark(view, "Remove it").click();
  await entry(view, "find").click();
  await release();
  await expect(heading(view)).toHaveText(byte.label);
  await settled(view);
  await expect(view.locator('[part~="list-find"]')).toBeFocused();
});

test("a note with no kind is one of those that have none, which its arrows go through", async ({ page }) => {
  const view = await open(page, `src=../../${UART}&annotations=fixtures/uart.annotations.toml`);
  await notesBeside(page);
  for (const [says, from, to] of [["One", "100 us", "110 us"], ["Two", "200 us", "210 us"]] as const) {
    await noteButton(view).click();
    await spread(view);
    await typeEnd(view, "A", from);
    await typeEnd(view, "B", to);
    await label(view).fill(says);
    await put(view);
  }
  // The one there was has a kind, and isn't among them.
  const place = details(view).locator(".place");
  await expect(heading(view)).toHaveText("Two");
  await expect(place).toHaveText(/2\s*of 2$/);
  await expect(mark(view, "Next")).toBeDisabled();
  await mark(view, "Previous").click();
  await expect(heading(view)).toHaveText("One");
  await expect(place).toHaveText(/1\s*of 2$/);
  await view.locator(".plot").press("n");
  await expect(heading(view)).toHaveText("Two");
});

test("what the plot says of its keys goes with the focus, by a press elsewhere too", async ({ page }) => {
  const view = await open(page, `src=../../${UART}&annotations=fixtures/uart.annotations.toml`);
  const hint = view.locator(".hint");
  await view.locator(".plot").focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  await expect(hint).toHaveClass(/shown/);
  await expect(hint).toContainText("Home fits");
  await openList(view, "notes");
  expect(await hint.getAttribute("class")).not.toContain("shown");
});

test("the figures under More are those of the wire over the note as its ends stand, and the one pressed is on its card", async ({ page }) => {
  const view = await open(page, SWD);
  await notesBeside(page);
  await noteButton(view).click();
  await spread(view);
  await typeEnd(view, "A", "377 ms");
  await typeEnd(view, "B", "377.15 ms");
  await label(view).fill("The read");
  await press(view, "more").click();
  const rate = press(view, "figure rate");
  await expect(rate.locator("b")).toHaveText(/^[\d.]+\s[kM]Hz$/);
  await rate.click();
  await expect(rate).toHaveAttribute("aria-pressed", "true");
  const wide = await rate.locator("b").textContent();
  await typeEnd(view, "B", "377.1 ms");
  await expect(rate.locator("b")).not.toHaveText(wide!);
  await expect(rate.locator("b")).toHaveText(/^[\d.]+\s[kM]Hz$/);
  const says = await rate.locator("b").textContent();
  await put(view);
  await expect(heading(view)).toHaveText("The read");
  await expect(details(view).locator(".prose .reads b")).toContainText(says!);
  expect(await file(view)).toContain('measure = { channel = "SWCLK", what = "rate" }');
  // Opened again it says so, and with no change it leaves the file as it is.
  const written = await file(view);
  await mark(view, "Change the note").click();
  await expect(press(view, "figure rate")).toHaveAttribute("aria-pressed", "true");
  await expect(id(view)).toHaveValue("the-read");
  await put(view);
  expect(await file(view)).toBe(written);
});

test("a note with nothing in it isn't added, and says so on the card", async ({ page }) => {
  const { view } = await onItem(page);
  await mark(view, "Note").click();
  await press(view, "add").click();
  await expect(wrong(view)).toHaveText("Write what happens here first");
  await expect(label(view)).toBeFocused();
  await page.keyboard.type("x");
  await expect(wrong(view)).toBeEmpty();
});

test("a note a program wrote takes one of the reader's own beside it, which names it and shows its words where it has none", async ({ page }) => {
  const view = await open(page, SWD);
  await view.evaluate((v) => (v as unknown as Viewer).show("swd/read/377094557"));
  const says = (await heading(view).textContent())!;
  for (const name of ["Change the note", "Remove the note"]) await expect(mark(view, name)).toBeHidden();
  await mark(view, "Note").click();
  await expect(label(view)).toHaveAttribute("placeholder", says);
  await text(view).fill("Why it is here");
  await put(view);
  await expect(heading(view)).toHaveText(says);
  await expect(details(view).locator(".prose .text")).toHaveText("Why it is here");
  await expect(mark(view, "Change the note")).toBeVisible();
});

for (const width of [390, 320]) {
  test(`at ${width} px Note stands beside the arrows, and the form fills the card with nothing off the screen`, async ({ page }) => {
    const { view } = await onItem(page, width, 844);
    const box = async (l: Locator) => (await l.boundingBox())!;
    const [note, next] = [await box(mark(view, "Note")), await box(mark(view, "Next"))];
    expect(Math.abs(note.y + note.height / 2 - (next.y + next.height / 2))).toBeLessThan(4);
    expect(note.x).toBeGreaterThanOrEqual(next.x + next.width);
    expect(note.x + note.width).toBeLessThanOrEqual(width);
    expect(Math.min(note.height, note.width)).toBeGreaterThanOrEqual(36);
    await mark(view, "Note").click();
    await press(view, "more").click();
    for (const part of await form(view).locator("input:not([type=checkbox]), textarea, select, .chip, button").all()) {
      if (!(await part.isVisible())) continue;
      const b = await box(part);
      expect([b.x >= 0, b.x + b.width <= width], (await part.evaluate((e) => e.outerHTML)).slice(0, 120)).toEqual([true, true]);
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });

  test(`at ${width} px a note's marks, its place, its arrows and the way back to the list keep off each other`, async ({ page }) => {
    const view = await open(page, SWD, width, 844);
    await openList(view, "notes");
    await rows(view).nth(2).click();
    await expect(mark(view, "Change the note")).toBeVisible();
    const line = ["Back to the list", "Previous", "place", "Next", "Change the note", "Remove the note", "Shut"];
    const boxes = await Promise.all(line.map(async (name) => (await (name === "place" ? details(view).locator(".place .of") : mark(view, name)).boundingBox())!));
    boxes.slice(1).forEach((b, i) => expect(b.x, `${line[i + 1]} after ${line[i]}`).toBeGreaterThanOrEqual(boxes[i]!.x + boxes[i]!.width));
    expect(boxes.at(-1)!.x + boxes.at(-1)!.width).toBeLessThanOrEqual(width);
  });
}

test("the list of notes stands beside one being written, and shows the one it takes in its place", async ({ page }) => {
  const { view } = await onItem(page);
  await openList(view, "notes");
  await rows(view).first().click();
  await mark(view, "Change the note").click();
  await expect(list(view)).toBeVisible();
  await typeEnd(view, "A", "100 us");
  await typeEnd(view, "B", "120 us");
  await label(view).fill("Later");
  await put(view);
  await expect(rows(view)).toHaveCount(1);
  await expect(rows(view).first()).toContainText("Later");
  await expect(rows(view).first()).toContainText("100.0");
});

test("on a phone the page comes back up to the form, and to a note it lists, clear of its header", async ({ page }) => {
  const view = await open(page, SWD, 390, 844);
  // Once the shelf has risen to where it stays, and the header is back.
  const under = (part: Locator) =>
    part.evaluate((e) => {
      const header = document.querySelector("header")!;
      const { top, bottom } = header.getBoundingClientRect();
      const moving = [e.closest(".shelf")!, header].some((x) => x.getAnimations().length > 0);
      return moving || top !== 0 ? null : e.getBoundingClientRect().top - bottom;
    });
  const far = page.locator("#notes .pick").nth(14);
  const pressFar = async () => {
    await notesBeside(page);
    await far.evaluate((e) => e.scrollIntoView({ block: "start" }));
    await far.click();
  };
  for (const [go, part] of [
    [() => fromName(page, "Write a note"), details(view).locator(".who.of-form")],
    [pressFar, heading(view)],
  ] as const) {
    await go();
    await expect(part).toBeVisible();
    await expect.poll(() => under(part)).not.toBe(null);
    const by = await under(part);
    expect(by).toBeGreaterThanOrEqual(0);
    expect(by).toBeLessThan(400);
    if (await form(view).isVisible()) await press(view, "cancel").click();
  }
});
