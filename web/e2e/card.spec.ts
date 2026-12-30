// The card of what is selected, on e2e/pages/view.html: an item's parts as cells under its place on
// the plot, what its wires and the other decoders did at that moment, its arrows, Measure and pin,
// and its menu; a note's card; and the errors a reader says to expect. selected.spec.ts has how an
// item comes to be selected, shelf.spec.ts the shelf the card stands in.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";
import { hold, holdable, letGo, letGoOne, waiting } from "./held-decode.ts";
import { itemMenu } from "./menus.ts";
import { traceMiddle } from "./rows.ts";
import { count, details, entry, find, kept, list, openList, risen, rows, shelf } from "./shelf.ts";

const VIEW = "/e2e/pages/view.html";
const RECORD = "fixtures/decoding.record.tickwave";
const NAKS = "fixtures/naks.tickwave";
test.skip(![RECORD, NAKS].every(existsSync), "scripts/generate.ts writes the recordings with a release build of the CLI");

/** The capture's first read, whose parts the decode record holds. */
const TRANSFER = "wire/transfer/377095057";
const RECORD_ID = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
const READ = "window=377000000%20377150000";
const READ_LABEL = "Read DP 0x00: OK, 0x6BA02477";
/** 17 framing errors and 3 of parity: the line has no parity bit. */
const FAULTY = '[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\nsettings = { data = 8, parity = "even" }\n';
const BUS = '[[decode]]\nid = "bus"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n';

type Item = { citation: string; kind: string; start: number; end: number; label: string };
type Viewer = {
  settled(): Promise<void>;
  setWindow(start: number, end: number): void;
  tickAt(x: number): number;
  show(id: string): Promise<void>;
  recipe: string;
  window: { start: number; end: number };
  cursors: { a: number | null; b: number | null };
  decoders: unknown[];
  selectedItem: Item | null;
};

async function open(page: Page, query: string, recipe?: string): Promise<Locator> {
  await page.addInitScript(() => {
    const w = window as unknown as { copied: string[] };
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void w.copied.push(t) } });
  });
  await page.goto(`${VIEW}?open&editor&${query}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  if (recipe !== undefined) {
    await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), recipe);
    await expect.poll(() => view.evaluate((v) => (v as unknown as Viewer).decoders.length), { timeout: 20_000 }).toBe(recipe.split("[[decode]]").length - 1);
    await settled(view);
  }
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).settled());
const item = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).selectedItem);
const cursors = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).cursors);
const copied = (page: Page) => page.evaluate(() => (window as unknown as { copied: string[] }).copied);
const setWindow = (view: Locator, start: number, end: number) => view.evaluate((v, [a, b]) => (v as unknown as Viewer).setWindow(a, b), [start, end]);

/** Selects the item `citation` names, its card in place. */
async function select(view: Locator, citation: string): Promise<Item> {
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
  await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000 }).toBe(citation);
  await expect(details(view)).toBeVisible();
  await risen(view);
  await settled(view);
  return (await item(view))!;
}

const cell = (view: Locator, name: string | RegExp) => details(view).locator(".cells").getByRole("button", { name });

/** Where on the plot the drawn part `sel` stands, in ticks. */
const standsAt = (view: Locator, sel: string) =>
  view.evaluate((v, sel) => {
    const r = v.shadowRoot!.querySelector(sel)!.getBoundingClientRect();
    const at = (x: number) => (v as unknown as Viewer).tickAt(x);
    return { start: at(r.left), end: at(r.right) };
  }, sel);

/** The ends on the plot of the lines from there to the cells, in ticks, or none. */
const beam = (view: Locator) =>
  view.evaluate((v) => {
    const svg = v.shadowRoot!.querySelector(".card:not(.kept) .beam")!;
    const xs = [...(svg.querySelector("path")!.getAttribute("d") ?? "").matchAll(/[M ]([\d.]+) 0[CZ]/g)].map((m) => Number(m[1]));
    const left = svg.getBoundingClientRect().left;
    return xs.map((x) => (v as unknown as Viewer).tickAt(left + x)).sort((a, b) => a - b);
  });

/** A pixel in ticks. */
const pixel = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).tickAt(101) - (v as unknown as Viewer).tickAt(100));

/** How many pixels of the plot and of the strip over it are of `colour`. */
const inked = (view: Locator, colour: readonly [number, number, number]) =>
  view.evaluate((v, [r, g, b]) => {
    const count = (c: HTMLCanvasElement) => {
      const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
      let n = 0;
      for (let i = 0; i < data.length; i += 4) if (data[i + 3] > 200 && Math.abs(data[i] - r) + Math.abs(data[i + 1] - g) + Math.abs(data[i + 2] - b) < 30) n++;
      return n;
    };
    return [".drawing", ".strip canvas"].map((s) => count(v.shadowRoot!.querySelector<HTMLCanvasElement>(s)!));
  }, colour);

const foot = (view: Locator) => entry(view, "errors").getAttribute("aria-label");

// An item's card ----------------------------------------------------------------------------------

test("an item's parts stand as cells in their order, with their values and names; a press on one brings its stretch into view, and selects a part that is an item", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await select(view, TRANSFER);
  const cells = details(view).locator(".cells .cell");
  await expect(cells).toHaveCount(7);
  expect(await cells.evaluateAll((all) => all.map((c) => c.getAttribute("aria-label")))).toEqual(["request, 0xA5", "trn", "ack, OK", "data, 0x6BA02477", "parity, ok", "trn2", "idle"]);
  const lefts = await cells.evaluateAll((all) => all.map((c) => c.getBoundingClientRect().left));
  expect(lefts).toEqual([...lefts].sort((a, b) => a - b));
  await setWindow(view, 380_000_000, 380_020_000);
  await cell(view, "data, 0x6BA02477").click();
  const seen = () => view.evaluate((v) => (v as unknown as Viewer).window);
  await expect.poll(async () => { const w = await seen(); return w.start < 377_110_000 && w.end > 377_130_000; }).toBe(true);
  expect((await item(view))?.citation).toBe(TRANSFER);
  // A byte of a bus is an item of its own, and says what it is part of.
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/naks.tickwave"));
  await settled(view);
  await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), BUS);
  await openList(view, "bus");
  await rows(view).first().click();
  const says = details(view).locator(".heading");
  await expect(says).toHaveText("Write 0x48, 0 bytes");
  await cell(view, "address, Write 0x48, NACK").click();
  await expect(says).toHaveText("Write 0x48, NACK");
  await details(view).locator(".parent").click();
  await expect(says).toHaveText("Write 0x48, 0 bytes");
});

test("lines go from the item's ends on the plot to its cells, follow the plot, and are gone with the item out of the window", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  const it = await select(view, TRANSFER);
  for (const [start, end] of [[377_000_000, 377_200_000], [377_050_000, 377_250_000]]) {
    await setWindow(view, start, end);
    await settled(view);
    const [from, to] = await beam(view);
    const px = await pixel(view);
    expect(Math.abs(from - it.start), `${from} for ${it.start}`).toBeLessThan(2 * px);
    expect(Math.abs(to - it.end), `${to} for ${it.end}`).toBeLessThan(2 * px);
  }
  await setWindow(view, 380_000_000, 380_100_000);
  await settled(view);
  expect(await beam(view)).toEqual([]);
});

test("the pointer on a cell lights its stretch of the plot", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await select(view, TRANSFER);
  const wash = view.locator(".cell-wash");
  await expect(wash).toBeHidden();
  // One after another in the transfer, each over a stretch of its own.
  const lit: { start: number; end: number }[] = [];
  for (const name of ["request, 0xA5", "ack, OK", "data, 0x6BA02477"]) {
    await cell(view, name).hover();
    await expect(wash).toBeVisible();
    lit.push(await standsAt(view, ".cell-wash"));
  }
  const px = await pixel(view);
  const it = (await item(view))!;
  expect(Math.abs(lit[0].start - it.start)).toBeLessThan(2 * px);
  expect(lit[1].start).toBeGreaterThan(lit[0].end - px);
  expect(lit[2].start).toBeGreaterThan(lit[1].end - px);
  expect(lit[2].end).toBeLessThan(it.end);
  // 32 bits against 8.
  expect((lit[2].end - lit[2].start) / (lit[0].end - lit[0].start)).toBeCloseTo(4, 0);
  await page.mouse.move(2, 2);
  await expect(wash).toBeHidden();
});

test("the arrows of a row of cells go from one to the next", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&${READ}`);
  await select(view, TRANSFER);
  await cell(view, "request, 0xA5").focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(cell(view, "ack, OK")).toBeFocused();
  await page.keyboard.press("End");
  await expect(cell(view, "idle")).toBeFocused();
  // One stop for Tab, the cell last gone to.
  expect(await details(view).locator(".cells .cell[tabindex='0']").count()).toBe(1);
});

test("Measure puts A and B on the item's ends, and pressed again takes them away", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&${READ}`);
  const it = await select(view, TRANSFER);
  const measure = details(view).getByRole("button", { name: "Measure" });
  await expect(measure).toHaveAttribute("aria-pressed", "false");
  await measure.click();
  await expect.poll(() => cursors(view)).toEqual({ a: it.start, b: it.end });
  await expect(measure).toHaveAttribute("aria-pressed", "true");
  await measure.click();
  await expect.poll(() => cursors(view)).toEqual({ a: null, b: null });
  await expect(measure).toHaveAttribute("aria-pressed", "false");
});

test("the pin keeps the card beside the next one's, and lets it go", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await select(view, TRANSFER);
  await expect(kept(view)).toBeHidden();
  await details(view).getByRole("button", { name: "Keep it beside the next one" }).click();
  await details(view).getByRole("button", { name: "Next", exact: true }).click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(TRANSFER);
  await expect(kept(view).locator(".heading")).toHaveText(READ_LABEL);
  await expect(details(view).locator(".heading")).not.toHaveText(READ_LABEL);
  const [a, b] = await Promise.all([kept(view).boundingBox(), details(view).boundingBox()]);
  expect(Math.min(a!.x + a!.width, b!.x + b!.width) <= Math.max(a!.x, b!.x) + 1, "side by side").toBe(true);
  await kept(view).getByRole("button", { name: "Let it go" }).click();
  await expect(kept(view)).toBeHidden();
  await expect(details(view)).toBeVisible();
});

test("the arrows and its place go by the list open where the item is in it, else by its row", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/uart.tickwave", FAULTY);
  const place = details(view).locator(".place");
  await find(view, "Parity");
  await rows(view).nth(1).click();
  await expect(place).toHaveText("2 of 3");
  await details(view).getByRole("button", { name: "Next", exact: true }).click();
  await expect(place).toHaveText("3 of 3");
  await expect(rows(view).nth(2)).toHaveAttribute("aria-selected", "true");
  await expect(details(view).getByRole("button", { name: "Next", exact: true })).toBeDisabled();
  // Shut, its place is in its row, which has the 17 framing errors too.
  const last = (await item(view))!;
  await entry(view, "find").click();
  await expect(list(view)).toBeHidden();
  await expect(place).toHaveText(/^\d+ of 20$/);
  const at = parseInt((await place.textContent())!);
  // One back is the one before it in its row, whatever its kind: this one is a framing error.
  await details(view).getByRole("button", { name: "Previous", exact: true }).click();
  await expect(place).toHaveText(`${at - 1} of 20`);
  const before = (await item(view))!;
  expect([last.kind, before.kind, before.start < last.start]).toEqual(["parity", "framing", true]);
  await details(view).getByRole("button", { name: "Next", exact: true }).click();
  await expect(place).toHaveText(`${at} of 20`);
  expect((await item(view))!.citation).toBe(last.citation);
});

test("N pressed twice before the first step shows goes two items on", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=20000000%2021000000`);
  await openList(view, "wire");
  await rows(view).first().click();
  await expect.poll(async () => (await item(view))?.citation).toBeTruthy();
  await entry(view, "wire").click();
  await expect(list(view)).toBeHidden();
  const seen = [(await item(view))!.citation];
  const press = (keys: readonly string[]) =>
    view.locator(".plot").evaluate((p, keys) => {
      for (const key of keys) p.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, composed: true, cancelable: true }));
    }, keys);
  for (const _ of [1, 2]) {
    await press(["n"]);
    await expect.poll(async () => (await item(view))!.citation).not.toBe(seen.at(-1));
    seen.push((await item(view))!.citation);
  }
  await press(["p", "p"]);
  await expect.poll(async () => (await item(view))!.citation).toBe(seen[0]);
  await press(["n", "n"]);
  await expect.poll(async () => (await item(view))!.citation).toBe(seen[2]);
});

test("at the same moment: what each wire did and what the other decoders read, one of which a press selects", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  const recipe = await view.evaluate((v) => (v as unknown as Viewer).recipe);
  await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), `${recipe}\n[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "SWCLK" }\n`);
  await expect.poll(() => view.evaluate((v) => (v as unknown as Viewer).decoders.length), { timeout: 20_000 }).toBe(2);
  await settled(view);
  await select(view, TRANSFER);
  const moment = details(view).locator(".moment");
  await expect(moment.locator(".mrow .name")).toHaveText(["SWDIO", "SWCLK", "Clock"]);
  await expect(moment.locator(".mrow .words").nth(0)).toHaveText("probe, then target, then probe");
  await expect(moment.locator(".mrow .words").nth(1)).toHaveText("46 clocks");
  // Drawn: more colours than the ground has.
  await expect.poll(() => moment.locator("canvas").evaluate((c: HTMLCanvasElement) => new Set(new Uint32Array(c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data.buffer)).size)).toBeGreaterThan(3);
  await moment.locator("button.mrow").click();
  await expect.poll(async () => (await item(view))?.citation).toMatch(/^clock\//);
});

test("at the same moment: around an item that went wrong, its own wires come after what the analog channels and the other decoders have; around any other they are first", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 1000 });
  // A bus and a line that decode with errors, and beside them a capture with analog channels.
  const dir = mkdtempSync(join(tmpdir(), "tickwave-card-"));
  try {
    const both = join(dir, "both.tickwave");
    execFileSync(...tickwaveCommand("merge", `web/${NAKS}`, "web/fixtures/energy.tickwave", "-o", both), { cwd: "..", stdio: ["ignore", "ignore", "pipe"] });
    const body = readFileSync(both);
    await page.route("**/fixtures/both.tickwave", (route) => route.fulfill({ body }));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  const silent = '[[decode]]\nid = "silent"\ndecoder = "uart"\nversion = 1\ninputs = { line = "under_range" }\n';
  const view = await open(page, "src=fixtures/both.tickwave", `${BUS}\n${FAULTY}\n${silent}`);
  const order = async () => {
    const more = details(view).locator(".moment .more");
    if ((await more.isVisible()) && (await more.getAttribute("aria-expanded")) === "false") await more.click();
    return details(view).locator(".moment .mrow").evaluateAll((all) => all.map((r) => (r as HTMLElement).dataset.key));
  };
  const analog = ["analog V", "analog I", "analog P"];
  await openList(view, "tx");
  await rows(view).first().click();
  await expect(details(view).locator(".named")).not.toHaveClass(/wrong/);
  await expect.poll(order).toEqual(["wire TX", ...analog, "decoder 0", "decoder 2"]);
  await find(view, "Parity");
  await rows(view).first().click();
  await expect(details(view).locator(".named")).toHaveClass(/wrong/);
  await expect.poll(order).toEqual([...analog, "decoder 0", "wire TX", "decoder 2"]);
  // One that is expected went wrong all the same.
  await openList(view, "errors");
  await list(view).getByRole("button", { name: /^Expect these: Parity wrong/ }).click();
  await expect(details(view).locator(".named")).not.toHaveClass(/wrong/);
  expect(await order()).toEqual([...analog, "decoder 0", "wire TX", "decoder 2"]);
});

test("zoomed in on an item, its card has the whole of what came near it, past what the window decodes", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  // The console says hello from 2 ms on, and nobody answers the bus just before.
  const view = await open(page, `src=${NAKS}&window=1850000%201910000`, `${BUS}\n${FAULTY}`);
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("101 errors");
  const at = await view.evaluate((v) => (v as unknown as Viewer).window);
  await list(view).waitFor({ state: "hidden" });
  await view.locator(".plot").press("Escape");
  const y = (await view.locator(".drawing").boundingBox())!.y + (await traceMiddle(view, "I2C"));
  // On the write that ends at 1876250, the last thing on the bus here.
  const x = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector(".drawing")!.getBoundingClientRect();
    const [a, b] = [c.left + c.width * 0.4, c.left + c.width * 0.6];
    const [ta, tb] = [a, b].map((x) => (v as unknown as Viewer).tickAt(x));
    return a + ((t - ta) / (tb - ta)) * (b - a);
  }, 1_870_000);
  await page.mouse.click(x, y);
  await expect.poll(async () => (await item(view))?.citation).toBe("bus/transfer/1850000");
  const console = details(view).locator(".moment .mrow", { hasText: "UART" }).locator(".words");
  await expect(console).toContainText("hello");
  await expect(console).toContainText(/after$/);
  expect(await view.evaluate((v) => (v as unknown as Viewer).window), "the plot stays where it was").toEqual(at);
});

test("what is selected is read out by its heading once it stands, not at each step of a held arrow", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=20000000%2021000000`);
  await openList(view, "wire");
  await rows(view).first().click();
  await expect(details(view)).toBeVisible();
  const told = details(view).locator("[role=status]");
  await expect(told).toHaveText((await details(view).locator(".heading").textContent())!);
  await told.evaluate((t) => {
    const w = window as unknown as { told: string[] };
    w.told = [];
    new MutationObserver(() => w.told.push(t.textContent!)).observe(t, { childList: true, characterData: true, subtree: true });
  });
  const seen = new Set<string>();
  for (let k = 0; k < 5; k++) {
    const was = (await item(view))!.citation;
    await view.locator(".plot").dispatchEvent("keydown", { key: "n", bubbles: true, composed: true, cancelable: true, repeat: k > 0 });
    await expect.poll(async () => (await item(view))!.citation).not.toBe(was);
    seen.add((await details(view).locator(".heading").textContent())!);
  }
  expect(seen.size, "the headings gone by").toBeGreaterThan(2);
  await expect(told).toHaveText((await details(view).locator(".heading").textContent())!);
  const said = await page.evaluate(() => (window as unknown as { told: string[] }).told);
  expect(said.length, said.join("; ")).toBeLessThan(5);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a long press on the card's heading opens the item's menu, and there is no pin", async ({ page, browserName }) => {
    const view = await open(page, `src=${RECORD}&${READ}`);
    await select(view, TRANSFER);
    await expect(details(view).getByRole("button", { name: "Measure" })).toBeVisible();
    await expect(details(view).locator(".pin")).toBeHidden();
    test.skip(browserName === "firefox", "Firefox makes no touch pointer for a dispatched touch");
    const heading = details(view).locator(".heading");
    const at = (await heading.boundingBox())!;
    const touch = { pointerId: 7, pointerType: "touch", isPrimary: true, bubbles: true, composed: true, clientX: at.x + 10, clientY: at.y + 10 };
    await heading.dispatchEvent("pointerdown", touch);
    await expect(view.getByRole("menuitem", { name: "Copy the citation" })).toBeVisible();
  });
});

// Its menu ----------------------------------------------------------------------------------------

test("the item's menu opens on its box, on its row in a list and on its card, and copies it for a page only once a page can cite it", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible();
  await select(view, TRANSFER);
  const entries = view.locator('[part~="context-menu"] [role=menuitem] .label');
  const names = ["Copy its value", "Copy the citation", "Copy as text", "Copy for a page", "Zoom to it"];
  const x = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector(".drawing")!.getBoundingClientRect();
    const at = (x: number) => (v as unknown as Viewer).tickAt(c.left + x);
    return c.left + 300 + ((t - at(300)) / (at(400) - at(300))) * 100;
  }, 377_120_000);
  const y = (await view.locator(".drawing").boundingBox())!.y + (await traceMiddle(view, "SWD"));
  for (const [where, ask] of [
    ["its card", () => itemMenu(view)],
    ["its row", () => list(view).locator("[role=option][aria-selected=true]").click({ button: "right" })],
    ["its box", () => page.mouse.click(x, y, { button: "right" })],
  ] as const) {
    await ask();
    await expect(entries.first(), where).toBeVisible();
    // On its box, the row's own come after them.
    expect((await entries.allTextContents()).slice(0, names.length), where).toEqual(names);
    await view.getByRole("menuitem", { name: "Copy for a page" }).click();
  }
  const said = await copied(page);
  expect(said).toHaveLength(3);
  for (const s of said) expect(s).toMatch(/^<tickwave-ref src="[^"]*decoding\.record\.tickwave" annotation="wire\/transfer\/377095057">Read DP 0x00: OK, 0x6BA02477<\/tickwave-ref>$/);
  // A decoder the reader adds is in no sidecar yet: a page that cites it would find nothing.
  const recipe = await view.evaluate((v) => (v as unknown as Viewer).recipe);
  await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), `${recipe}\n[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "SWCLK" }\n`);
  await expect.poll(() => view.evaluate((v) => (v as unknown as Viewer).decoders.length), { timeout: 20_000 }).toBe(2);
  await settled(view);
  await select(view, "clock/clock/377095057");
  await itemMenu(view);
  await expect(view.getByRole("menuitem", { name: /^Copy for a page/ })).toHaveAttribute("aria-disabled", "true");
});

// A note's card -----------------------------------------------------------------------------------

test("a note's card says its words, what it measures and where, and the arrows go to the next note", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&${READ}`);
  await openList(view, "notes");
  const note = rows(view).filter({ hasText: "ID register" }).first();
  await note.click();
  const card = details(view);
  await expect(card.locator(".heading")).toHaveText("Reading the debug port's ID register");
  await expect(card.locator(".prose .text")).toContainText("A DP read of DPIDR.");
  await expect(card.locator(".prose .reads b")).toHaveText(/^SWCLK [\d.]+\s[kM]Hz mean of \d+ periods$/);
  await expect(card.locator(".spans > *")).toHaveText([/^377\.094557\sms$/, /^\d+\.\d+\sµs$/]);
  // Nothing a note hasn't: no cells, no pin; and no way to change it, on a page that only shows it.
  for (const none of [card.locator(".cells"), card.getByRole("button", { name: /Keep|^Note$|Change the note|Remove the note/ })]) await expect(none).toBeHidden();
  await card.getByRole("button", { name: "Measure" }).click();
  await expect.poll(() => view.evaluate((v) => (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors)).not.toEqual({ a: null, b: null });
  await card.getByRole("button", { name: "Next", exact: true }).click();
  await expect(card.locator(".heading")).not.toHaveText("Reading the debug port's ID register");
});

test("at the same moment on a note's card: the wires it names and what the decoders read over it, where it lasts no longer than 0.4 s", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 1000 });
  const view = await open(page, `src=${RECORD}`);
  const transfer = await select(view, TRANSFER);
  const recipe = await view.evaluate((v) => (v as unknown as Viewer).recipe);
  const notes = [
    ["over", transfer.start, transfer.end, ["SWDIO"]],
    ["limit", 0, 400_000_000, ["SWCLK"]],
    ["past", 0, 400_000_001, ["SWCLK"]],
  ] as const;
  const written = notes.map(([id, start, end, on]) => `[[annotation]]\nid = "${id}"\nstart = ${start}\nend = ${end}\nchannels = ${JSON.stringify(on)}\nlabel = "${id}"\n`);
  // The same recording with no notes but these.
  const sidecar = `format = "tickwave-annotations/1.1"\nrecording_id = "${RECORD_ID}"\n\n${written.join("\n")}\n${recipe}`;
  await page.route("**/fixtures/three.annotations.toml", (route) => route.fulfill({ body: sidecar, contentType: "application/toml" }));
  await open(page, "src=fixtures/identify-swd.tickwave&annotations=fixtures/three.annotations.toml");
  await openList(view, "notes");
  const moment = details(view).locator(".moment");
  const keys = () => moment.locator(".mrow").evaluateAll((all) => all.map((r) => (r as HTMLElement).dataset.key));
  await rows(view).filter({ hasText: "over" }).click();
  await expect(details(view).locator(".heading")).toHaveText("over");
  await expect.poll(keys, { timeout: 20_000 }).toEqual(["wire SWDIO", "decoder 0"]);
  const read = moment.locator('[data-key="decoder 0"]');
  await expect(read.locator(".words")).toHaveText("Read DP 0x00: OK");
  await rows(view).filter({ hasText: "limit" }).click();
  await expect(details(view).locator(".heading")).toHaveText("limit");
  await expect.poll(keys).toEqual(["wire SWCLK", "decoder 0"]);
  await rows(view).filter({ hasText: "past" }).click();
  await expect(details(view).locator(".heading")).toHaveText("past");
  await expect(moment).toBeHidden();
  await settled(view);
  await expect(moment).toBeHidden();
  // Read there, an item is a press away.
  await rows(view).filter({ hasText: "over" }).click();
  await read.click();
  await expect.poll(async () => (await item(view))?.citation).toBe(TRANSFER);
});

test("a note's card has the figures the note states, by name and as they're written, before what it is; its number is in its heading", async ({ page }) => {
  const sidecar = `format = "tickwave-annotations/1"\nrecording_id = "${RECORD_ID}"\n
[[annotation]]\nid = "rates"\nstart = 377100000\nlabel = "Write"\nkind = "rate"\nvalues = { number = "3", asked = "50 MHz", read_data = "37.50 MHz" }\n`;
  await page.route("**/fixtures/rates.annotations.toml", (route) => route.fulfill({ body: sidecar, contentType: "application/toml" }));
  const view = await open(page, "src=fixtures/identify-swd.tickwave&annotations=fixtures/rates.annotations.toml");
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("rates"));
  const card = details(view);
  await expect(card.locator(".heading")).toHaveText("3 Write");
  await expect(card.locator(".figures dl > div")).toHaveText(["asked50 MHz", "read_data37.50 MHz", "idrates", "kindrate"]);
});

test("an item's card has the notes on it with what they measure, and a press opens one", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await select(view, TRANSFER);
  const note = details(view).locator(".notes button").first();
  await expect(note).toHaveText(/^The first read: .*SWCLK [\d.]+\s[kM]Hz mean of \d+ periods$/);
  await note.click();
  await expect(details(view).locator(".heading")).toHaveText(/^The first read: /);
  await expect(details(view)).toHaveClass(/of-note/);
});

// Errors that are expected ------------------------------------------------------------------------

test("errors marked as expected on their chip are none any more, at the foot, in the list, on the plot or the strip; marked again, they are back", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const RED = [200, 0, 0] as const;
  const view = await open(page, `src=fixtures/uart.tickwave&style=${encodeURIComponent("--fault-ink: rgb(200, 0, 0); --fault-fill: rgb(200, 0, 0); --fault: rgb(200, 0, 0)")}`, FAULTY);
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("20 errors");
  await expect.poll(async () => (await inked(view, RED)).every((n) => n > 0), "the errors are marked").toBe(true);
  await openList(view, "errors");
  const chips = list(view).locator(".chip");
  await expect(chips).toHaveText(["Framing error17", "Parity wrong3"]);
  await chips.nth(0).getByRole("button", { name: "Expect these: Framing error" }).click();
  await expect.poll(() => foot(view)).toBe("3 errors, 17 more that you expect");
  // Quiet, behind the others, its mark lit.
  await expect(chips).toHaveText(["Parity wrong3", "Framing error17"]);
  await expect(chips.nth(1).locator(".expects")).toHaveAttribute("aria-pressed", "true");
  await expect(rows(view)).toHaveCount(3);
  await expect(count(view)).toHaveText("all 3");
  await chips.nth(0).locator(".expects").click();
  await expect.poll(() => foot(view)).toBe("0 errors, 20 more that you expect");
  await expect(list(view).locator(".none")).toHaveText("None but the 20 you expect.");
  await expect(rows(view)).toHaveCount(0);
  await settled(view);
  await expect.poll(() => inked(view, RED), "nothing is marked").toEqual([0, 0]);
  await expect(entry(view, "errors").locator(".ic")).not.toHaveCSS("stroke", "rgb(200, 0, 0)");
  await chips.nth(0).locator(".expects").click();
  await chips.nth(1).locator(".expects").click();
  await expect.poll(() => foot(view)).toBe("20 errors");
  await expect(count(view)).toHaveText("all 20");
  await expect.poll(async () => (await inked(view, RED)).every((n) => n > 0), "the errors are marked again").toBe(true);
});

test("on a phone, whose chips scroll, the one chosen stays in sight as it goes to another place among them", async ({ page }) => {
  await page.setViewportSize({ width: 240, height: 844 });
  const view = await open(page, "src=fixtures/uart.tickwave", FAULTY);
  await openList(view, "errors");
  const chips = list(view).locator(".chip");
  await expect(chips).toHaveText(["Framing error17", "Parity wrong3"], { timeout: 20_000 });
  const parity = chips.filter({ hasText: "Parity wrong" });
  await parity.locator(".narrows").click();
  await expect(rows(view)).toHaveCount(3);
  const inSight = () =>
    parity.evaluate((c) => {
      const [chip, box] = [c.getBoundingClientRect(), c.parentElement!.getBoundingClientRect()];
      return chip.left >= box.left - 1 && chip.right <= box.right + 1;
    });
  await expect.poll(inSight).toBe(true);
  await chips.filter({ hasText: "Framing error" }).locator(".expects").evaluate((b) => (b as HTMLElement).click());
  await expect(chips).toHaveText(["Parity wrong3", "Framing error17"]);
  await expect.poll(inSight).toBe(true);
  // The reader scrolls past it, and it stays there.
  await parity.evaluate((c) => (c.parentElement!.scrollLeft = 999));
  await settled(view);
  expect(await inSight()).toBe(false);
});

/** Every state the list's chips take from here on: what each says, and which has the focus. */
async function chipsSeen(view: Locator): Promise<() => Promise<string[]>> {
  await view.evaluate((v) => {
    const chips = v.shadowRoot!.querySelector(".list .chips")!;
    const seen = ((window as unknown as { chips: string[] }).chips = [] as string[]);
    const note = () => {
      const says = [...chips.children].map((c) => `${c.textContent}${c.contains(v.shadowRoot!.activeElement) ? "*" : ""}`).join(", ") + ((chips as HTMLElement).hidden ? " hidden" : "");
      if (seen.at(-1) !== says) seen.push(says);
    };
    new MutationObserver(note).observe(v.shadowRoot!.querySelector(".list")!, { childList: true, subtree: true, characterData: true, attributes: true });
    note();
  });
  return () => view.page().evaluate(() => (window as unknown as { chips: string[] }).chips);
}

test("the chip of errors expected no more goes to its place among the others at once and keeps the focus, and none is away while they are looked for again", async ({ page }, info) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  // A UART decoder on SWDIO finds some twenty thousand errors, which take a while to count again.
  // What the chips say until then, errors-list.test.ts has.
  const file = info.outputPath("errors.tickwave");
  execFileSync("../target/release/tickwave", ["decode", "fixtures/swd-longer.record.tickwave", "-d", "tx=uart:line=SWDIO,data=8,parity=even,baud=1000000", "--record", "-o", file], { stdio: "ignore" });
  await page.route("**/fixtures/errors.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  const view = await open(page, "src=fixtures/errors.tickwave&window=0%20100000", '[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\ninputs = { line = "SWDIO" }\nsettings = { data = 8, parity = "even", baud = 1000000 }\n');
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("10,000+ errors");
  await openList(view, "errors");
  const chips = list(view).locator(".chip");
  await chips.filter({ hasText: "Parity wrong" }).locator(".expects").click();
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("9,414 errors, 10,285 more that you expect");
  await expect(chips).toHaveText(["Framing error9,414", "Parity wrong10,285"]);
  const seen = await chipsSeen(view);
  await chips.nth(1).locator(".expects").click();
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("10,000+ errors");
  await expect(chips).not.toHaveText(["Parity wrong10,285", "Framing error9,414"]);
  expect((await seen()).map((s) => s.replace(/[\d,]+(?=\*|,|$)/g, ""))).toEqual(["Framing error, Parity wrong*", "Parity wrong*, Framing error", "Parity wrong*, Framing error"]);
});

test("a row's menu, a box's and the card's have the errors like it expected, and take that back", async ({ page, browserName }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/uart.tickwave", FAULTY);
  await openList(view, "errors");
  await rows(view).first().click();
  await expect.poll(async () => (await item(view))?.citation).toBeTruthy();
  await settled(view);
  const { start, end } = (await item(view))!;
  const box = async () => {
    const x = await view.evaluate((v, t) => {
      const c = v.shadowRoot!.querySelector(".drawing")!.getBoundingClientRect();
      const at = (x: number) => (v as unknown as Viewer).tickAt(c.left + x);
      return c.left + 300 + ((t - at(300)) / (at(400) - at(300))) * 100;
    }, (start + end) / 2);
    return page.mouse.click(x, (await view.locator(".drawing").boundingBox())!.y + (await traceMiddle(view, "UART")), { button: "right" });
  };
  const pill = details(view).locator(".expects");
  await expect(pill).toHaveCount(0);
  for (const [where, ask] of [
    ["the row's", () => rows(view).first().click({ button: "right" })],
    ["the box's", box],
    ["the card's", () => itemMenu(view)],
  ] as const) {
    await ask();
    const expects = view.getByRole("menuitem", { name: /^Expect these/ });
    await expect(expects, where).toContainText(/Framing error|Parity wrong/);
    await expects.click();
    // Its card says so, no error any more, and takes it back.
    await expect.poll(() => foot(view), where).not.toBe("20 errors");
    await expect(pill, where).toHaveText("expected");
    await expect(details(view).locator(".named"), where).not.toHaveClass(/wrong/);
    await expect(details(view).locator(".cell.wrong"), where).toHaveCount(0);
    await itemMenu(view);
    await expect(view.getByRole("menuitem", { name: /^Count these as errors again/ }), where).toBeVisible();
    await page.keyboard.press("Escape");
    await pill.click();
    await expect.poll(() => foot(view), where).toBe("20 errors");
    await expect(pill, where).toHaveCount(0);
    await expect(details(view).locator(".named"), where).toHaveClass(/wrong/);
  }
  // By the keyboard alone: the focus stays on the heading, whose mark changes.
  const heading = details(view).locator(".heading");
  await heading.focus();
  // Playwright's Firefox sends the key alone, not the event the browser makes of it.
  if (browserName === "firefox") await heading.dispatchEvent("contextmenu", { button: 0 });
  else await page.keyboard.press("ContextMenu");
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await expect(pill).toHaveText("expected");
  await expect(heading).toBeFocused();
  await pill.click();
  await expect.poll(() => foot(view)).toBe("20 errors");
  // Each row's says what went wrong there, not in another.
  for (const says of ["Framing error", "Parity wrong"]) {
    const chip = list(view).locator(".chip .narrows", { hasText: says });
    await chip.click();
    await expect(rows(view).first()).toContainText(says);
    await rows(view).first().click({ button: "right" });
    await expect(view.getByRole("menuitem", { name: /^Expect these/ })).toContainText(says);
    await page.keyboard.press("Escape");
    await chip.click();
  }
});

test("a wrong parity among a hundred expected NAKs is one press of N away", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${NAKS}&window=0%20300000`, `${BUS}\n${FAULTY}`);
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("101 errors");
  await openList(view, "errors");
  await list(view).getByRole("button", { name: "Expect these: No answer from 0x48" }).click();
  await expect.poll(() => foot(view)).toBe("1 error, 100 more that you expect");
  await view.locator(".plot").press("n");
  await expect.poll(async () => (await item(view))?.citation ?? null).toMatch(/^tx\//);
  await expect(details(view).locator(".heading")).toHaveText("Parity wrong");
  await expect(details(view).locator(".named")).toHaveClass(/wrong/);
  await expect(details(view).locator(".place")).toHaveText("1 of 1");
});

test("N goes to a row of the list as it is now, though one of the list before still stands there", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await holdable(page);
  const view = await open(page, `src=${NAKS}&window=0%20300000`, `${BUS}\n${FAULTY}`);
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("101 errors");
  await openList(view, "errors");
  await expect(rows(view).first()).toContainText("No answer");
  await hold(page, "found");
  await list(view).getByRole("button", { name: "Expect these: No answer from 0x48" }).click();
  // How many there are now, and not yet what they say.
  await expect.poll(() => waiting(page)).toBe(1);
  await letGoOne(page, "found");
  await expect(rows(view)).toHaveCount(1);
  await expect(rows(view).first()).toContainText("No answer");
  await view.locator(".plot").press("n");
  await letGo(page);
  await expect.poll(async () => (await item(view))?.citation ?? null).toMatch(/^tx\//);
});

test("what is expected stays so as a decoder is added and as its recording is opened again, and is of that recording alone", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${NAKS}`, BUS);
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("100 errors");
  await openList(view, "errors");
  await list(view).getByRole("button", { name: "Expect these: No answer from 0x48" }).click();
  await expect(list(view).locator(".none")).toHaveText("None but the 100 you expect.");
  await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), `${FAULTY}\n${BUS}`);
  await expect.poll(() => foot(view), { timeout: 20_000 }).toBe("1 error, 100 more that you expect");
  // The same bytes at another address are another recording's.
  for (const [src, says] of [["?other", "100 errors"], ["", "0 errors, 100 more that you expect"]]) {
    await view.evaluate((v, src) => v.setAttribute("src", `../../fixtures/naks.tickwave${src}`), src);
    await expect(shelf(view)).toBeHidden();
    await settled(view);
    await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), BUS);
    await expect.poll(() => foot(view), { timeout: 20_000 }).toBe(says);
  }
});
