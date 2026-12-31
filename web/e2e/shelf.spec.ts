// The foot of an open view, one line of what a recording holds, and the list each of its entries
// opens in the shelf over it, on e2e/pages/view.html. find.spec.ts has the find, selected.spec.ts
// what stands in the shelf for a selected item. decoding.record.tickwave holds a decode record of
// an SWD session; uart.tickwave and i2c.tickwave are decoded here, by the recipes below.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { answered, holdable, hold, letGo, letGoOne, waiting } from "./held-decode.ts";
import { rowNames, unfold } from "./rows.ts";
import { count, details, entry, find, inHead, list, noted, openList, place, pressAsItGrows, risen, rows, says, shelf, traces } from "./shelf.ts";

const VIEW = "/e2e/pages/view.html";
const RECORD = "fixtures/decoding.record.tickwave";
const LONGER = "fixtures/swd-longer.record.tickwave";
const PLAIN = "fixtures/identify-swd.tickwave";
test.skip(![RECORD, LONGER].every(existsSync), "scripts/generate.ts writes the recordings with a release build of the CLI");

const READ = "window=377000000%20377150000";
const READ_LABEL = "Read DP 0x00: OK, 0x6BA02477";
const uart = (id: string, line: string, settings: string) => `[[decode]]\nid = "${id}"\ndecoder = "uart"\nversion = 1\ninputs = { line = "${line}" }\nsettings = { ${settings} }\n`;
/** 17 framing errors and 3 of parity: the line has no parity bit. */
const FAULTY = uart("tx", "TX", 'data = 8, parity = "even"');
const I2C = '[[decode]]\nid = "bus"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n';
const SPI = '[[decode]]\nid = "spi"\ndecoder = "spi"\nversion = 1\ninputs = { SCK = "SCK", CS = "CS", MOSI = "IO0", MISO = "IO1" }\n';
const SWD = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
const MEM = `${SWD}
[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }

[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adi" } }\n`;

type Viewer = {
  settled(): Promise<void>;
  setWindow(start: number, end: number): void;
  window: { start: number; end: number };
  recipe: string;
  shape: unknown;
  decoders: { decoder: string }[];
  selectedItem: { citation: string; kind: string; start: number; end: number | null; label: string } | null;
};
const settled = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).settled());
const win = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).window);
const item = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).selectedItem);
const setWindow = (view: Locator, start: number, end: number) => view.evaluate((v, [a, b]) => (v as unknown as Viewer).setWindow(a, b), [start, end]);
const drawn = (view: Locator) => expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");

async function open(page: Page, query: string, recipe?: string): Promise<Locator> {
  await page.goto(`${VIEW}?open&editor&${query}`);
  const view = page.locator("#v");
  await drawn(view);
  await settled(view);
  if (recipe !== undefined) await decode(view, recipe);
  return view;
}

/** Decodes by `recipe`, to the end. */
async function decode(view: Locator, recipe: string): Promise<void> {
  await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), recipe);
  const n = recipe.split("[[decode]]").length - 1;
  await expect.poll(() => view.evaluate((v) => (v as unknown as Viewer).decoders.length), { timeout: 20_000 }).toBe(n);
  await settled(view);
}

/** The foot's entries, as assistive tech says them. */
const entries = (view: Locator) => view.locator('[part~="foot-button"]').evaluateAll((all) => all.map((b) => b.getAttribute("aria-label")!));
/** The number at the front of `text`, its thousands' commas left out. */
const number = (text: string | null) => Number(/[\d,]+/.exec(text ?? "")?.[0].replaceAll(",", ""));
/** Where the parts that must hold still are, the rows first, in the view: of an entry of the foot,
 * its name, as its button is only as wide as its count. */
const places = (view: Locator) => view.evaluate((v) => {
  const root = v.shadowRoot!;
  const top = root.querySelector(".viewer")!.getBoundingClientRect().top;
  const at = (e: Element) => { const r = e.getBoundingClientRect(); return [r.x, r.y - top, r.width, r.height].map((n) => Math.round(n * 2) / 2).join(" "); };
  return [root.querySelector(".drawing")!, ...root.querySelectorAll(".corner button, .foot button .name")].filter((e) => e.getClientRects().length > 0).map(at);
});
/** The row at place `n` of the list, from 1. */
const row = (view: Locator, n: number) => list(view).locator(`[role=option][aria-posinset="${n}"]`);
const scroll = (view: Locator) => list(view).locator('[part~="list-rows"]');
const picked = (view: Locator) => list(view).locator("[role=option][aria-selected=true]");

// The foot ----------------------------------------------------------------------------------------

test("the foot says what the recording holds: find, the errors, each decoder in the recipe's order, then the notes and the time between two wires, one that reads text without a number", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&style=${encodeURIComponent("--fault-ink: rgb(200, 0, 0)")}`);
  await expect.poll(() => entries(view)).toEqual(["find", "0 errors", "175 SWD", "696 notes", "time between two wires"]);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/uart.tickwave"));
  await settled(view);
  await expect.poll(() => entries(view)).toEqual(["find", "time between two wires"]);
  await decode(view, `${uart("second", "RX", "data = 8")}\n${FAULTY}`);
  await expect.poll(() => entries(view), { timeout: 20_000 }).toEqual(["find", "21 errors", "UART RX", "UART TX", "time between two wires"]);
  // Its mark is in the fault's colour only where there is one.
  const fault = (key: string) => entry(view, key).evaluate((b) => getComputedStyle(b.querySelector("b, svg")!).color);
  expect(await fault("errors")).toBe("rgb(200, 0, 0)");
  expect(await fault("find")).not.toBe("rgb(200, 0, 0)");
  await decode(view, uart("tx", "TX", "data = 8"));
  await expect.poll(() => entries(view), { timeout: 20_000 }).toEqual(["find", "0 errors", "UART", "time between two wires"]);
  expect(await fault("errors")).toBe(await fault("find"));
});

test("the foot stands closer, then has its names under its counts, and then scrolls, fading where there is more, an entry just opened whole in sight", async ({ page }) => {
  await page.setViewportSize({ width: 1900, height: 900 });
  const view = await open(page, "src=fixtures/uart.tickwave", Array.from({ length: 12 }, (_, i) => uart(`d${i}`, i % 2 ? "RX" : "TX", "data = 8")).join("\n"));
  await expect(entry(view, "d11")).toBeAttached();
  const foot = view.locator('[part="foot"]');
  /** How it stands in a window `width` wide: each step takes less than an entry's room. */
  const stands = async (width: number) => {
    await page.setViewportSize({ width, height: 900 });
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    await settled(view);
    return foot.evaluate((f) => ({
      hint: f.querySelector("kbd")!.getClientRects().length > 0,
      names: [...f.querySelectorAll("button")].map((b) => {
        const [count, name] = [b.querySelector("b, .ic")!, b.querySelector(".name")!].map((e) => e.getBoundingClientRect());
        return name.width === 0 ? "gone" : name.top >= count.bottom ? "under" : "beside";
      }).filter((at, i, all) => all.indexOf(at) === i).join(),
      scrolls: f.scrollWidth > f.clientWidth,
      fades: ["before", "after"].filter((c) => f.classList.contains(c)),
    }));
  };
  const seen = [];
  for (let width = 1900; width >= 700; width -= 40) seen.push(JSON.stringify(await stands(width)));
  const say = (hint: boolean, names: "beside" | "under", scrolls: boolean) => JSON.stringify({ hint, names, scrolls, fades: scrolls ? ["after"] : [] });
  expect([...new Set(seen)]).toEqual([say(true, "beside", false), say(false, "beside", false), say(false, "under", false), say(false, "under", true)]);
  // The last of them, reached by the keyboard.
  await entry(view, "pairs").press("Enter");
  await expect(entry(view, "pairs")).toHaveAttribute("aria-expanded", "true");
  const [box, line] = [(await entry(view, "pairs").boundingBox())!, (await foot.boundingBox())!];
  expect(box.x + box.width).toBeLessThanOrEqual(line.x + line.width + 0.5);
  await expect(foot).toHaveClass(/\bbefore\b/);
  await expect(foot).not.toHaveClass(/\bafter\b/);
});

test("a press on an entry opens its list, another entry's takes its place, and a second press shuts it: the rows, the corner and the foot's buttons stay where they are", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  // Low on the page, so there is room above the view for what it grows by.
  const view = await open(page, `src=${RECORD}&${READ}&style=${encodeURIComponent("margin: 400px 0")}`);
  await expect.poll(() => entries(view)).toHaveLength(5);
  await view.locator(".foot").evaluate((foot) => foot.scrollIntoView({ block: "end" }));
  const [canvas, ...controls] = await places(view);
  const pressed = await entry(view, "wire").boundingBox();
  await expect(shelf(view)).toBeHidden();
  await entry(view, "wire").click();
  await expect(entry(view, "wire")).toHaveAttribute("aria-expanded", "true");
  await expect(list(view)).toBeVisible();
  await expect(rows(view).first()).toBeVisible();
  expect((await places(view))[0], "the rows").toBe(canvas);
  // A second press finds it under the pointer, where the view had to grow, too.
  expect(await entry(view, "wire").boundingBox()).toEqual(pressed);
  await entry(view, "notes").click();
  await expect(entry(view, "wire")).toHaveAttribute("aria-expanded", "false");
  await expect(rows(view).first()).toContainText(/\S/);
  await entry(view, "notes").click();
  await expect(shelf(view)).toBeHidden();
  await expect(entry(view, "notes")).toBeFocused();
  expect(await places(view)).toEqual([canvas, ...controls]);
  expect(await entry(view, "wire").boundingBox()).toEqual(pressed);
  // Shut from its own head, what the page scrolled for it is given back as well.
  await openList(view, "wire");
  await inHead(view, "shut").click();
  await expect(shelf(view)).toBeHidden();
  expect(await entry(view, "wire").boundingBox()).toEqual(pressed);
});

test("a view at the window's top grows down for the shelf: its rows stay on screen where they are, and shutting it leaves the page where it was", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await expect.poll(() => entries(view)).toHaveLength(5);
  const canvas = () => view.locator(".drawing").boundingBox();
  const [stood, y] = [await canvas(), await page.evaluate(() => scrollY)];
  const top = async () => (await view.locator('[part~="viewer"]').boundingBox())!.y;
  const from = await top();
  await entry(view, "wire").click();
  await expect(rows(view).first()).toBeVisible();
  expect(from - (await top())).toBeGreaterThanOrEqual(0);
  expect(await top(), "the view's top is still on screen").toBeGreaterThan(-1);
  expect(stood!.y - (await canvas())!.y).toBeCloseTo(from - (await top()), 0);
  await entry(view, "wire").click();
  await expect(shelf(view)).toBeHidden();
  expect(await canvas()).toEqual(stood);
  expect(await page.evaluate(() => scrollY)).toBe(y);
});

test("a view that grows for the shelf goes up no further than the page's own header, where its strip stops", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}&style=${encodeURIComponent("margin: 100px 0 1500px; --tickwave-toolbar-top: 60px")}`);
  await expect.poll(() => entries(view)).toHaveLength(5);
  const top = async () => (await view.locator('[part~="viewer"]').boundingBox())!.y;
  expect(await top()).toBeGreaterThan(80);
  await entry(view, "wire").click();
  await expect(rows(view).first()).toBeVisible();
  expect(await top()).toBeCloseTo(60, 0);
});

test("the row of an item selected scrolls into sight over the shelf; shut, the rows stand where they stood", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  // Its rows are more than the view holds without the shelf, too.
  const view = await open(page, `src=fixtures/identify-swd.tickwave&style=${encodeURIComponent("height: 370px")}`, MEM);
  await unfold(view, "SWD");
  await settled(view);
  const box = view.locator(".stage > .scroll");
  const at = () => box.evaluate((b) => b.scrollTop);
  const hidden = () => box.evaluate((b) => b.scrollHeight - b.clientHeight);
  expect(await hidden()).toBeGreaterThan(40);
  expect(await at()).toBe(0);
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "adi/dp-read/377095057"));
  await expect(details(view)).toBeVisible();
  await expect.poll(at).toBeGreaterThan(10);
  await details(view).getByRole("button", { name: "Shut" }).click();
  await expect(shelf(view)).toBeHidden();
  await expect.poll(at).toBe(0);
});

test("only an open view has a foot, a persistence view's too: a closed one and an inset have none, and none is printed", async ({ page }) => {
  await page.goto(`${VIEW}?near&editor&src=${PLAIN}&annotations=fixtures/persistence.annotations.toml&${READ}`);
  const view = page.locator("#v");
  const foot = view.locator('[part~="foot"]');
  await expect(foot).toBeHidden();
  await page.locator("tickwave-ref").hover();
  await expect(page.locator("tickwave-inset")).toBeVisible();
  expect(await page.locator("tickwave-inset").evaluate((i) => i.shadowRoot!.querySelectorAll('[part~="foot-button"]').length)).toBe(0);
  await view.evaluate((v) => v.setAttribute("open", ""));
  await drawn(view);
  await settled(view);
  await expect(foot).toBeVisible();
  await openList(view, "find");
  await page.emulateMedia({ media: "print" });
  await expect(foot).toBeHidden();
  await expect(shelf(view)).toBeHidden();
  await page.emulateMedia({ media: "screen" });
  await expect(shelf(view)).toBeVisible();
  await view.evaluate((v) => v.setAttribute("persistence", "times"));
  await expect(shelf(view)).toBeHidden();
  await expect(foot).toBeVisible();
});

test("over a recording with nothing to decode the foot has the find and the time between two wires, and no decode loads until + Row adds a decoder", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (r) => asked.push(r.url()));
  const view = await open(page, `src=${PLAIN}`);
  expect(await entries(view)).toEqual(["find", "time between two wires"]);
  expect(asked.filter((u) => u.includes("tickwave-decode"))).toEqual([]);
  const add = view.locator('[part~="add-row"]');
  // Under the last row's name.
  const [last, at] = [await view.locator('[part~="row-name"]').last().boundingBox(), await add.boundingBox()];
  expect(at!.y).toBeGreaterThanOrEqual(last!.y + last!.height - 1);
  expect(Math.abs(at!.x - last!.x)).toBeLessThan(40);
  await add.click();
  const d = view.locator(".decoder-dialog");
  await d.locator("input.find").fill("swd");
  await d.locator("[role=option]").filter({ has: page.locator(".label", { hasText: /^SWD$/ }) }).click();
  await d.getByRole("button", { name: "Put it on", exact: true }).click();
  await expect(d).toBeHidden();
  await expect.poll(() => view.evaluate((v) => (v as unknown as Viewer).decoders.map((d) => d.decoder))).toEqual(["swd"]);
  await expect.poll(() => entries(view), { timeout: 20_000 }).toEqual(["find", "0 errors", "175 SWD", "time between two wires"]);
});

test("+ Row brings back a hidden channel, named before the decoders", async ({ page }) => {
  const toml = `${readFileSync("fixtures/identify-swd.annotations.toml", "utf8")}\n[view]\nchannels = ["SWDIO"]\n`;
  await page.route("**/fixtures/stored.annotations.toml", (route) => route.fulfill({ contentType: "text/plain", body: toml }));
  const view = await open(page, `src=${PLAIN}&annotations=fixtures/stored.annotations.toml`);
  expect(await rowNames(view)).toEqual(["SWDIO"]);
  await view.locator('[part~="add-row"]').click();
  const options = view.locator(".decoder-dialog [role=option]");
  await expect(options.first()).toContainText("SWCLK");
  await options.first().click();
  await expect(view.locator(".decoder-dialog")).toBeHidden();
  await expect.poll(() => rowNames(view)).toEqual(["SWDIO", "SWCLK"]);
});

// The list ----------------------------------------------------------------------------------------

test("a list opens at the time one is looking at, and stays there as the plot pans", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/swd-long.record.tickwave&window=40000000%2040100000");
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible();
  /** When the rows in sight start, in ms. */
  const seen = () => scroll(view).evaluate((s) => {
    const box = s.getBoundingClientRect();
    return [...s.querySelectorAll("[role=option]")].filter((r) => r.getBoundingClientRect().top >= box.top - 1 && r.getBoundingClientRect().bottom <= box.bottom + 1)
      .map((r) => parseFloat(r.getAttribute("aria-label")!)).sort((a, b) => a - b);
  });
  await expect.poll(async () => (await seen()).length).toBeGreaterThan(3);
  const at = await seen();
  // The first is the one before the window, where the first that starts in it is the next.
  expect(at[0]).toBeLessThan(40);
  expect(at[1]).toBeGreaterThanOrEqual(40);
  expect(at[1]).toBeLessThan(40.1);
  await setWindow(view, 10_000_000, 10_100_000);
  await settled(view);
  await page.waitForTimeout(300);
  expect(await seen()).toEqual(at);
});

test("This window lists the rows the window meets, says how many of how many, and follows a pan; all brings back every row", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/swd-long.record.tickwave&window=20000000%2020150000");
  await openList(view, "wire");
  await expect(count(view)).toHaveText("all 4,003");
  await inHead(view, "window").click();
  await expect.poll(() => says(view)).toMatch(/^\d+ of 4,003 in this window Show all$/);
  const shown = number(await says(view));
  await expect(rows(view).first()).toHaveAttribute("aria-setsize", String(shown));
  const first = async () => parseFloat((await row(view, 1).getAttribute("aria-label"))!);
  await expect.poll(first).toBeGreaterThan(19.9);
  await setWindow(view, 40_000_000, 40_300_000);
  await expect.poll(first).toBeGreaterThan(39.9);
  await expect.poll(async () => number(await says(view))).toBeGreaterThan(shown);
  // One that starts before the window and reaches into it is in it.
  const start = Math.round((await first()) * 1e6);
  await setWindow(view, start + 1_000, start + 2_000);
  await expect.poll(() => says(view)).toBe("1 of 4,003 in this window Show all");
  // Where the window has none, it says so, and gives the way back to all.
  await setWindow(view, 0, 1_000);
  await expect(list(view).locator(".none")).toContainText("None in this window, 4,003 in the whole recording.");
  await list(view).locator(".none button").click();
  await expect(count(view)).toHaveText("all 4,003");
  await expect(inHead(view, "all")).toHaveAttribute("aria-pressed", "true");
});

test("a decoder's kinds: its row's first, every other after, all of them last; each lists its own", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await openList(view, "wire");
  const kinds = inHead(view, "kinds");
  const options = await kinds.locator("option").allTextContents();
  expect(options[0]).toBe("transfers");
  expect(options.at(-1)).toBe("all kinds");
  await expect(count(view)).toHaveText("all 175");
  await kinds.selectOption({ label: "ack" });
  await expect(rows(view).first()).toBeVisible();
  await expect(rows(view).first().locator(".kind")).toHaveCount(0);
  const acks = number(await says(view));
  await kinds.selectOption({ label: "all kinds" });
  await expect.poll(async () => number(await says(view))).toBeGreaterThan(acks + 175);
  // Then each row says its kind.
  await expect.poll(async () => new Set(await rows(view).locator(".kind").allTextContents()).size).toBeGreaterThan(1);
});

test("the errors are in groups by their words, the largest first; one pressed lists its own, and Show all brings back the rest", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/uart.tickwave", FAULTY);
  await expect.poll(() => entries(view), { timeout: 20_000 }).toContain("20 errors");
  await openList(view, "errors");
  await expect(count(view)).toHaveText("all 20");
  const chips = list(view).locator(".chip .narrows");
  await expect(chips).toHaveText(["Framing error17", "Parity wrong3"]);
  await chips.nth(1).click();
  await expect(count(view)).toHaveText("3 of 20 Show all");
  await expect(chips.nth(1)).toHaveAttribute("aria-pressed", "true");
  await expect(rows(view)).toHaveCount(3);
  // Pressed again, it lets go.
  await chips.nth(1).click();
  await expect(count(view)).toHaveText("all 20");
  await chips.nth(1).click();
  await inHead(view, "show-all").click();
  await expect(count(view)).toHaveText("all 20");
  await expect(chips.nth(1)).toHaveAttribute("aria-pressed", "false");
});

test("a row of the errors has their mark, in the fault's colour, and a find's row its decoder's", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=fixtures/uart.tickwave&style=${encodeURIComponent("--fault-ink: rgb(200, 0, 0)")}`, FAULTY);
  const drawn = (of: Locator) => of.locator("svg.ic").first().evaluate((s) => [s.querySelector("path")!.getAttribute("d"), getComputedStyle(s).stroke]);
  await openList(view, "errors");
  await expect(rows(view).first()).toBeVisible();
  const [cross] = await drawn(entry(view, "errors"));
  expect(await drawn(rows(view).first())).toEqual([cross, "rgb(200, 0, 0)"]);
  await find(view, "parity");
  await expect(rows(view).first()).toContainText(/parity/i);
  const [found, stroke] = await drawn(rows(view).first());
  expect(found).toBe((await drawn(entry(view, "tx")))[0]);
  expect(stroke).not.toBe("rgb(200, 0, 0)");
});

test("a press on a row takes the plot there and selects it; N and P go on to the next and the one before, from anywhere but a field", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/uart.tickwave&window=0%2020000", FAULTY);
  await expect.poll(() => entries(view), { timeout: 20_000 }).toContain("20 errors");
  await openList(view, "errors");
  await expect(rows(view).first()).toBeVisible();
  await row(view, 3).click();
  await expect(row(view, 3)).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(0);
  const third = (await item(view))!;
  await expect.poll(async () => { const w = await win(view); return w.start <= third.start && third.start < w.end; }).toBe(true);
  await view.locator(".plot").focus();
  await page.keyboard.press("n");
  await expect(row(view, 4)).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await item(view))!.start).toBeGreaterThan(third.start);
  await page.keyboard.press("p");
  await page.keyboard.press("p");
  await expect(row(view, 2)).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await item(view))!.start).toBeLessThan(third.start);
  // With the list shut they step through the selected item's kind.
  const second = (await item(view))!;
  await entry(view, "errors").click();
  await expect(list(view)).toBeHidden();
  await expect(details(view)).toBeVisible();
  await view.locator(".plot").focus();
  await page.keyboard.press("n");
  await expect.poll(async () => (await item(view))!.start).toBeGreaterThan(second.start);
  expect((await item(view))!.kind).toBe(second.kind);
  const at = (await item(view))!.citation;
  await find(view, "n");
  await view.locator("input.find").press("n");
  await expect(view.locator("input.find")).toHaveValue("nn");
  expect((await item(view))!.citation).toBe(at);
});

test("Up, Down, Page, Home and End move along a list, and Enter takes the row, the plot keeping its span; with none marked it takes the first in the window", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  // It ends inside the second transfer.
  const cut = { start: 377_000_000, end: 377_250_000 };
  const view = await open(page, `src=${RECORD}&window=${cut.start}%20${cut.end}`);
  await openList(view, "wire");
  const box = scroll(view);
  await expect(rows(view).first()).toBeVisible();
  await box.focus();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(view))?.label).toBe(READ_LABEL);
  expect(await win(view)).toEqual(cut);
  const at = () => box.evaluate((b) => Number((b.getRootNode() as ShadowRoot).getElementById(b.getAttribute("aria-activedescendant") ?? "")?.getAttribute("aria-posinset")));
  await box.focus();
  await page.keyboard.press("ArrowDown");
  const second = (await at()) - 1;
  await page.keyboard.press("ArrowUp");
  expect(await at()).toBe(second);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(cut.start + 100_000);
  // The window goes as far as shows it whole.
  const [w, it] = [await win(view), (await item(view))!];
  expect(w.end - w.start).toBeCloseTo(cut.end - cut.start, 0);
  expect(it.end).toBeGreaterThan(cut.end);
  expect(it.end).toBeLessThanOrEqual(w.end);
  await box.focus();
  const page_ = Math.floor((await box.evaluate((r) => r.clientHeight)) / 27) - 1;
  await page.keyboard.press("Home");
  await expect.poll(at).toBe(1);
  await page.keyboard.press("PageDown");
  await expect.poll(at).toBe(1 + page_);
  await page.keyboard.press("PageUp");
  await expect.poll(at).toBe(1);
  await page.keyboard.press("End");
  await expect.poll(at).toBe(175);
});

test("Tab goes from the plot through the shelf to the foot, and Escape in a list gives the focus back to the plot, the shelf staying open", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}`);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible();
  await view.locator(".plot").focus();
  const stops: string[] = [];
  const active = () => view.evaluate((v) => { const a = v.shadowRoot!.activeElement as HTMLElement | null; return a ? (["pull", "rows", "add-row"].find((c) => a.classList.contains(c)) ?? (a.closest(".foot") ? "foot" : (a.dataset.key ?? a.className))) : ""; });
  for (let k = 0; k < 40 && stops.at(-1) !== "foot"; k++) {
    await page.keyboard.press("Tab");
    stops.push(await active());
  }
  const order = ["add-row", "pull", "kinds", "all", "window", "set-up", "copy", "save", "shut", "beside", "rows", "foot"];
  expect(stops.filter((s) => order.includes(s))).toEqual(order);
  await scroll(view).focus();
  await page.keyboard.press("Escape");
  await expect(view.locator(".plot")).toBeFocused();
  await expect(shelf(view)).toBeVisible();
});

/** What the page copies from here on, asked for. */
async function copies(page: Page): Promise<() => Promise<string[]>> {
  await page.addInitScript(() => {
    const copied: string[] = [];
    (window as unknown as { copied: string[] }).copied = copied;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void copied.push(t) } });
  });
  return () => page.evaluate(() => (window as unknown as { copied: string[] }).copied);
}

test("the notes are copied with their times as plain numbers of milliseconds", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const copied = await copies(page);
  const view = await open(page, `src=${PLAIN}&annotations=fixtures/identify-swd.annotations.toml`);
  await openList(view, "notes");
  await expect(rows(view).first()).toBeVisible();
  await inHead(view, "copy").click();
  await expect.poll(copied).toHaveLength(1);
  const lines = (await copied())[0].split("\n").slice(0, -1);
  expect(lines[0]).toBe("time (ms)\tkind\tlabel\ttext");
  expect(lines.slice(1).filter((l) => !/^\d+\.\d{6}\t/.test(l))).toEqual([]);
  expect(lines).toContainEqual(expect.stringMatching(/^377\.094557\t[^\t]*\tReading the debug port's ID register\tA DP read of DPIDR\. /));
});

test("Copy takes the rows listed as text, a header naming each column and then a row a line, its time a plain number of milliseconds, and says it did; Download saves the same", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const copied = await copies(page);
  const view = await open(page, `src=${RECORD}&${READ}`);
  await openList(view, "wire");
  await expect(count(view)).toHaveText("all 175");
  await inHead(view, "copy").click();
  await expect.poll(copied).toHaveLength(1);
  await expect(list(view).getByText("Copied 175 rows")).toBeVisible();
  const [text] = await copied();
  const lines = text.split("\n").slice(0, -1);
  // One kind alone goes unnamed.
  expect(lines[0]).toBe("time (ms)\tlabel\tmarked");
  expect(lines).toHaveLength(176);
  expect(lines.slice(1).filter((l) => !/^\d+\.\d+\t[^\t]+\t!?$/.test(l))).toEqual([]);
  expect(lines).toContain(`377.094557\t${READ_LABEL}\t`);
  const download = page.waitForEvent("download");
  await inHead(view, "save").click();
  const saved = await download;
  expect(saved.suggestedFilename()).toBe("wire.tsv");
  expect(readFileSync((await saved.path())!, "utf8")).toBe(text);
  await inHead(view, "kinds").selectOption({ label: "all kinds" });
  await expect.poll(async () => number(await says(view))).toBeGreaterThan(175);
  await inHead(view, "copy").click();
  await expect.poll(copied).toHaveLength(2);
  expect((await copied())[1]).toMatch(/^time \(ms\)\tkind\tlabel\tmarked\n/);
  expect((await copied())[1]).toContain(`377.094557\ttransfer\t${READ_LABEL}\t\n`);
  // The window's alone.
  await inHead(view, "window").click();
  await expect(count(view)).toContainText("in this window");
  await inHead(view, "copy").click();
  await expect.poll(copied).toHaveLength(3);
  expect((await copied())[2].split("\n").slice(1, -1)).toHaveLength(number(await says(view)));
});

test("a note's row shows it on the plot and what it says in the shelf", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/energy.tickwave");
  await openList(view, "notes");
  await expect(count(view)).toHaveText("all 5");
  const words = (await row(view, 2).locator(".words").textContent())!;
  await row(view, 2).click();
  await expect(details(view).locator(".heading")).toHaveText(words);
  await expect(row(view, 2)).toHaveAttribute("aria-selected", "true");
});

test("a small trace stands beside each row on one scale, and what the channel read there: the first analog channel's, or the one chosen", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/energy.tickwave");
  await openList(view, "notes");
  await expect(rows(view)).toHaveCount(5);
  await expect.poll(() => traces(view)).toBe(5);
  const five = (value: RegExp) => expect(rows(view).locator(".value")).toHaveText(Array(5).fill(value));
  await five(/^-?[\d.]+\sm?V$/);
  const chosen = inHead(view, "beside");
  await expect(chosen.locator("option:checked")).toHaveText("V");
  await chosen.selectOption({ label: "I" });
  await five(/^-?[\d.]+\s[mµn]?A$/);
  await chosen.selectOption({ label: "DIO0" });
  await five(/^(low|high)$/);
  await expect.poll(() => traces(view)).toBe(5);
});

test("the first row of a find stands where it stays from the moment it's there, the line over the rows with it", async ({ page }) => {
  const view = await open(page, "src=fixtures/uart.tickwave", FAULTY);
  await openList(view, "find");
  const at = await view.evaluate((v) => new Promise<number[]>((done) => {
    const tops: number[] = [];
    const row = () => v.shadowRoot!.querySelector(".shelf .row")!.getBoundingClientRect().top;
    // Before the frame after it comes.
    const comes = new MutationObserver(() => {
      if (!v.shadowRoot!.querySelector(".shelf .row")) return;
      comes.disconnect();
      tops.push(row());
      requestAnimationFrame(() => requestAnimationFrame(() => {
        tops.push(row());
        done(tops);
      }));
    });
    comes.observe(v.shadowRoot!.querySelector(".shelf")!, { subtree: true, childList: true });
    const field = v.shadowRoot!.querySelector<HTMLInputElement>('[part~="list-find"]')!;
    field.value = "parity";
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }));
  expect(at[0]).toBe(at[1]);
  // A line of its own, whether or not what is found has chips yet: a channel's name never has one.
  const line = () => list(view).evaluate((l) => l.querySelector(".figured")!.getBoundingClientRect().top - l.querySelector(".l2")!.getBoundingClientRect().bottom);
  await expect(list(view).locator(".chips .chip")).toHaveCount(1);
  const with_ = await line();
  await find(view, "TX");
  await expect(list(view).locator(".chips .chip")).toHaveCount(0);
  await expect(rows(view).first()).toContainText("TX");
  expect(await line()).toBe(with_);
});

test("decoders of one name have their first wire after it in the foot, by the name it shows under, but not one the reader named", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const names = async (view: Locator) => (await entries(view)).filter((e) => /I2C|SWD|ADIv5|Sensors/.test(e)).map((e) => e.replace(/^[\d,]+ /, ""));
  const i2c = (id: string, scl: string, sda: string, label = "") => `[[decode]]\nid = "${id}"\ndecoder = "i2c"\nversion = 1\n${label}inputs = { SCL = "${scl}", SDA = "${sda}" }\n`;
  const view = await open(page, "src=fixtures/i2c.tickwave", i2c("bus", "SCL", "SDA"));
  await expect.poll(() => names(view)).toEqual(["I2C"]);
  await decode(view, i2c("bus", "SCL", "SDA") + i2c("other", "SDA", "SCL"));
  await expect.poll(() => names(view)).toEqual(["I2C SCL", "I2C SDA"]);
  await view.evaluate((v) => void ((v as unknown as { names: Record<string, string> }).names = { SCL: "clock" }));
  await expect.poll(() => names(view)).toEqual(["I2C clock", "I2C SDA"]);
  await decode(view, i2c("bus", "SCL", "SDA") + i2c("other", "SDA", "SCL", 'label = "Sensors"\n'));
  await expect.poll(() => names(view)).toEqual(["I2C", "Sensors"]);
  // One that reads another decoder has that one's wire.
  const chain = (id: string, clk: string, dio: string) => `[[decode]]\nid = "${id}"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "${clk}", SWDIO = "${dio}" }\n[[decode]]\nid = "adi-${id}"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "${id}" } }\n`;
  const swd = await open(page, `src=${PLAIN}`, chain("a", "SWCLK", "SWDIO") + chain("b", "SWDIO", "SWCLK"));
  await expect.poll(async () => (await names(swd)).filter((n) => n.startsWith("ADIv5"))).toEqual(["ADIv5 SWCLK", "ADIv5 SWDIO"]);
});

for (const width of [1280, 1000, 390]) {
  test(`at ${width}, "as it starts" stands over the figures beside the traces, right over the rows, and keeps its room where both wires have none`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const view = await open(page, "src=fixtures/i2c.tickwave", I2C);
    const head = list(view).getByText("as it starts", { exact: true });
    /** How far its right edge is from the first figure's; and the rows' top. */
    const stands = () =>
      list(view).evaluate((l) => {
        const at = (s: string) => l.querySelector(s)!.getBoundingClientRect();
        return { off: at(".figured").right - at(".row .value").right, over: at(".figured").bottom, rows: at(".rows").top };
      });
    for (const key of ["bus", "pairs"]) {
      await openList(view, key);
      if (key === "pairs") for (const [n, label] of ["SCL", "SDA"].entries()) await inHead(view, `wire ${n}`).selectOption({ label });
      await expect.poll(() => traces(view)).toBeGreaterThan(0);
      await inHead(view, "beside").selectOption({ label: "SDA" });
      await expect(head).toBeVisible();
      await expect(rows(view).first().locator(".value")).toHaveText(/^(low|high)$/);
      const at = await stands();
      expect(Math.abs(at.off)).toBeLessThanOrEqual(1);
      expect(at.rows - at.over).toBeLessThanOrEqual(10);
      expect(at.over).toBeLessThanOrEqual(at.rows + 1);
      if (key === "bus") continue;
      await inHead(view, "beside").selectOption({ label: "both wires" });
      await expect(head).toBeHidden();
      expect((await stands()).rows).toBe(at.rows);
    }
  });
}

test("with no analog channel the small trace is of a wire the decoder reads, but not of its clock", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/i2c.tickwave", I2C);
  await openList(view, "bus");
  await expect.poll(() => traces(view)).toBeGreaterThan(0);
  await expect(inHead(view, "beside").locator("option:checked")).toHaveText("SDA");
});

test("the rows on screen alone are drawn and read, however long the list", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/swd-long.record.tickwave");
  await openList(view, "wire");
  await expect(rows(view).first()).toHaveAttribute("aria-setsize", "4003");
  const fits = Math.ceil((await scroll(view).evaluate((s) => s.clientHeight)) / 27) + 1;
  expect(await rows(view).count()).toBeLessThanOrEqual(fits);
  await scroll(view).evaluate((s) => (s.scrollTop = s.scrollHeight / 2));
  await expect(row(view, 2002)).toBeVisible();
  expect(await rows(view).count()).toBeLessThanOrEqual(fits + 1);
  await expect.poll(async () => (await traces(view)) === (await rows(view).count())).toBe(true);
});

test("the open list's rows are marked along the strip's top, and the marks go as it shuts", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/i2c.tickwave", I2C);
  const strip = () => view.evaluate((v) => {
    const c = [...v.shadowRoot!.querySelectorAll<HTMLCanvasElement>("canvas")].find((c) => c.closest(".strip"))!;
    const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, Math.round(7 * devicePixelRatio));
    return Array.from(new Uint32Array(data.buffer)).join();
  });
  await expect(entry(view, "bus")).toBeVisible({ timeout: 20_000 });
  await settled(view);
  await page.waitForTimeout(300);
  const bare = await strip();
  await openList(view, "bus");
  await expect.poll(strip).not.toBe(bare);
  await entry(view, "bus").click();
  await expect.poll(strip).toBe(bare);
});

/** What the rows in sight say: the time, whether it waits, and its place. */
const shown = (view: Locator) => rows(view).evaluateAll((all) => all.map((e) => {
  const { top } = e.getBoundingClientRect();
  return { top, time: e.querySelector(".time")!.textContent!, waits: e.classList.contains("waits"), at: Number(e.ariaPosInSet) };
}).sort((a, b) => a.top - b.top));
/** All of a recording's transfers, in the file the page downloads. */
async function saved(page: Page, view: Locator): Promise<string[]> {
  const download = page.waitForEvent("download");
  await inHead(view, "save").click();
  return readFileSync(await (await download).path(), "utf8").trimEnd().split("\n").slice(1);
}
const ms = (time: string) => (parseFloat(time) * (time.endsWith("µs") ? 1e-3 : 1)).toFixed(6);

test("a list of any length has all its rows, those around the ones in sight decoded: the bar, the wheel and the keys come to each at its place", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${LONGER}`);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  await expect.poll(() => says(view)).toBe("all 32,003");
  const all = await saved(page, view);
  expect(all).toHaveLength(32_003);
  // Each row in sight is the one the file has in its place.
  const right = (from: number, to: number) => expect.poll(async () => {
    const now = await shown(view);
    const there = now.length > 3 && now[0].at >= from && now[0].at <= to;
    return there && now.every((r) => !r.waits && ms(r.time) === all[r.at - 1].split("\t")[0]) ? "right" : now;
  }).toBe("right");
  await right(1, 1);
  await scroll(view).evaluate((s) => (s.scrollTop = s.scrollHeight / 2));
  await right(16_002, 16_002);
  await scroll(view).hover();
  for (let i = 0; i < 10; i++) await page.mouse.wheel(0, 540);
  await right(16_100, 16_202);
  await scroll(view).focus();
  await page.keyboard.press("End");
  await expect(row(view, 32_003)).toHaveClass(/active/);
  await right(31_990, 32_003);
  await page.keyboard.press("Home");
  await expect(row(view, 1)).toHaveClass(/active/);
  await right(1, 1);
  // A kind that is counted with others: only its last part says which row is the last.
  await inHead(view, "kinds").selectOption({ label: "request" });
  await expect.poll(async () => (await rows(view).first().locator(".words").textContent())).toBe("Request");
  await scroll(view).focus();
  await page.keyboard.press("End");
  const last = rows(view).filter({ hasText: "384.026830 ms" });
  await expect(last).toHaveClass(/active/);
  await page.keyboard.press("ArrowDown");
  await expect(last).toHaveClass(/active/);
});

test("rows of a long list that aren't decoded yet say about when they are, and give way with nothing moving", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${LONGER}`);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  let give = () => {};
  const held = new Promise<void>((r) => (give = r));
  await page.route("**/swd-longer*", async (r) => (await held, r.continue()));
  await scroll(view).evaluate((s) => (s.scrollTop = s.scrollHeight * 0.7));
  await expect(rows(view).first()).toHaveClass(/waits/);
  const before = await shown(view);
  expect(before.every((r) => r.waits)).toBe(true);
  // One can't be picked.
  await rows(view).nth(2).click();
  expect(await item(view)).toBeNull();
  give();
  await expect(rows(view).first()).not.toHaveClass(/waits/);
  const after = await shown(view);
  expect(after.map((r) => [r.top, r.at])).toEqual(before.map((r) => [r.top, r.at]));
  // About when: within the recording's 384 ms over 2048.
  after.forEach((r, i) => expect(Math.abs(parseFloat(r.time) - parseFloat(before[i].time))).toBeLessThan(0.2));
});

test("N and P go on from what is selected over the end of the rows there are, wherever a long list is scrolled", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${LONGER}`);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  const stands = () => place(view).evaluate((e) => (e as HTMLElement).innerText.replace(/\s+/g, " ").trim());
  await rows(view).nth(1).click();
  await expect.poll(stands).toBe("2 of 32,003");
  await scroll(view).evaluate((s) => (s.scrollTop = s.scrollHeight * 0.9));
  await expect.poll(async () => (await shown(view))[0]?.at ?? 0).toBeGreaterThan(28_000);
  await expect.poll(async () => (await shown(view)).some((r) => r.waits)).toBe(false);
  expect(await stands(), "in its place, far from the rows there are").toBe("2 of 32,003");
  await page.keyboard.press("n");
  await expect.poll(stands).toBe("3 of 32,003");
  await expect(row(view, 3)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("p");
  await expect.poll(stands).toBe("2 of 32,003");
  // Pressed at the end of the rows there are, while the next take long to come: none is lost.
  let give = () => {};
  const held = new Promise<void>((r) => (give = r));
  await page.route("**/swd-longer*", async (r) => (await held, r.continue()));
  await scroll(view).evaluate((s) => (s.scrollTop = 2046 * 27));
  await row(view, 2048).click();
  await expect(row(view, 2048)).toHaveAttribute("aria-selected", "true");
  for (let i = 0; i < 20; i++) await page.keyboard.press("n");
  give();
  await expect.poll(stands).toBe("2,068 of 32,003");
});

/** What the list's head says of the row selected, as "2 of 32,003". */
const stands = (view: Locator) => place(view).evaluate((e) => (e as HTMLElement).innerText.replace(/\s+/g, " ").trim());

test("N pressed while the list looks for the row of the item before goes on from the row N came to", async ({ page }) => {
  await holdable(page);
  const view = await open(page, `src=${RECORD}&${READ}`);
  await openList(view, "wire");
  await rows(view).nth(1).click();
  await expect.poll(() => stands(view)).toMatch(/^2 of /);
  await answered(page);
  const [select, find] = ["select of an item", "list of an item"];
  await hold(page, select, find);
  await page.keyboard.press("n");
  // The item before can still be read again for what was decoded since, so there may be more than one.
  const found = async () => {
    if ((await waiting(page, select)) > 0) await letGoOne(page, select);
    return await waiting(page, find);
  };
  await expect.poll(found).toBeGreaterThan(0);
  // Whatever it asks until the fourth is selected finds the third, and the answers come once N is at
  // the fourth.
  await page.keyboard.press("n");
  await expect.poll(() => stands(view)).toMatch(/^4 of /);
  while ((await waiting(page, find)) > 0) await letGoOne(page, find);
  expect(await stands(view)).toMatch(/^4 of /);
  await page.keyboard.press("n");
  await letGo(page);
  await answered(page);
  expect(await stands(view)).toMatch(/^5 of /);
});

test("a note's row pressed again, then let go of, is selected no more", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&${READ}`);
  await openList(view, "notes");
  const at = Number(await rows(view).nth(3).getAttribute("aria-posinset"));
  for (let i = 0; i < 2; i++) {
    await row(view, at).click();
    await expect(row(view, at)).toHaveAttribute("aria-selected", "true");
    await expect(details(view)).toBeVisible();
  }
  await details(view).getByRole("button", { name: "Shut", exact: true }).click();
  await expect(details(view)).toBeHidden();
  await expect(picked(view)).toHaveCount(0);
});

test("N pressed as the list reads its rows afresh, as further ones come, isn't lost", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await holdable(page);
  const view = await open(page, `src=${LONGER}`);
  await hold(page, "listOn");
  await openList(view, "wire");
  await expect.poll(() => waiting(page, "listOn")).toBe(1);
  await letGoOne(page, "listOn");
  // The rows near the first are there, and it asks for more of them.
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  await scroll(view).evaluate((s) => (s.scrollTop = 1900 * 27));
  await row(view, 1905).click();
  await expect.poll(() => stands(view)).toBe("1,905 of 32,003");
  await expect.poll(() => waiting(page, "listOn")).toBeGreaterThan(0);
  // N gets as far as there are words for the rows, and waits for the next one's.
  await hold(page, "listOn", "list", "spans");
  for (let i = 0; i < 150; i++) await page.keyboard.press("n");
  await expect.poll(() => waiting(page, "list")).toBeGreaterThan(0);
  expect(await stands(view)).not.toBe("2,055 of 32,003");
  // The listing N asked of is over once the worker has those.
  while ((await waiting(page, "listOn")) > 0) await letGoOne(page, "listOn");
  await expect.poll(() => waiting(page, "spans")).toBe(1);
  await letGo(page);
  await expect.poll(() => stands(view)).toBe("2,055 of 32,003");
});

test("a window of a long list has its rows alone, and all of them come back at the same time", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${LONGER}&window=100000000%20102000000`);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  // It opens at the window's start, the row before it over it.
  expect(parseFloat((await shown(view))[1].time)).toBeGreaterThanOrEqual(100);
  await inHead(view, "window").click();
  await expect.poll(() => says(view)).toMatch(/^\d+ of 32,003 in this window Show all$/);
  // From a kind with few rows, which needs no part.
  await inHead(view, "all").click();
  await inHead(view, "kinds").selectOption({ label: "wait" });
  await expect(rows(view)).toHaveCount(0);
  await inHead(view, "window").click();
  await inHead(view, "kinds").selectOption({ label: "transfers" });
  await expect(rows(view).first()).toBeVisible();
  await expect.poll(() => says(view)).toMatch(/^\d+ of 32,003 in this window Show all$/);
  const some = await saved(page, view);
  expect(some.length).toBeLessThan(200);
  expect(some.length).toBe(Number((await says(view)).split(" ")[0]));
  const { time } = (await shown(view))[1];
  await inHead(view, "all").click();
  await expect.poll(() => says(view)).toBe("all 32,003");
  await expect.poll(async () => (await shown(view)).slice(0, 3).map((r) => r.time)).toContain(time);
});

// Text --------------------------------------------------------------------------------------------

test("a decoder that reads text lists its lines; As text shows them as text, and Download saves it", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/uart.tickwave", uart("tx", "TX", "data = 8"));
  await openList(view, "tx");
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  await expect(inHead(view, "kinds").locator("option:checked")).toHaveText("lines");
  const words = await rows(view).locator(".words").allTextContents();
  await expect(rows(view).locator("canvas").first()).toBeVisible();
  await inHead(view, "as-text").click();
  await expect(inHead(view, "as-text")).toHaveAttribute("aria-pressed", "true");
  await expect(rows(view).locator("canvas")).toHaveCount(0);
  await expect(rows(view).locator(".char").first()).toBeVisible();
  expect((await rows(view).locator(".words").allTextContents())[0].trimEnd()).toBe(words[0].trimEnd());
  // A character is a press on its byte.
  await rows(view).first().locator(".char").nth(1).click();
  await expect.poll(async () => (await item(view))?.kind).toBe("byte");
  await expect(list(view).locator(".char.picked")).toHaveCount(1);
  const download = page.waitForEvent("download");
  await inHead(view, "save").click();
  expect((await download).suggestedFilename()).toBe("tx.txt");
  await inHead(view, "as-text").click();
  await expect(rows(view).locator("canvas").first()).toBeVisible();
});

test("a byte in doubt is marked in the text", async ({ page }) => {
  const view = await open(page, "src=fixtures/uart.tickwave", uart("rx", "RX", "data = 8"));
  await openList(view, "rx");
  await inHead(view, "as-text").click();
  await expect(rows(view).locator(".char.doubted").first()).toBeVisible({ timeout: 20_000 });
  expect(await rows(view).locator(".char:not(.doubted)").count()).toBeGreaterThan(0);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("text wraps a long line onto the rows under it, which carry no time, and no row runs past the list's edge", async ({ page }) => {
    const view = await open(page, `src=${RECORD}`, MEM);
    await openList(view, "mem");
    await inHead(view, "as-text").click();
    await expect(rows(view).locator(".char").first()).toBeVisible({ timeout: 20_000 });
    const laid = await scroll(view).evaluate((box) => {
      const edge = box.getBoundingClientRect().right;
      return [...box.querySelectorAll("[role=option]")].map((r) => {
        const words = r.querySelector<HTMLElement>(".words")!;
        return { time: r.querySelector(".time")!.textContent, over: words.getBoundingClientRect().left + words.scrollWidth - edge };
      });
    });
    expect(laid.filter((r) => r.over > 1), JSON.stringify(laid.slice(0, 3))).toEqual([]);
    expect(laid.some((r) => r.time === ""), "a line wraps onto a row of its own").toBe(true);
  });

  test("one sheet at a time: what is selected takes the list's place, and gives it back; the rows stand where they stood once it shuts", async ({ page }) => {
    const view = await open(page, `src=${RECORD}&${READ}`);
    const top = (await places(view))[0];
    await openList(view, "wire");
    await expect(rows(view).first()).toBeVisible();
    await rows(view).nth(1).click();
    await expect(details(view)).toBeVisible();
    await expect(list(view)).toBeHidden();
    const heading = await details(view).locator(".heading").textContent();
    await details(view).getByRole("button", { name: "Back to the list" }).click();
    await expect(list(view)).toBeVisible();
    await expect(details(view)).toBeHidden();
    await expect(picked(view)).toContainText(heading!);
    await inHead(view, "shut").click();
    await expect(details(view)).toBeVisible();
    await details(view).getByRole("button", { name: "Shut" }).click();
    await expect(shelf(view)).toBeHidden();
    expect((await places(view))[0]).toBe(top);
  });

  test("on a small one the first row stays in sight under the axis and the notes, over an open list", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 700 });
    const view = await open(page, `src=fixtures/spi.tickwave&style=${encodeURIComponent("height: 560px")}`, SPI);
    await openList(view, "spi");
    await expect(rows(view).first()).toBeVisible();
    const [shelfTop, named] = await view.evaluate((v) => [".shelf", ".row-name"].map((s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect()).map((r, i) => (i ? r.bottom : r.top)));
    expect(shelfTop - named, "the shelf's top under the first row's name").toBeGreaterThan(46);
  });

  test("a list opened as its decode starts keeps its head and its height while the count grows, and once it is done", async ({ page }) => {
    test.slow();
    const view = await open(page, `src=fixtures/swd-long.tickwave&window=0%20100000&tag=shelf-${test.info().testId}-${Date.now()}&after=0&stall=60`);
    const seen = await view.evaluate(async (v, recipe) => {
      const root = v.shadowRoot!;
      const at = (s: string) => root.querySelector<HTMLElement>(s);
      const frame = () => new Promise(requestAnimationFrame);
      const until = performance.now() + 60_000;
      (v as unknown as Viewer).recipe = recipe;
      while (!at('.foot button[data-key="decoder wire"]') && performance.now() < until) await frame();
      at('.foot button[data-key="decoder wire"]')!.click();
      await frame();
      const heights = new Set<string>();
      let growing = 0;
      for (let last = ""; performance.now() < until; await frame()) {
        heights.add(`${at(".list .l2")!.offsetHeight} of ${at(".shelf")!.offsetHeight}`);
        const says = at(".list .count")!.textContent!;
        if (/so far/.test(says) && says !== last) growing++;
        else if (/^all/.test(says)) break;
        last = says;
      }
      return { heights: [...heights], growing, ends: at(".list .count")!.textContent };
    }, SWD);
    expect(seen.growing, "counts seen on the way").toBeGreaterThan(5);
    expect(seen.ends).toMatch(/^all [\d,]+$/);
    expect(seen.heights).toHaveLength(1);
  });
});

// How it keeps up -----------------------------------------------------------------------------------

test("the column of times is as wide as the recording's length reads, so a 641 µs recording's times fill it", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/jtag-dap.record.tickwave", readFileSync("fixtures/jtag-dap.recipe.toml", "utf8"));
  await openList(view, await view.locator('[part~="foot-button"]').nth(2).evaluate((b) => (b as HTMLElement).dataset.key!.replace("decoder ", "")));
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  const [column, widest] = await scroll(view).evaluate((box) => {
    const range = document.createRange();
    const widths = [...box.querySelectorAll("[role=option] .time")].map((t) => {
      range.selectNodeContents(t);
      return range.getBoundingClientRect().width;
    });
    return [parseFloat(box.closest<HTMLElement>(".list")!.style.getPropertyValue("--time-width")), Math.max(...widths)];
  });
  // Times in µs to the nanosecond, as the length's "641.200 µs" reads, not "000.000000 ms".
  expect(column - widest, `${column} for ${widest}`).toBeGreaterThanOrEqual(0);
  expect(column - widest, `${column} for ${widest}`).toBeLessThan(10);
});

test("a list answered while its view is hidden shows its rows once it shows again", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, "src=fixtures/swd-long.record.tickwave&window=20000000%2020150000");
  await openList(view, "wire");
  await inHead(view, "window").click();
  await expect(count(view)).toContainText("in this window");
  await expect.poll(() => rows(view).count()).toBeGreaterThan(5);
  const shown = await rows(view).count();
  const before = await count(view).textContent();
  await view.evaluate((v) => {
    document.body.style.display = "none";
    (v as unknown as Viewer).setWindow(30_000_000, 30_300_000);
  });
  await expect.poll(() => count(view).textContent()).not.toBe(before);
  await page.waitForTimeout(500);
  await page.evaluate(() => void (document.body.style.display = ""));
  await expect(rows(view)).toHaveCount(shown);
  await expect.poll(async () => parseFloat((await rows(view).first().getAttribute("aria-label"))!)).toBeGreaterThan(29.9);
});

for (const [what, start] of [
  ["the list of decoders opened and put away", async (page: Page, view: Locator) => {
    await view.locator('[part~="add-row"]').click();
    await expect(view.locator(".decoder-dialog input.find")).toBeFocused();
    await page.keyboard.press("Escape");
  }],
  ["a recipe refused", async (_: Page, view: Locator) => {
    await view.evaluate((v) => void ((v as unknown as Viewer).recipe = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "none", SWDIO = "SWDIO" }\n'));
    await expect(view.locator(".notice")).toBeVisible();
  }],
] as const) {
  test(`a list asks once and rests over a decode that holds no decoder: ${what}`, async ({ page }) => {
    await page.addInitScript(() => {
      const w = window as unknown as { asked: number };
      w.asked = 0;
      const post = Worker.prototype.postMessage as (this: Worker, ...a: unknown[]) => void;
      Worker.prototype.postMessage = function (this: Worker, ...a: unknown[]) {
        w.asked++;
        post.apply(this, a);
      };
    });
    const asked = () => page.evaluate(() => (window as unknown as { asked: number }).asked);
    const view = await open(page, `src=${PLAIN}`);
    await start(page, view);
    await find(view, "swdio");
    await expect(rows(view)).toHaveCount(1);
    await settled(view);
    await page.waitForTimeout(300);
    const before = await asked();
    expect(before).toBeGreaterThan(0);
    // Each answer draws the rows, which must not ask again at once: a round trip for each frame.
    await page.evaluate(async () => { for (let i = 0; i < 30; i++) await new Promise((r) => requestAnimationFrame(r)); });
    expect(await asked()).toBe(before);
  });
}

/** A page's change of a view: another recipe, or its channels moved. */
type Changing = { recipe?: string; shape?: Record<string, { offset: number }> };

/** The rows of the list `key` over `src` once `first`, then `change` where given, are made:
 * those before the change, and what reads them. */
async function rowsAfter(page: Page, src: string, [key, kind]: [string, string?], first: Changing, change: Changing | null) {
  const make = (view: Locator, c: Changing) =>
    view.evaluate((v, c) => {
      const w = v as unknown as Viewer;
      if (c.recipe !== undefined) w.recipe = c.recipe;
      if (c.shape !== undefined) w.shape = c.shape;
    }, c);
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${src}&shaping`);
  await make(view, first);
  await expect.poll(() => view.evaluate((v) => (v as unknown as Viewer).decoders.length), { timeout: 20_000 }).toBeGreaterThan(0);
  await settled(view);
  await openList(view, key);
  if (kind) await inHead(view, "kinds").selectOption({ label: kind });
  await expect(rows(view).nth(3)).toBeVisible({ timeout: 20_000 });
  await expect(count(view)).toHaveText(/^all [\d,]+$/, { timeout: 20_000 });
  const read = () => scroll(view).evaluate((r) => ({
    rows: [...r.querySelectorAll("[role=option]")].map((x) => [Number(x.getAttribute("aria-posinset")), x.getAttribute("aria-label")] as const).sort(([a], [b]) => a - b),
    count: r.closest(".list")!.querySelector(".count")!.textContent,
  }));
  const before = await read();
  if (change) await make(view, change);
  return { before, read };
}

for (const [what, src, key, first, change] of [
  ["a list is read again after a setting changes what its rows say and not where they are", "fixtures/uart.tickwave", ["tx", "bytes"], { recipe: uart("tx", "TX", "data = 8") }, { recipe: uart("tx", "TX", "data = 8, msb_first = true") }],
  ["a list is read again after its channels move", "fixtures/i2c.tickwave", ["bus"], { recipe: I2C }, { shape: { SCL: { offset: 5_000 }, SDA: { offset: 5_000 } } }],
] as [string, string, [string, string?], Changing, Changing][])
  test(`${what}, as in a view opened so`, async ({ page, context }) => {
    const fresh = await rowsAfter(await context.newPage(), src, key, { ...first, ...change }, null);
    const live = await rowsAfter(page, src, key, first, change);
    expect(live.before.rows).not.toEqual(fresh.before.rows);
    await expect.poll(async () => (await live.read()).count, { timeout: 10_000 }).toBe(fresh.before.count);
    // Whatever row it stood at, it has the fresh list's words there.
    const all = new Map(fresh.before.rows);
    await expect.poll(async () => { const same = (await live.read()).rows.filter(([n]) => all.has(n)); return same.length > 0 && same.every(([n, says]) => all.get(n) === says); }, { timeout: 10_000 }).toBe(true);
  });

for (const width of [1280, 320])
  test(`at ${width}, every control in a list's head stands whole inside it`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const view = await open(page, "src=fixtures/uart.tickwave", FAULTY);
    for (const key of ["tx", "errors", "find"]) {
      await (key === "find" ? find(view, "t") : openList(view, key));
      await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
      const laid = await list(view).evaluate((l) => {
        const within = l.getBoundingClientRect();
        return [...l.querySelectorAll<HTMLElement>(".l1 :is(select, button, input), .l2 :is(select, .plain)")].filter((c) => c.getClientRects().length > 0).map((c) => {
          const r = c.getBoundingClientRect();
          return { name: c.getAttribute("aria-label") ?? c.textContent!.trim(), left: r.left, right: r.right, top: r.top, bottom: r.bottom, cut: c.localName === "button" && c.scrollWidth > c.clientWidth + 1, inside: r.left >= within.left - 0.5 && r.right <= Math.min(within.right, document.documentElement.clientWidth) + 0.5 };
        });
      });
      expect(laid.length).toBeGreaterThan(3);
      for (const c of laid) expect(c, `${c.name} in ${key} at ${width}`).toMatchObject({ cut: false, inside: true });
      for (const [i, a] of laid.entries())
        for (const b of laid.slice(i + 1))
          expect(a.right <= b.left + 0.5 || b.right <= a.left + 0.5 || a.bottom <= b.top + 0.5 || b.bottom <= a.top + 0.5, `${a.name} over ${b.name} in ${key} at ${width}`).toBe(true);
    }
  });

for (const when of ["its recording is read", "its sidecar is read", "its decode is bound"])
  test(`a find opened and typed before ${when} stays open and shows what one opened after does`, async ({ page, context }) => {
    // Recorded, the decode makes no pass, whose end would tell the list.
    const query = when === "its decode is bound" ? `src=${RECORD}&${READ}` : `src=${PLAIN}&annotations=fixtures/persistence.annotations.toml&${READ}`;
    const shown = async (view: Locator) => ({ words: await rows(view).locator(".words").allTextContents(), count: await count(view).textContent(), shut: await shelf(view).isHidden() });
    const other = await context.newPage();
    const after = await open(other, query);
    await find(after, "read dp");
    await expect(count(after)).toHaveText(/^all [\d,]+$/, { timeout: 20_000 });
    await expect(rows(after).first()).toBeVisible();
    const want = await shown(after);

    await holdable(page);
    let release!: () => void;
    const released = new Promise<void>((r) => (release = r));
    const late = when === "its recording is read" ? "**/identify-swd.tickwave*" : "**/persistence.annotations.toml";
    await page.route(late, async (route) => {
      await released;
      await route.continue();
    });
    await page.goto(`${VIEW}?editor&${query}`);
    const view = page.locator("#v");
    await view.evaluate((v) => v.shadowRoot !== null);
    if (when === "its decode is bound") await hold(page);
    await view.evaluate((v) => v.setAttribute("open", ""));
    if (when === "its decode is bound") await expect.poll(() => waiting(page)).toBeGreaterThan(0);
    if (when === "its sidecar is read") await drawn(view);
    await openList(view, "find");
    // What its count says at any moment.
    await count(view).evaluate((c) => {
      const said: string[] = [];
      new MutationObserver(() => said.push(c.textContent!)).observe(c, { childList: true, characterData: true, subtree: true });
      Object.assign(window, { said });
    });
    await view.locator("input.find").fill("read dp");
    expect(await shown(view)).not.toEqual(want);
    if (when === "its decode is bound") await letGo(page);
    else release();
    await settled(view);
    await expect.poll(() => shown(view), { timeout: 20_000 }).toEqual(want);
    const said = await page.evaluate(() => (window as unknown as { said: string[] }).said);
    expect(new Set(said.filter((s) => s.startsWith("all"))), said.join("; ")).toEqual(new Set([want.count]));
  });

test("a find's count that says all of them says so while it looks again for a note whose words came", async ({ page }) => {
  // The worker's word that it found the note's item waits until the find has them all. Of the find
  // that begins again then, the first page comes as one of a long recording does: with some of them.
  await page.addInitScript(() => {
    const aside: (() => void)[] = [];
    let [found, some] = [false, false];
    const go = () => aside.splice(0).forEach((f) => f());
    Object.assign(window, { found: () => ((found = true), go()) });
    const passed = new WeakSet<Event>();
    window.Worker = class extends Worker {
      constructor(...a: ConstructorParameters<typeof Worker>) {
        super(...a);
        this.addEventListener("message", (e: MessageEvent<{ push?: string; finding?: { over: boolean } | null; value?: { groups?: { count: number }[] } | null }>) => {
          if (passed.has(e)) return;
          const again = (data: unknown) => {
            const m = new MessageEvent("message", { data });
            passed.add(m);
            this.dispatchEvent(m);
          };
          const page = found && !some && e.data.value?.groups ? e.data.value : null;
          if (page) {
            some = true;
            e.stopImmediatePropagation();
            again({ ...e.data, value: { ...page, over: false, groups: [{ ...page.groups![0], count: 12 }] } });
            setTimeout(go, 500);
          } else if (e.data.push === "aliases" ? !found : found && !some && e.data.finding?.over) {
            e.stopImmediatePropagation();
            aside.push(() => again(e.data));
          }
        });
      }
    };
  });
  const view = await open(page, `src=${PLAIN}&annotations=fixtures/persistence.annotations.toml&${READ}`);
  await find(view, "read dp");
  await expect(count(view)).toHaveText(/^all [\d,]+$/, { timeout: 20_000 });
  await settled(view);
  const said = await view.evaluateHandle((v) => {
    const said: string[] = [];
    const count = v.shadowRoot!.querySelector(".list .count")!;
    new MutationObserver(() => said.push(count.textContent!)).observe(count, { childList: true, characterData: true, subtree: true });
    return said;
  });
  const all = Number((await count(view).textContent())!.replace(/\D/g, ""));
  await page.evaluate(() => (window as unknown as { found(): void }).found());
  await expect(count(view)).toHaveText(`all ${all + 1}`);
  expect(await said.jsonValue()).toEqual([`all ${all + 1}`]);
});

test("a find typed while the recording is still decoded says no count of all before it has looked through it", async ({ page }) => {
  // What the worker says of its progress after it has answered the find comes late.
  await page.addInitScript(() => {
    let [find, answered] = [-1, false];
    const passed = new WeakSet<Event>();
    window.Worker = class extends Worker {
      constructor(...a: ConstructorParameters<typeof Worker>) {
        super(...a);
        this.addEventListener("message", (e: MessageEvent<{ id?: number; push?: string }>) => {
          if (passed.has(e)) return;
          if (e.data.id === find) answered = true;
          if (!answered || e.data.push !== "progress") return;
          e.stopImmediatePropagation();
          const again = new MessageEvent("message", { data: e.data });
          passed.add(again);
          setTimeout(() => this.dispatchEvent(again), 500);
        });
      }
      override postMessage(m: { id: number; typed?: string; notes?: number[] }, ...rest: unknown[]): void {
        if (m.typed && m.notes) find = m.id;
        (super.postMessage as (...a: unknown[]) => void)(m, ...rest);
      }
    };
  });
  const view = await open(page, "src=fixtures/swd-long.tickwave&window=0%2010000000");
  await openList(view, "find");
  const said = await view.evaluateHandle((v) => {
    const said: string[] = [];
    const count = v.shadowRoot!.querySelector(".list .count")!;
    new MutationObserver(() => said.push(count.textContent!)).observe(count, { childList: true, characterData: true, subtree: true });
    return said;
  });
  await view.evaluate(async (v, recipe) => {
    const viewer = v as unknown as Viewer;
    viewer.recipe = recipe;
    while (viewer.decoders.length === 0) await new Promise((r) => setTimeout(r, 1));
    const field = v.shadowRoot!.querySelector<HTMLInputElement>("input.find")!;
    field.value = "read";
    field.dispatchEvent(new Event("input"));
  }, SWD);
  await expect(count(view)).toHaveText("all 4,000", { timeout: 30_000 });
  expect((await said.jsonValue()).filter((s) => s.startsWith("all"))).toEqual(["all 4,000"]);
});

for (const [key, text] of [["notes", ""], ["find", "read dp"]] as const)
  test(`the ${key} list, read before the decode has found the item a note stands for, has the item's words on it once it is found`, async ({ page }) => {
    // The worker's word that it found one, held until the list stands without it.
    await page.addInitScript(() => {
      const held: (() => void)[] = [];
      let on = true;
      Object.assign(window, { found: () => ((on = false), held.length > 0 && held.forEach((tell) => tell())) });
      window.Worker = class extends Worker {
        constructor(...a: ConstructorParameters<typeof Worker>) {
          super(...a);
          this.addEventListener("message", (e: MessageEvent<{ push?: string }>) => {
            if (!on || e.data.push !== "aliases") return;
            e.stopImmediatePropagation();
            held.push(() => this.dispatchEvent(new MessageEvent("message", { data: e.data })));
          });
        }
      };
    });
    const view = await open(page, `src=${PLAIN}&annotations=fixtures/persistence.annotations.toml&${READ}`);
    await openList(view, key);
    if (text) {
      await view.locator("input.find").fill(text);
      await expect(count(view)).toHaveText(/^all/, { timeout: 20_000 });
    } else await expect(rows(view).first()).toBeVisible();
    await settled(view);
    const named = rows(view).filter({ hasText: `The read: ${READ_LABEL}` });
    await expect(named).toHaveCount(0);
    await page.evaluate(() => (window as unknown as { found(): void }).found());
    await expect(named).toHaveCount(1);
  });

test("an item selected while its list is still being decoded has its row marked once the list has it", async ({ page }) => {
  test.slow();
  const view = await open(page, `src=fixtures/swd-long.tickwave&window=0%20100000&tag=shelf-${test.info().testId}-${Date.now()}&after=0&stall=60`, SWD);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible({ timeout: 40_000 });
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "wire/transfer/2152"));
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe("wire/transfer/2152");
  await expect(count(view)).toHaveText(/so far/);
  await expect(count(view)).toHaveText(/^all/, { timeout: 60_000 });
  await expect(rows(view).first()).toHaveAttribute("aria-selected", "true");
});

for (const [width, what] of [[1280, "is as wide as what it says"], [390, "has its figure over the middle of its name"]] as const)
  test(`at ${width}, an entry whose count may still grow, pressed, ${what}, and its name stays where it is`, async ({ page }) => {
    test.slow();
    await page.setViewportSize({ width, height: 800 });
    const view = await open(page, `src=fixtures/swd-long.tickwave&window=0%2010000000&tag=shelf-${test.info().testId}-${Date.now()}&after=0&stall=120`, SWD);
    const wire = entry(view, "wire");
    const digits = async () => (await wire.locator("b").innerText()).replace(/\D/g, "").length;
    const at = () => wire.evaluate((b) => {
      const [box, mark, name] = [b, b.querySelector("svg")!, b.querySelector(".name")!].map((e) => e.getBoundingClientRect());
      const says = document.createRange();
      const count = [...b.querySelectorAll("b, b *")].findLast((e) => getComputedStyle(e).visibility === "visible" && /\d/.test(e.lastChild?.nodeValue ?? ""))!;
      says.selectNodeContents(count.lastChild!);
      const figure = says.getBoundingClientRect();
      return { before: mark.left - box.left, after: box.right - name.right, off: (mark.left + figure.right - name.left - name.right) / 2, name: name.left };
    });
    await expect.poll(digits).toBeGreaterThan(1);
    await openList(view, "wire");
    const seen = [await at()];
    const least = await digits();
    await expect.poll(digits, { timeout: 40_000 }).toBeGreaterThan(least);
    seen.push(await at());
    for (const s of seen) {
      if (width === 390) expect(Math.abs(s.off), JSON.stringify(s)).toBeLessThan(1);
      else expect(Math.max(s.before, s.after), JSON.stringify(s)).toBeLessThan(13);
    }
    expect(Math.abs(seen[1].name - seen[0].name)).toBeLessThan(0.6);
  });

test("the foot goes on counting by what each push brings: a decode under way has it asked for no more than at its start", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { feet: number };
    w.feet = 0;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string }, ...rest: []) {
      if (m.op === "foot") w.feet++;
      return post.call(this, m, ...rest);
    };
  });
  const view = await open(page, `src=fixtures/swd-long.tickwave&window=0%20100000&tag=shelf-${test.info().testId}-${Date.now()}&after=0&stall=60`, SWD);
  const feet = () => page.evaluate(() => (window as unknown as { feet: number }).feet);
  await expect(entry(view, "wire").locator("b")).toHaveText(/\d{2}/);
  await openList(view, "wire");
  const before = await feet();
  await expect(count(view)).toHaveText("all 4,003", { timeout: 40_000 });
  expect(await feet()).toBe(before);
  await expect.poll(() => entries(view)).toContain("4,003 SWD");
});

test("an entry of the foot and Show all do what they say, pressed as the count goes up", async ({ page }) => {
  test.slow();
  const view = await open(page, `src=fixtures/swd-long.tickwave&window=0%2010000000&tag=shelf-${test.info().testId}-${Date.now()}&after=0&stall=120`, SWD);
  const wire = entry(view, "wire");
  await expect(wire.locator("b")).toHaveText(/\d{2}/);
  await pressAsItGrows(wire, wire.locator("b"));
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  await risen(view);
  await inHead(view, "window").click();
  await pressAsItGrows(inHead(view, "show-all"), count(view));
  await expect(inHead(view, "all")).toHaveAttribute("aria-pressed", "true");
});

test("a row is selected, pressed as its page is read again for more rows", async ({ page }) => {
  test.slow();
  const view = await open(page, `src=fixtures/swd-long.tickwave&window=0%2010000000&tag=shelf-${test.info().testId}-${Date.now()}&after=0&stall=120`, SWD);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  const last = await list(view).locator('[part~="list-rows"]').evaluate(async (l) => {
    for (;;) {
      l.scrollTop = l.scrollHeight;
      await new Promise(requestAnimationFrame);
      const row = [...l.querySelectorAll("[role=option]")].find((r) => r.ariaPosInSet === r.ariaSetSize);
      if (row) return Number(row.ariaPosInSet);
    }
  });
  const at = (n: number) => list(view).locator(`[role=option][aria-posinset="${n}"]`);
  await at(last).hover();
  await page.mouse.down();
  await expect(at(last + 1)).toBeAttached({ timeout: 20_000 });
  await page.mouse.up();
  await expect(at(last)).toHaveAttribute("aria-selected", "true");
});

test("a find whose first rows take long to come still opens at the window", async ({ page }) => {
  const view = await open(page, `src=${LONGER}&window=${encodeURIComponent("40ms 41ms")}`);
  await openList(view, "find");
  // The page's clock runs ahead, as if the decode took fifty times as long.
  await page.evaluate(() => {
    const now = performance.now.bind(performance);
    const from = now();
    performance.now = () => from + (now() - from) * 50;
  });
  await view.locator("input.find").fill("read dp");
  await expect(count(view)).toHaveText(/^all [\d,]+$/, { timeout: 40_000 });
  const first = await rows(view).locator(".time").allTextContents();
  expect(first.some((t) => /^(39|40)\./.test(t)), first.join(", ")).toBe(true);
});

test("another recording shuts the shelf", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&${READ}`);
  await openList(view, "wire");
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-jtag.tickwave"));
  await settled(view);
  await expect(shelf(view)).toBeHidden();
  await expect.poll(() => entries(view)).toEqual(["find", "time between two wires"]);
});

test("a list of a decoder left out shuts, and one of a decoder that stays doesn't", async ({ page }) => {
  const view = await open(page, "src=fixtures/uart.tickwave", `${uart("tx", "TX", "data = 8")}\n${uart("rx", "RX", "data = 8")}`);
  await openList(view, "rx");
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  await decode(view, uart("rx", "RX", "data = 8"));
  await expect(list(view)).toBeVisible();
  await expect(rows(view).first()).toBeVisible({ timeout: 20_000 });
  await decode(view, uart("tx", "TX", "data = 8"));
  await expect(shelf(view)).toBeHidden();
});

// Its height ----------------------------------------------------------------------------------------

test("its upper edge drags, and a list opened after stands as tall; a double press lets it take its own height again, and the keys move it, too", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=${RECORD}&${READ}&style=${encodeURIComponent("height: 800px")}&wheel=zoom`);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible();
  const height = async () => Math.round((await shelf(view).boundingBox())!.height);
  const own = await height();
  const pull = view.getByRole("separator", { name: "Height of the shelf" });
  const at = (await pull.boundingBox())!;
  await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2);
  await page.mouse.down();
  await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2 - 60, { steps: 4 });
  await page.mouse.up();
  await expect.poll(height).toBe(own + 60);
  await entry(view, "notes").click();
  await expect(count(view)).toHaveText("all 696");
  expect(await height()).toBe(own + 60);
  await pull.press("ArrowDown");
  await expect.poll(height).toBe(own + 60 - 27);
  await pull.dblclick();
  await expect.poll(height).toBe(own);
  // Dragged down past its least, it shuts.
  const now = (await pull.boundingBox())!;
  await page.mouse.move(now.x + now.width / 2, now.y + now.height / 2);
  await page.mouse.down();
  await page.mouse.move(now.x + now.width / 2, now.y + own - 40, { steps: 4 });
  await page.mouse.up();
  await expect(shelf(view)).toBeHidden();
});

test("the rows a shelf covers are counted in a pill at the plot's foot, which scrolls to them", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const view = await open(page, `src=fixtures/octal.tickwave&style=${encodeURIComponent("height: 540px")}`);
  await openList(view, "find");
  const pill = view.locator('[part~="rows-below"]');
  await expect(pill).toHaveText(/^\d+ more rows ↓$/);
  const before = number(await pill.textContent());
  const box = view.locator(".stage > .scroll");
  const under = () => box.evaluate((b) => [...b.querySelectorAll('[part~="row-name"]')].filter((n) => { const r = n.getBoundingClientRect(); return (r.top + r.bottom) / 2 > b.getBoundingClientRect().bottom; }).length);
  expect(before).toBe(await under());
  await pill.click();
  await expect.poll(() => box.evaluate((b) => b.scrollTop)).toBeGreaterThan(0);
  await expect.poll(async () => ((await pill.isVisible()) ? number(await pill.textContent()) : 0)).toBeLessThan(before);
  await entry(view, "find").click();
  await expect(shelf(view)).toBeHidden();
});

test("a view sent to another recording, and back before that one is here, has every entry of its foot again", async ({ page }) => {
  await page.route("**/overlaid.bundle.tickwave", () => {});
  await page.goto(`${VIEW}?src=fixtures/decoding.bundle.tickwave&open&editor`);
  const view = page.locator("#v");
  await expect(noted(view)).toHaveText(/^\d+$/);
  await view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
  const entries = () => view.locator('[part~="foot-button"]').evaluateAll((all) => all.map((b) => b.getAttribute("aria-label")));
  const was = await entries();
  await view.evaluate(async (v) => {
    const src = v.getAttribute("src")!;
    v.setAttribute("src", src.replace("decoding", "overlaid"));
    for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame);
    v.setAttribute("src", src);
    await (v as HTMLElement & { settled(): Promise<void> }).settled();
  });
  await expect.poll(entries).toEqual(was);
});

test("a list still being read as its decoder is taken away says nothing of that", async ({ page }) => {
  await holdable(page);
  const view = await open(page, "src=fixtures/uart.tickwave", uart("tx", "TX", "data = 8"));
  await openList(view, "tx");
  await settled(view);
  await view.evaluate((v) => v.addEventListener("tickwave-error", (e) => (v.dataset.said = String((e as CustomEvent).detail))));
  await hold(page, "list", "listOn", "spans");
  const to = (recipe: string) => view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), recipe);
  await to(uart("tx", "TX", "data = 7"));
  await expect.poll(() => waiting(page)).toBeGreaterThan(0);
  await to("");
  await expect(entry(view, "tx")).toHaveCount(0);
  await letGo(page);
  await answered(page);
  await expect(view).not.toHaveAttribute("data-said");
  await expect(view.locator(".notice")).toBeHidden();
});
