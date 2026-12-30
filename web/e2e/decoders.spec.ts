// A decoded view's decoders, configured in their sheet, on e2e/pages/view.html: each action a
// reader takes there, from the foot of the rows and a decoder's name and grip, what it does to the
// decode and to `decoders`, `tickwave-recipe`, and the controls holding their places; the window a
// change decodes ahead of the pass; and the Open page's editor taking the tables into the sidecar's
// text. On the fixtures scripts/generate.ts writes with the CLI.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { hold, holdable, letGo } from "./held-decode.ts";
import { about, entry as inName, fromName, saveAlone } from "./corner.ts";
import { notesBeside } from "./lists.ts";
import { fromMenu, menuButton, menuItems } from "./menus.ts";
import { recordSaid, rowMiddle } from "./rows.ts";
import { count, details, entry, inHead, list, noted, openList, risen, rows, shelf } from "./shelf.ts";

const VIEW = "/e2e/pages/view.html";
/** The SWD capture with its sidecar's table, and a record of it. */
const RECORD = "fixtures/decoding.record.tickwave";
const READ = { start: 377_000_000, end: 377_150_000 };
/** The capture's first read, as SWD's transfer. */
const TRANSFER = "wire/transfer/377095057";
const READ_LABEL = "Read DP 0x00: OK, 0x6BA02477";
/** 48 ms of synthetic SWD with a record the CLI wrote, and its last 60 µs, where the pass reaches
 * last. */
const LONG = "fixtures/swd-long-aliases.record.tickwave";
const END = { start: 47_981_626, end: 48_041_626 };
/** A UART's two lines at 115,200 baud, and what each sent as its list writes it. */
const UART = "fixtures/uart.tickwave";
const SENT = { TX: ["hello from TX\\n", "\\tand a tab\\n"], RX: ["ok?go on\\n"] };
/** The first start bit on its TX, which cites the first byte and the rate from there on. */
const FIRST = 100_000;
/** An I2C bus: a memory's text read once its place is written, from this START on. */
const I2C = "fixtures/i2c.tickwave";
const I2C_START = 100_000;
/** SPI flashes on four data lines and on eight, IO0 and on, the first transaction from this select on. */
const SPI = { 4: "fixtures/spi.tickwave", 8: "fixtures/octal.tickwave" };
const SPI_START = 10_000;
const SITE = "/dist/site/";

test.skip(![RECORD, LONG, UART, I2C, SPI[4], SPI[8], "dist/site/open.html"].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it, and the site built");

/** Opens a view, counting each `tickwave-recipe` it fires with its recipe. */
async function open(page: Page, query: string): Promise<Locator> {
  await page.addInitScript(() => {
    const w = window as unknown as { recipes: string[] };
    w.recipes = [];
    document.addEventListener("DOMContentLoaded", () =>
      document.querySelector("#v")!.addEventListener("tickwave-recipe", (e) => w.recipes.push((e as CustomEvent<{ recipe: string }>).detail.recipe)),
    );
  });
  await page.goto(`${VIEW}?open&editor&${query}`);
  const view = page.locator("#v");
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
  await settled(view);
  return view;
}

const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** The decoders' sheet. */
const dialog = (view: Locator) => view.locator(".decoder-dialog");

/** A button of the sheet. */
const press = (form: Locator, name: string) => form.getByRole("button", { name, exact: true });

/** What adds a row, under them all. */
const adds = (view: Locator) => view.locator('[part~="add-row"]');

/** The sheet on the list of what can be added. */
async function openAdd(view: Locator): Promise<Locator> {
  await adds(view).click();
  const d = dialog(view);
  await expect(d.locator("input.find")).toBeFocused();
  return d;
}

/** The add list's options. */
const options = (d: Locator) => d.locator("[role=option]");

/** The sheet's add list, opened where it isn't, filtered by `typed`, and the option `label` names
 * taken: its form opens in the sheet. */
async function pickToAdd(view: Locator, typed: string, label: string): Promise<Locator> {
  const d = (await dialog(view).locator("input.find").isVisible()) ? dialog(view) : await openAdd(view);
  await d.locator("input.find").fill(typed);
  await options(d).filter({ has: view.page().locator(".label", { hasText: new RegExp(`^${escaped(label)}$`) }) }).first().click();
  await expect(press(d, "Put it on")).toBeVisible();
  return d;
}

/** Adds `label` from the list, its ports as its form starts them but those `ports` names,
 * and puts it on: one change. */
async function addDecoder(view: Locator, typed: string, label: string, ports: Record<string, string> = {}): Promise<void> {
  const form = await pickToAdd(view, typed, label);
  for (const [name, channel] of Object.entries(ports)) await form.getByRole("combobox", { name, exact: true }).selectOption(channel);
  await press(form, "Put it on").click();
}

/** Analysis `label`'s name in the names column, which opens its form. */
const row = (view: Locator, label: string) => view.locator(".track-name > button.name").and(view.getByRole("button", { name: label, exact: true }));

/** Opens analysis `label`'s form where it isn't, sets `values` in it, a whole number, time or list's
 * row typed and a flag ticked or not, and its ports `ports` names, each a change of its own; and
 * shuts it, which takes what was typed last. One being added is put on as a whole. */
async function edit(view: Locator, label: string, values: Record<string, string | boolean>, ports: Record<string, string> = {}): Promise<void> {
  const form = dialog(view);
  if (!(await form.isVisible())) await row(view, label).click();
  for (const [name, channel] of Object.entries(ports)) await form.getByRole("combobox", { name, exact: true }).selectOption(channel);
  for (const [name, v] of Object.entries(values)) {
    if (typeof v === "boolean") await form.getByRole("checkbox", { name, exact: true }).setChecked(v);
    else await form.getByRole("textbox", { name, exact: true }).fill(v);
  }
  const put = press(form, "Put it on");
  await ((await put.isVisible()) ? put : press(form, "Shut")).click();
}

/** Analysis `label` taken off in its form. */
async function remove(view: Locator, label: string): Promise<void> {
  await row(view, label).click();
  await press(dialog(view), "Take it off").click();
}

/** "Use the recording's settings", or "Use my settings", from the corner's ⋯, or
 * on the Open page from the recording's name. */
async function useRecording(view: Locator): Promise<void> {
  const label = /^Use (the recording's|my) settings$/;
  if (await menuButton(view, "corner").isVisible()) await fromMenu(view, "corner", label);
  else await fromName(view.page(), label);
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const decoders = (view: Locator) => view.evaluate((v) => (v as unknown as { decoders: { id: string; from: string }[] }).decoders.map((d) => [d.id, d.from]));
const settings = (view: Locator, k = 0) => view.evaluate((v, k) => (v as unknown as { decoders: { settings: Record<string, unknown> }[] }).decoders[k]?.settings ?? null, k);
const recipes = (page: Page) => page.evaluate(() => (window as unknown as { recipes: string[] }).recipes);
const selected = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { analysis: string } | null }).selectedItem);

/** Clicks the row named `name` at tick `t`, the rows scrolled to it where the shelf is over it. */
async function clickRow(page: Page, view: Locator, name: string, t: number): Promise<void> {
  const middle = await rowMiddle(view, name);
  await view.evaluate((v, middle) => {
    const box = v.shadowRoot!.querySelector(".scroll")!;
    // The axis and the notes' lane stand over the rows scrolled under them.
    if (middle > box.scrollTop + box.clientHeight - 10 || middle < box.scrollTop + 90) box.scrollTop = middle - box.clientHeight + 30;
  }, middle);
  const at = await view.evaluate(
    (v, [t, middle]) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
      const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
      const [a, b] = [c.width * 0.4, c.width * 0.6];
      const [ta, tb] = [tickAt(a), tickAt(b)];
      return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + middle };
    },
    [t, middle] as const,
  );
  await page.mouse.click(at.x, at.y);
}

/** An item selected, which the shelf then shows; and the decoders' sheet. */
async function selecting(view: Locator): Promise<Locator> {
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), TRANSFER);
  await expect(details(view)).toBeVisible();
  return dialog(view);
}

/** Where `l` is on screen: null while a redraw has it between elements. */
const box = async (l: Locator) => {
  const b = await l.boundingBox();
  return b && { x: Math.round(b.x), y: Math.round(b.y), width: Math.round(b.width) };
};

/** Where `l` is on screen, scrolled into the sheet's view: as often as a late answer drawing the
 * sheet again takes. */
async function placed(l: Locator): Promise<NonNullable<Awaited<ReturnType<typeof box>>>> {
  let at: Awaited<ReturnType<typeof box>> = null;
  await expect(async () => {
    await l.scrollIntoViewIfNeeded();
    at = await box(l);
    expect(at).not.toBeNull();
  }).toPass();
  return at!;
}

test("decoders lay out no lane for notes where there are none, as one is added and as one saved opens", async ({ page }) => {
  const open = async (file: string) => {
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles(file);
    const view = page.locator("#stage tickwave-view");
    await settled(view);
    return view;
  };
  // Empty, the lane says so.
  const plot = (view: Locator) => view.locator(".plot[role=group]");
  const view = await open("fixtures/identify-swd.tickwave");
  await addDecoder(view, "swd", "SWD");
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText ?? "");
  await expect.poll(handed).toContain("[[decode]]");
  await settled(view);
  await expect(plot(view)).toHaveAccessibleDescription("");
  await expect(plot(await open("fixtures/swd-long.bundle.tickwave"))).toHaveAccessibleDescription("");
});

test("a decoder the reader added stays, with the shelf and the selection, when a wider window reads more of the bundled sidecar, and the sidecar's alias keeps its place", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await selecting(view);
  const ids = async () => (await decoders(view)).map(([id]) => id);
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(ids).toEqual(["wire", "adiv5"]);
  await settled(view);
  const item = await selected(view);
  expect(item).not.toBeNull();
  // Wide enough to read the sidecar's annotations past those the window read first.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(376_000_000, 392_000_000));
  await settled(view);
  await view.evaluate(() => new Promise((r) => setTimeout(r, 500)));
  await settled(view);
  expect(await ids()).toEqual(["wire", "adiv5"]);
  await expect(details(view)).toBeVisible();
  expect(await selected(view)).toEqual(item);
});

/** A decoder added from the sheet, by a click or a tap on its form's Put it on, with nothing on
 * the page after the view and the page, taller than the screen, scrolled to its end: the shelf's
 * top on screen at every frame from just before the press until the change has decoded. */
async function addedAtTheEnd(page: Page, tap: boolean): Promise<number[]> {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&last&style=${encodeURIComponent("margin-top: 900px")}`);
  await selecting(view);
  const fit = press(await pickToAdd(view, "adi", "ADIv5 on SWD"), "Put it on");
  await placed(fit);
  const tops = await topsAtTheEnd(page, view);
  if (tap) await fit.tap();
  else await fit.click();
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adiv5", "pass"],
  ]);
  await settled(view);
  return tops();
}

/** Scrolls the page to its end; what it gives answers with the shelf's top on screen at every frame
 * since. */
async function topsAtTheEnd(page: Page, view: Locator): Promise<() => Promise<number[]>> {
  await risen(view);
  await page.evaluate(() => window.scrollTo(0, document.scrollingElement!.scrollHeight));
  await page.evaluate(() => new Promise(requestAnimationFrame));
  await view.evaluate((v) => {
    const w = window as unknown as { tops: number[] };
    w.tops = [];
    const shelf = v.shadowRoot!.querySelector(".shelf")!;
    const watch = () => {
      w.tops.push(Math.round(shelf.getBoundingClientRect().top));
      requestAnimationFrame(watch);
    };
    watch();
  });
  return async () => {
    await page.evaluate(() => new Promise(requestAnimationFrame));
    return page.evaluate(() => (window as unknown as { tops: number[] }).tops);
  };
}

test("stepping to the next item with the page scrolled to its end leaves the shelf where it was", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&last&style=${encodeURIComponent("margin-top: 900px")}`);
  await selecting(view);
  const item = () => view.evaluate((v) => (v as unknown as { selectedItem: string }).selectedItem);
  const tops = await topsAtTheEnd(page, view);
  for (let i = 0; i < 3; i++) {
    const was = await item();
    await details(view).press("n");
    await expect.poll(item).not.toBe(was);
  }
  const seen = await tops();
  expect(new Set(seen), JSON.stringify(seen)).toEqual(new Set([seen[0]]));
});

test("in a view its page gives a low height, a first change leaves the open shelf its height", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("height: 600px")}`);
  await openList(view, "wire");
  const height = () => shelf(view).evaluate((s) => (s as HTMLElement).offsetHeight);
  const was = await height();
  expect(was, "more than the least").toBeGreaterThan(215);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await settled(view);
  expect(await height()).toBe(was);
});

test("a decoder added with the view last on the page, scrolled to its end, leaves the shelf where it was", async ({ page }) => {
  const tops = await addedAtTheEnd(page, false);
  expect(new Set(tops), JSON.stringify(tops)).toEqual(new Set([tops[0]]));
});

test("a setting typed, a flag ticked, a decoder added on SWD, a list's row typed and the decoder taken off: each fires tickwave-recipe once, the sheet giving the focus back to the name that opened it, which stays where it was", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  const swd = row(view, "SWD");
  const at = await placed(swd);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await expect(d).toBeHidden();
  await expect(swd).toBeFocused();
  await expect.poll(() => box(swd)).toEqual(at);
  expect((await recipes(page)).length).toBe(1);
  expect((await recipes(page))[0]).toContain("turnaround = 2");
  // The form opens on the settings as bound.
  await swd.click();
  await expect(d.getByRole("textbox", { name: "Turnaround cycles", exact: true })).toHaveValue("2");
  await edit(view, "SWD", { "Overrun detection": true });
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: true });
  await expect.poll(() => box(swd)).toEqual(at);
  expect((await recipes(page)).length).toBe(2);
  // A decoder reading SWD's transfers: the shelf stays open.
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adiv5", "pass"],
  ]);
  await expect(details(view)).toBeVisible();
  expect((await recipes(page)).length).toBe(3);
  // A list's row, typed in hex and taken with Enter, shows as typed, the form still open.
  await row(view, "ADIv5").click();
  const ap0 = d.getByRole("textbox", { name: "APs' IDRs: AP 0" });
  await ap0.fill("0x2477_0011");
  await ap0.press("Enter");
  await expect.poll(() => settings(view, 1)).toMatchObject({ idr: [0x24770011] });
  await expect(d.getByRole("textbox", { name: "APs' IDRs: AP 0" })).toHaveValue("0x24770011");
  expect((await recipes(page)).length).toBe(4);
  // Junk is refused in the decoders' words: nothing changes, and what was typed stays.
  const ap1 = d.getByRole("textbox", { name: "APs' IDRs: AP 1" });
  await ap1.fill("zz");
  await ap1.press("Enter");
  await expect(d.locator(".status")).toHaveText("Not done: APs' IDRs: At most 256 whole numbers, each from -1 to 0xFFFFFFFF.");
  await expect(d.getByRole("textbox", { name: "APs' IDRs: AP 1" })).toHaveValue("zz");
  await expect(d.getByRole("textbox", { name: "APs' IDRs: AP 1" })).toHaveAttribute("aria-invalid", "true");
  expect(await settings(view, 1)).toMatchObject({ idr: [0x24770011] });
  expect((await recipes(page)).length).toBe(4);
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await expect(row(view, "ADIv5")).toBeFocused();
  // Taken off in its form, and every decoder reading it with it.
  await row(view, "ADIv5").click();
  await expect(press(d, "Take it off")).toHaveAttribute("title", "Take off ADIv5, and every decoder that reads it");
  await press(d, "Take it off").click();
  await expect(d).toBeHidden();
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  expect((await recipes(page)).length).toBe(5);
});

test("a wire decoder and a preset added through the sheet, its × and Escape shutting it, a decimal typed, and the ⋯ putting the recording's settings back and the reader's again", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  // A pick's form opens in the sheet, titled for what it adds; its × shuts it, the focus back on
  // what opened it, and Escape too.
  const form = await pickToAdd(view, "swd", "SWD");
  await expect(form.locator(".top h2")).toHaveText("Add SWD");
  await expect(form.getByRole("combobox", { name: "SWD: SWCLK", exact: true })).toBeFocused();
  await press(form, "Shut").click();
  await expect(d).toBeHidden();
  await expect(adds(view)).toBeFocused();
  await pickToAdd(view, "swd", "SWD");
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await expect(adds(view)).toBeFocused();
  // JTAG's TMS and TDI match no channel by name: it waits for them. The arrow in its head goes back
  // to the list, which has none itself, with nothing put on, and another one is picked.
  const jtag = await pickToAdd(view, "jtag", "JTAG");
  await expect(press(jtag, "Put it on")).toBeDisabled();
  await press(jtag, "Back to the list").click();
  await expect(d.locator("input.find")).toBeFocused();
  await expect(d.locator(".top h2")).toHaveText("Add a row");
  await expect(press(d, "Back to the list")).toHaveCount(0);
  expect(await decoders(view)).toHaveLength(1);
  // The clock's port matches no channel by name: it starts on SWCLK, with clearly the most edges.
  const clock = await pickToAdd(view, "clock", "Clock");
  await expect(clock.getByRole("combobox", { name: "Clock: clock" })).toHaveValue("SWCLK");
  await expect(press(clock, "Put it on")).toBeEnabled();
  await clock.getByRole("combobox", { name: "Clock: clock" }).selectOption("SWDIO");
  await press(clock, "Put it on").click();
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "record"],
    ["clock", "pass"],
  ]);
  await expect(d).toBeHidden();
  expect((await recipes(page)).at(-1)).toContain('clock = "SWDIO"');
  // A decimal with up to 2 places, typed; one with 3 is refused, by its label, with what it takes.
  await row(view, "Clock").click();
  await expect(press(d, "Back to the list")).toHaveCount(0);
  const share = d.getByRole("textbox", { name: "Group share, %", exact: true });
  await share.fill("0.125");
  await share.press("Enter");
  await expect(d.locator(".status")).toHaveText("Not done: Group share, %: A number from 0 to 100, with at most 2 decimal places.");
  await edit(view, "Clock", { "Group share, %": "0.5" });
  await expect.poll(() => settings(view, 1)).toMatchObject({ share: 0.5 });
  expect((await recipes(page)).at(-1)).toContain("share = 0.5");
  // A preset's stack, its ports on the channels of their names: its SWD is the one there, which
  // the rest of it reads. Its form has a section a decoder.
  const stack = await pickToAdd(view, "mem", "SWD, ADIv5, MEM-AP");
  await expect(stack.locator(".form-of > .section")).toHaveText(["SWD", "ADIv5", "MEM-AP"]);
  await press(stack, "Put it on").click();
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["clock", "pass"],
    ["adi", "pass"],
    ["mem", "pass"],
  ]);
  expect((await recipes(page)).at(-1)).toContain('analysis = "wire"');
  expect((await recipes(page)).length).toBe(3);
  // The tables back whole, the reader's kept; then the reader's back.
  const offered = () => menuItems(view, "corner").filter({ hasText: /^Use / });
  await menuButton(view, "corner").click();
  await expect(offered()).toHaveText(["Use the recording's settings"]);
  await page.keyboard.press("Escape");
  await useRecording(view);
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  await menuButton(view, "corner").click();
  await expect(offered()).toHaveText(["Use my settings"]);
  await page.keyboard.press("Escape");
  await useRecording(view);
  await expect.poll(() => decoders(view)).toHaveLength(4);
  expect((await recipes(page)).length).toBe(5);
});

test("a decoder change keeps the shelf open on its list, and the selection where its analysis stays bound; an analysis left out takes its selection with it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await selecting(view);
  const cited = async () => (await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem))?.citation ?? null;
  const recipe = (r: string) => view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), r);
  const kept = async () => {
    await expect(details(view).locator(".heading")).toHaveText(READ_LABEL);
    expect(await cited()).toBe(TRANSFER);
  };
  await expect.poll(cited).toBe(TRANSFER);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await kept();
  // An analysis added from the sheet, on SWD.
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await kept();
  // One added by the page's recipe, with SWD's list open.
  const adiv5 = '[[decode]]\nid = "adiv5"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  const memAp = '[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adiv5" } }\n';
  await openList(view, "wire");
  await recipe(`${WIRE_TABLE}\n${adiv5}\n${memAp}`);
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await expect(entry(view, "wire")).toHaveAttribute("aria-expanded", "true");
  await expect(rows(view).filter({ hasText: READ_LABEL }).first()).toBeVisible();
  await kept();
  // Two left out: SWD's list and its item stay.
  await recipe(WIRE_TABLE);
  await expect.poll(() => decoders(view)).toHaveLength(1);
  await expect(entry(view, "wire")).toHaveAttribute("aria-expanded", "true");
  await kept();
  // An item of ADIv5's selected, then ADIv5 taken off: the selection goes, and the list stays.
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await settled(view);
  await clickRow(page, view, "ADIv5", 377_120_000);
  await expect.poll(() => selected(view)).toMatchObject({ analysis: "adiv5" });
  await remove(view, "ADIv5");
  await expect.poll(() => decoders(view)).toHaveLength(1);
  await expect.poll(cited).toBeNull();
  await expect(list(view)).toBeVisible();
});

test("the add list offers a decoder on an analysis, and a stack, only while it can be added; the worker refuses one that is there already; a track added later sits under the one it reads", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  const status = d.locator(".status");
  /** The add list's options, with nothing typed. */
  const offered = async () => {
    await openAdd(view);
    const all = await options(d).locator(".label").allTextContents();
    await page.keyboard.press("Escape");
    await expect(d).toBeHidden();
    return all;
  };
  expect(await offered()).toContain("SWD, ADIv5, MEM-AP");
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  expect(await offered()).not.toContain("ADIv5 on SWD");
  await addDecoder(view, "mem", "MEM-AP on ADIv5");
  await expect.poll(() => decoders(view)).toHaveLength(3);
  // Each of the stack's decoders is here: it goes too.
  const now = await offered();
  expect(now).not.toContain("MEM-AP on ADIv5");
  expect(now).not.toContain("SWD, ADIv5, MEM-AP");
  // SWD on the channels it reads already: refused, in the worker's words, its form still open.
  await addDecoder(view, "swd", "SWD");
  await expect(status).toHaveText("Not done: SWD on SWCLK and SWDIO is here already");
  expect(await decoders(view)).toHaveLength(3);
  await press(d, "Shut").click();
  // SWD's sessions on SWD, then MEM-AP taken off and added again: its track comes right under
  // ADIv5's, which it reads, above the sessions'.
  await addDecoder(view, "sessions", "SWD sessions on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(4);
  await remove(view, "MEM-AP");
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await addDecoder(view, "mem", "MEM-AP on ADIv5");
  await expect.poll(() => decoders(view)).toHaveLength(4);
  expect((await decoders(view)).map(([id]) => id)).toEqual(["wire", "adiv5", "swd-sessions", "mem-ap"]);
  await settled(view);
  await expect.poll(() => trackOrder(view)).toEqual(["SWD", "ADIv5", "MEM-AP", "SWD sessions"]);
});

test("a decoder's form says why of a change it sent, and of no other: opened again it says nothing, and Enter with nothing changed sends nothing; the add list and a page's refused recipe leave it nothing to say", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = dialog(view);
  const status = d.locator(".status");
  const turnaround = () => d.getByRole("textbox", { name: "Turnaround cycles", exact: true });
  // Refused: the form says why, the setting marked.
  await row(view, "SWD").click();
  await turnaround().fill("9");
  await turnaround().press("Enter");
  await expect(status).toHaveText("Not done: Turnaround cycles: A whole number from 1 to 4.");
  await expect(turnaround()).toHaveAttribute("aria-invalid", "true");
  // Typed back to what it was, nothing is left to refuse.
  await turnaround().fill("1");
  await turnaround().press("Enter");
  await expect(status).toBeHidden();
  await expect(turnaround()).toHaveAttribute("aria-invalid", "false");
  await turnaround().fill("9");
  await turnaround().press("Enter");
  await expect(status).toHaveText("Not done: Turnaround cycles: A whole number from 1 to 4.");
  // Escape lets go of it.
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  // Opened again: the setting as bound, and nothing refused.
  await row(view, "SWD").click();
  await expect(turnaround()).toHaveValue("1");
  await expect(status).toHaveText("");
  await expect(turnaround()).toHaveAttribute("aria-invalid", "false");
  await turnaround().press("Enter");
  await press(d, "Shut").click();
  await expect(d).toBeHidden();
  // The add list sends nothing, so it has nothing refused to say.
  await openAdd(view);
  await expect(d).not.toContainText("Not done");
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  // A recipe the page sets, refused: the view's notice says why; the form, which sent nothing, says
  // nothing.
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${WIRE_TABLE}settings = { turnaround = 9 }\n`);
  await expect(view.locator('[part="notice"]')).toContainText("wire: setting turnaround does not take that value");
  await row(view, "SWD").click();
  await expect(turnaround()).toHaveValue("1");
  await expect(d).not.toContainText("Not done");
  await page.keyboard.press("Escape");
  expect(await recipes(page)).toEqual([]);
});

test("what is typed is taken as the form shuts, or let go of by Escape; refused then, the view says why", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = dialog(view);
  const turnaround = d.getByRole("textbox", { name: "Turnaround cycles", exact: true });
  await row(view, "SWD").click();
  await turnaround.fill("3");
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await row(view, "SWD").click();
  await turnaround.fill("2");
  // Its own name puts it away again.
  await row(view, "SWD").click();
  await expect(d).toBeHidden();
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  expect((await recipes(page)).length).toBe(1);
  await row(view, "SWD").click();
  await turnaround.fill("9");
  await press(d, "Shut").click();
  await expect(view.locator('[part="notice"]')).toHaveText("Not done: Turnaround cycles: A whole number from 1 to 4.");
  expect((await recipes(page)).length).toBe(1);
});

test("the add list ranks what is typed, its matched letters marked, the field staying where it is as the list shortens, and lists the picks made on the page first while nothing is typed; the keys move along it and Enter opens the form", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  const labels = () => options(d).locator(".label").allTextContents();
  const field = d.locator("input.find");
  await openAdd(view);
  await expect.poll(async () => (await labels()).length).toBeGreaterThan(5);
  const all = await labels();
  const at = await field.boundingBox();
  // Typed: those that match, best first, the letters matched marked; the sheet shorter, its
  // field where it was.
  await page.keyboard.type("jtg");
  await expect.poll(async () => (await labels()).length).toBeLessThan(all.length);
  const typed = await labels();
  expect(typed[0]).toBe("JTAG");
  await expect(options(d).first().locator(".matched")).toHaveText(["J", "T", "G"]);
  expect(await field.boundingBox()).toEqual(at);
  // The keys: down to the next, Enter opens its form.
  await page.keyboard.press("ArrowDown");
  await expect(field).toHaveAttribute("aria-activedescendant", "decoder-dialog-option-1");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(d.locator(".top h2")).toHaveText("Add JTAG");
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  // Nothing typed: the pick just made comes first, then the rest in their order.
  await openAdd(view);
  await expect.poll(labels).toEqual(["JTAG", ...all.filter((l) => l !== "JTAG")]);
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await expect(adds(view)).toBeFocused();
});

test("at 320, the sheet comes up from the window's foot, and a stack's form taller than it scrolls inside it, the page neither scrolling nor touched", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 420 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = dialog(view);
  for (const [typed, label] of [
    ["swd", "SWD"],
    ["mem", "SWD, ADIv5, MEM-AP"],
  ]) {
    await adds(view).scrollIntoViewIfNeeded();
    const page0 = await page.evaluate(() => [scrollY, document.documentElement.getAttribute("style"), document.body.getAttribute("style")]);
    await pickToAdd(view, typed, label);
    const at = await d.evaluate((e) => {
      const r = e.getBoundingClientRect();
      const style = getComputedStyle(e);
      // A form taller than it, which the reader scrolls: a scroller, not a clip.
      const scroller = ["auto", "scroll"].includes(style.overflowY);
      return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, scrolls: scroller && e.scrollHeight > e.clientHeight, contain: style.overscrollBehaviorY };
    });
    expect([at.left, at.right, at.bottom]).toEqual([0, 320, 420]);
    expect(at.top).toBeGreaterThanOrEqual(0);
    expect(at.contain).toBe("contain");
    if (label !== "SWD") expect(at.scrolls, "the stack's form scrolls inside it").toBe(true);
    expect(await page.evaluate(() => [scrollY, document.documentElement.getAttribute("style"), document.body.getAttribute("style")])).toEqual(page0);
    await page.keyboard.press("Escape");
    await expect(d).toBeHidden();
  }
});

for (const width of [320, 390]) {
  test(`at ${width}, a form's wires each show the channel's name whole, their labels before them and their small traces after`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
    const d = await pickToAdd(view, "swd", "SWD");
    const ports = await d.evaluate((dialog) =>
      [...dialog.querySelectorAll<HTMLSelectElement>(".wires select")].map((s) => {
        // As wide as its choice needs: a copy with nothing to fit into.
        const copy = s.cloneNode(false) as HTMLSelectElement;
        copy.append(s.selectedOptions[0].cloneNode(true));
        copy.style.cssText = "position: absolute; visibility: hidden; max-width: none; width: auto";
        dialog.append(copy);
        const whole = copy.getBoundingClientRect().width;
        copy.remove();
        const [label, r, canvas] = [s.previousElementSibling!, s, s.nextElementSibling!].map((e) => e.getBoundingClientRect());
        return { name: s.getAttribute("aria-label"), width: r.width, whole, in: [label.right <= r.left, r.right <= canvas.left, canvas.right <= innerWidth, label.top < r.bottom && canvas.top < r.bottom] };
      }),
    );
    expect(ports.map((p) => p.name)).toEqual(["SWD: SWCLK", "SWD: SWDIO"]);
    for (const p of ports) {
      expect(p.width, `${p.name}: its choice whole`).toBeGreaterThanOrEqual(p.whole - 0.5);
      expect(p.in, `${p.name}: its label, its dropdown and its trace in a row, on screen`).toEqual([true, true, true, true]);
    }
  });
}

test("a wire port's dropdown names each channel as the view's names show it, and binds the port to the channel's own name", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { SWCLK: "CLOCK", SWDIO: "DATA" }));
  await row(view, "SWD").click();
  const port = d.getByRole("combobox", { name: "SWD: SWCLK", exact: true });
  await expect(port).toHaveValue("SWCLK");
  const said = () => port.locator("option").evaluateAll((os) => os.map((o) => [(o as HTMLOptionElement).value, (o as HTMLOptionElement).text]));
  await expect.poll(said).toEqual([
    ["", "none"],
    // The one chosen is shown without its edges.
    ["SWCLK", "CLOCK"],
    ["SWDIO", expect.stringMatching(/^DATA \(/)],
  ]);
  // Renamed while the form shows: it follows.
  await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { SWCLK: "TCK" }));
  await expect.poll(said).toEqual([
    ["", "none"],
    ["SWCLK", "TCK"],
    ["SWDIO", expect.stringMatching(/^SWDIO \(/)],
  ]);
  await edit(view, "SWD", {}, { "SWD: SWCLK": "SWDIO" });
  await expect.poll(() => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe ?? "")).toContain('SWCLK = "SWDIO"');
});

test("a form's ports start on the channels the view's names show under theirs, whichever is renamed first or while the add list shows", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const names = (n: Record<string, string>) => view.evaluate((v, n) => ((v as unknown as { names: Record<string, string> }).names = n), n);
  const ports = async (d: Locator) => Promise.all(["TCKC", "TMSC"].map((p) => d.getByRole("combobox", { name: `cJTAG: ${p}`, exact: true }).inputValue()));
  await names({ SWCLK: "probe/TMSC", SWDIO: "probe/TCKC" });
  const d = await pickToAdd(view, "cjtag", "cJTAG");
  await expect.poll(() => ports(d)).toEqual(["SWDIO", "SWCLK"]);
  await page.keyboard.press("Escape");
  await openAdd(view);
  await names({ SWCLK: "TCKC", SWDIO: "TMSC" });
  await pickToAdd(view, "cjtag", "cJTAG");
  await expect.poll(() => ports(d)).toEqual(["SWCLK", "SWDIO"]);
});

test("with two ports on one channel, the form says why nothing decodes by the name the view's names show the channel under, and follows a rename", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  const names = (n: Record<string, string>) => view.evaluate((v, n) => ((v as unknown as { names: Record<string, string> }).names = n), n);
  await names({ SWCLK: "CLOCK", SWDIO: "DATA" });
  await edit(view, "SWD", {}, { "SWD: SWCLK": "SWDIO" });
  await expect.poll(() => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe ?? "")).toContain('SWCLK = "SWDIO"');
  await row(view, "SWD").click();
  const said = d.locator("[data-pass]");
  await expect(said).toHaveText("SWCLK and SWDIO are on the same channel, DATA.");
  // Renamed while the form shows: the words follow, as the port's dropdown does.
  await names({ SWDIO: "WIRE" });
  await expect(said).toHaveText("SWCLK and SWDIO are on the same channel, WIRE.");
});

test("Enter right after typing, before the list has answered, takes the first choice for what was typed", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await openAdd(view);
  await expect(options(d).first()).toBeVisible();
  // In one task, so no answer comes between.
  const typed = (field: Locator, text: string, ...then: string[]) =>
    field.evaluate((f, [text, ...keys]) => {
      (f as HTMLInputElement).value = text!;
      f.dispatchEvent(new InputEvent("input", { bubbles: true }));
      for (const key of keys) f.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    }, [text, "Enter", ...then]);
  await typed(d.locator("input.find"), "clock");
  await expect(d.locator(".top h2")).toHaveText("Add Clock");
});

test("each setting shows its default beside it, and where it differs from the recording's tables, their value; behind More, what each does, and the decoder and the record in plain words, the worker's on hover; and the settings go to the recording's and back to the reader's", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  await row(view, "SWD").click();
  await expect(d.locator("details")).not.toHaveAttribute("open");
  await d.locator("summary").click();
  const lines = d.locator("details .quiet.line");
  await expect(lines.first()).toBeVisible();
  await expect(lines.first()).toHaveText("swd decoder, version 1");
  await expect(lines.first()).toHaveAttribute("title", "swd 1");
  await expect(lines.nth(1)).toHaveText("From the recording's decode record.");
  await expect(lines.nth(1)).toHaveAttribute("title", "From the recording's decode record.\ndecode record: in use");
  const turnaround = d.locator(".setting").filter({ has: page.getByRole("textbox", { name: "Turnaround cycles", exact: true }) });
  const does = await turnaround.getAttribute("title");
  expect(does).toMatch(/./);
  await expect(d.locator("dl.about dd").filter({ hasText: does! })).toHaveCount(1);
  await expect(turnaround.locator(".default").first()).toHaveText("default 1");
  // Named by its label, its key on hover.
  const named = d.locator("label", { hasText: "Turnaround cycles" });
  await expect(named).toHaveAttribute("title", "turnaround");
  await expect(turnaround.locator(".recorded")).toHaveCount(0);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await row(view, "SWD").click();
  await expect(turnaround.locator(".recorded")).toHaveText("recording's: 1");
  await expect(d.locator("label.differs")).toHaveText(["Turnaround cycles"]);
  await edit(view, "SWD", { "Turnaround cycles": "1" });
  await row(view, "SWD").click();
  await expect(turnaround.locator(".recorded")).toHaveCount(0);
  await expect(d.locator("label.differs")).toHaveCount(0);
  // A flag in the words a reader says it: on or off.
  await edit(view, "SWD", { "Overrun detection": true });
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: true });
  await row(view, "SWD").click();
  const orundetect = d.locator(".setting").filter({ has: page.getByRole("checkbox", { name: "Overrun detection", exact: true }) });
  await expect(orundetect.locator(".recorded")).toHaveText("recording's: off");
  await expect(orundetect.locator(".default").first()).toHaveText("default off");
  await expect(d.locator("label.differs")).toHaveText(["Overrun detection"]);
  // The recording's settings, all at once, and the reader's own back: a change each.
  const turned = d.getByRole("textbox", { name: "Turnaround cycles", exact: true });
  await turned.fill("3");
  await turned.press("Enter");
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: true, turnaround: 3 });
  const made = (await recipes(page)).length;
  await expect(press(d, "yours")).toHaveAttribute("aria-pressed", "true");
  await press(d, "the recording's").click();
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: false, turnaround: 1 });
  await expect(press(d, "the recording's")).toHaveAttribute("aria-pressed", "true");
  await expect(d.getByRole("checkbox", { name: "Overrun detection", exact: true })).not.toBeChecked();
  await press(d, "yours").click();
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: true, turnaround: 3 });
  expect((await recipes(page)).length).toBe(made + 2);
});

test("a double click on an option of the add list opens its form once and adds nothing", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await selecting(view);
  const ids = async () => (await decoders(view)).map(([id]) => id);
  await openAdd(view);
  await d.locator("input.find").fill("adi");
  const option = options(d).first();
  await expect(option.locator(".label")).toHaveText("ADIv5 on SWD");
  await option.dblclick();
  await expect(d.locator(".top h2")).toHaveText("Add ADIv5 on SWD");
  await page.waitForTimeout(800);
  await settled(view);
  expect(await ids()).toEqual(["wire"]);
  await expect(d).toBeVisible();
});

test("on a recording with no decode tables, a decoder is added under the rows; a changed setting is marked as differing from its decoder's default, and the menu offers no recording's settings, which it hasn't", async ({ page }) => {
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  const d = dialog(view);
  const recording = () => menuItems(view, "corner").filter({ hasText: /^Use / });
  await view.locator('[part~="add-row"]').click();
  await expect(d.locator("input.find")).toBeFocused();
  await addDecoder(view, "mem", "SWD, ADIv5, MEM-AP");
  await expect.poll(async () => (await decoders(view)).map(([id]) => id)).toHaveLength(3);
  await menuButton(view, "corner").click();
  await expect(recording()).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await row(view, "SWD").click();
  await expect(d.locator(".which")).toHaveCount(0);
  await expect(d.locator(".recorded")).toHaveCount(0);
  await expect(d.locator("label.differs")).toHaveCount(0);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await row(view, "SWD").click();
  await expect(d.locator("label.differs")).toHaveText(["Turnaround cycles"]);
  await expect(d.locator(".recorded")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await menuButton(view, "corner").click();
  await expect(recording()).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  expect(await decoders(view)).toHaveLength(3);
});

test("an item its track marks says why, and one no track marks says nothing of it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=378800000%20379100000`);
  const adi = '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${WIRE_TABLE}\n${adi}`);
  await expect.poll(() => decoders(view)).toHaveLength(2);
  // An AP read whose value the decode couldn't know.
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "adi/ap-read/378858521"));
  await expect(details(view).locator(".heading")).toHaveText("AP read 0x00 0x00080027");
  await expect(details(view).locator(".marked")).toHaveText(/^Marked on its track: .+\.$/);
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), TRANSFER);
  await expect(details(view).locator(".heading")).toHaveText(READ_LABEL);
  await expect(details(view).locator(".marked")).toHaveCount(0);
});

test("an item of a decoder the sheet added selects when clicked on its track, and shows beside the list open, which stays", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await selecting(view);
  await openList(view, "wire");
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await settled(view);
  await clickRow(page, view, "ADIv5", 377_120_000);
  await expect.poll(() => selected(view)).toMatchObject({ analysis: "adiv5", label: "DP read DPIDR 0x6BA02477" });
  await expect(details(view).locator(".heading")).toHaveText("DP read DPIDR 0x6BA02477");
  await expect(entry(view, "wire")).toHaveAttribute("aria-expanded", "true");
  // A click on SWD's transfer has the list open select it: off the last click's place, as two at
  // one place within half a second are a double click.
  await clickRow(page, view, "SWD", 377_115_000);
  await expect.poll(async () => (await selected(view))?.analysis).toBe("wire");
  await expect(rows(view).and(page.locator("[aria-selected=true]"))).toContainText(READ_LABEL);
});

test("a change from a decoder's form is decoded by a pass, whose count the form then gives; set back, the record gives it again with no pass", async ({ page }) => {
  const view = await open(page, `src=${LONG}&window=${END.start}%20${END.end}`);
  await clickRow(page, view, "SWD", (END.start + END.end) / 2);
  await expect.poll(() => selected(view)).not.toBeNull();
  const d = dialog(view);
  // SWD's form: the sidecar's three aliases of its items, a line each for the citation and where it
  // stands.
  await row(view, "SWD").click();
  await d.locator("summary").click();
  await expect(d.locator(".section", { hasText: "Cited" })).toBeVisible();
  await expect(d.locator(".section ~ .figures.line")).toHaveCount(3);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  await expect.poll(() => recordSaid(view, "SWD"), { timeout: 20_000 }).toMatch(/^From the pass, .* decoded: [\d,]+ items$/);
  // The pass has finished: the form says so, with its count.
  await row(view, "SWD").click();
  await expect(d.locator("[data-pass]")).toHaveText(/^decoded: [\d,]+ items$/);
  // Set back: the record gives the chain whole again, no pass runs, and its name says nothing of the record.
  await edit(view, "SWD", { "Turnaround cycles": "1" });
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  expect(await recordSaid(view, "SWD")).toBe("");
});

/** An SPI bus on four of its recording's channels, so that rows of others stand beside its own. */
async function openBus(page: Page, query = ""): Promise<Locator> {
  const view = await open(page, `src=${SPI[4]}${query}`);
  await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "spi"\ndecoder = "spi"\nversion = 1\ninputs = { SCK = "SCK", CS = "CS", MOSI = "IO0", MISO = "IO1" }\n'));
  await expect(row(view, "SPI")).toHaveCount(1);
  await settled(view);
  return view;
}

test("the keys: Tab goes from a row's grip to its chevron, then the decoder's name; Enter there opens its form, the focus in it and Tab on to its first control, Escape closes it, the focus back on the name, brought into sight where the page has scrolled", async ({ page }) => {
  const view = await openBus(page, "&wheel=zoom");
  const name = row(view, "SPI");
  const box = name.locator("..");
  await expect(name).toHaveAttribute("title", /^SPI, SCK CS IO0 IO1: its ports and settings\n/);
  await box.locator(".row-grip").focus();
  await page.keyboard.press("Tab");
  await expect(box.locator(".fold")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(name).toBeFocused();
  await page.keyboard.press("Enter");
  const d = dialog(view);
  await expect(d).toBeVisible();
  await expect(d).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(d.getByRole("textbox", { name: "Name", exact: true })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(d.getByRole("combobox", { name: "SPI: SCK" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await expect(name).toBeFocused();
  // The page scrolled under the sheet, the name out of sight: closing brings it back into sight.
  await page.evaluate(() => (document.body.style.paddingBottom = "4000px"));
  await name.click();
  await expect(d).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
  await expect(name).not.toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(name).toBeFocused();
  await expect(name).toBeInViewport();
});

test("Escape in a form closes a port's dropdown open in it first, the browser keeping that key from the page; the next closes the form", async ({ page, browserName }) => {
  test.skip(browserName === "firefox", "a click opens no select's list in headless Firefox");
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await page.evaluate(() => {
    const w = window as unknown as { keys: string[] };
    w.keys = [];
    document.addEventListener("keydown", (e) => w.keys.push(e.key), true);
  });
  await row(view, "SWD").click();
  const d = dialog(view);
  const port = d.getByRole("combobox", { name: "SWD: SWCLK", exact: true });
  await port.click();
  await expect.poll(() => port.evaluate((s) => s.matches(":open"))).toBe(true);
  await page.keyboard.press("Escape");
  await expect.poll(() => port.evaluate((s) => s.matches(":open"))).toBe(false);
  await expect(d).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { keys: string[] }).keys)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
});

test("every key a row's controls and the sheet act on reaches the page's document, marked as taken; a key they leave reaches it unmarked", async ({ page }) => {
  const view = await openBus(page);
  // As a page's own handler listens: on the document, after the view's.
  await page.evaluate(() => {
    const w = window as unknown as { keys: [string, boolean][] };
    w.keys = [];
    document.addEventListener("keydown", (e) => w.keys.push([e.key, e.defaultPrevented]));
  });
  const keys = () => page.evaluate(() => (window as unknown as { keys: [string, boolean][] }).keys.splice(0));
  const name = row(view, "SPI");
  const fold = view.getByRole("button", { name: "The rows of SPI", exact: true });
  // An article's decoder has the wires over it, and the grip is before the first.
  const grip = view.locator(".row-grip").first();
  await name.focus();
  await page.keyboard.press("q");
  await page.keyboard.press("Enter");
  await expect(dialog(view)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog(view)).toBeHidden();
  expect(await keys()).toEqual([
    ["q", false],
    ["Enter", true],
    ["Escape", true],
  ]);
  await fold.focus();
  await page.keyboard.press("Enter");
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await expect(fold).toBeFocused();
  await grip.focus();
  await page.keyboard.press("ArrowUp");
  expect(await keys()).toEqual([
    ["Enter", true],
    ["ArrowUp", true],
  ]);
});

/** The tracks' names, top down, as their controls are placed. */
const trackOrder = (view: Locator) =>
  view.locator(".track-name").evaluateAll((es) =>
    es.map((e) => [e.querySelector("button.name")!.getAttribute("aria-label")!, (e as HTMLElement).offsetTop] as const).toSorted((a, b) => a[1] - b[1]).map(([n]) => n),
  );

test("Take it off pressed again before the first press is answered takes that decoder off alone: one tickwave-recipe, and nothing said", async ({ page }) => {
  // The sidecar with ADIv5 and the sessions on its SWD.
  const on = (id: string, decoder: string) => `\n[[decode]]\nid = "${id}"\ndecoder = "${decoder}"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n`;
  const three = `${OPEN_SIDECAR}${on("adi", "adiv5")}${on("sessions", "swd-sessions")}`;
  await page.route("**/fixtures/three.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: three }));
  await holdable(page);
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/three.annotations.toml&window=${READ.start}%20${READ.end}`);
  const ids = () => decoders(view).then((d) => d.map(([id]) => id));
  await expect.poll(ids).toEqual(["wire", "adi", "sessions"]);
  await hold(page);
  await row(view, "ADIv5").click();
  const off = press(dialog(view), "Take it off");
  await off.click();
  await off.click();
  await letGo(page);
  await expect.poll(ids).not.toContain("adi");
  await settled(view);
  expect(await ids()).toEqual(["wire", "sessions"]);
  expect(await page.evaluate(() => (window as unknown as { recipes: string[] }).recipes.length)).toBe(1);
  await expect(view.locator('[part="notice"]')).toBeHidden();
});

/** Counts each bind the decode worker is asked for, from the page's first script. */
async function countBinds(page: Page): Promise<() => Promise<number>> {
  await page.addInitScript(() => {
    const w = window as unknown as { binds: number };
    w.binds = 0;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      if ((m as { op?: string })?.op === "bind") w.binds++;
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as typeof post;
  });
  return () => page.evaluate(() => (window as unknown as { binds: number }).binds);
}

/** The Open page with identify-swd and a sidecar of one SWD table, as a reader's file might be. */
const OPEN_SIDECAR = readFileSync("fixtures/identify-swd.annotations.toml", "utf8")
  .replace('format = "tickwave-annotations/1"', 'format = "tickwave-annotations/1.1"')
  .replace('include = ["identify-swd.swd.jsonl"]\n', 'include = ["identify-swd.swd.jsonl"]\n\n# The wire.\n[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n');

test("on the Open page, SWD added beside the SWD example's sidecar, whose generator is named swd, takes swd-2, goes into the sidecar so and cites its items so; without the sidecar it takes swd", async ({ page }) => {
  const added = async (query: string) => {
    await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave${query}`);
    const view = page.locator("tickwave-view");
    await page.waitForFunction(() => document.querySelector("tickwave-view") !== null && customElements.get("tickwave-view") !== undefined);
    await settled(view);
    await addDecoder(view, "swd", "SWD");
    await expect.poll(() => decoders(view).then((d) => d.length)).toBe(1);
    return view;
  };
  const view = await added("&annotations=fixtures/identify-swd.annotations.toml");
  expect(await decoders(view)).toEqual([["swd-2", "pass"]]);
  await expect(page.locator("#save")).toBeVisible();
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText ?? "");
  await expect.poll(handed).toContain('\n[[decode]]\nid = "swd-2"\ndecoder = "swd"\n');
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "swd-2/transfer/377095057"));
  await expect.poll(async () => (await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem))?.citation ?? null).toBe("swd-2/transfer/377095057");
  expect(await decoders(await added(""))).toEqual([["swd", "pass"]]);
});

test("on the Open page, a capture's port dropdowns give each channel's edges and start the clock on the busiest; a port on a channel with no edges says why nothing decodes", async ({ page }) => {
  // The capture walked in the walks: SWCLK, SWDIO and a line that never moves, by Logic's names.
  const capture = join(new URL("../..", import.meta.url).pathname, "testdata/saleae/identify-swd");
  await page.goto(`${SITE}open.html`);
  await page.locator("#files").setInputFiles(["digital_3_0.bin", "digital_3_1.bin", "digital_3_2.bin"].map((f) => join(capture, f)));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await settled(view);
  const d = await pickToAdd(view, "swd", "SWD");
  const port = (p: string) => d.getByRole("combobox", { name: `SWD: ${p}` });
  await expect(port("SWCLK")).toHaveValue("digital_3_0");
  // The one chosen is shown without its edges, which a narrow field would cut: they are its title.
  await expect(port("SWCLK")).toHaveAttribute("title", "digital_3_0 (15,286 edges)");
  await expect(port("SWDIO")).toHaveValue("");
  const choices = await port("SWCLK").locator("option").allTextContents();
  expect(choices).toEqual(["none", "digital_3_0", "digital_3_1 (1,874 edges)", "digital_3_2 (0 edges)"]);
  // Named in the capture's list, the data line is the one its port starts on.
  await page.keyboard.press("Escape");
  const name = page.getByLabel("Name for digital_3_1");
  await name.fill("SWDIO");
  await pickToAdd(view, "swd", "SWD");
  await expect(port("SWDIO")).toHaveValue("digital_3_1");
  await page.keyboard.press("Escape");
  await name.fill("digital_3_1");
  await pickToAdd(view, "swd", "SWD");
  await expect(port("SWDIO")).toHaveValue("");
  await port("SWDIO").selectOption("digital_3_2");
  await press(d, "Put it on").click();
  await expect.poll(() => decoders(view)).toHaveLength(1);
  // The page then hands the view the sidecar with the new table in it.
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText ?? "");
  await expect.poll(handed).toContain('\n[[decode]]\nid = "swd"\ndecoder = "swd"\n');
  await row(view, "SWD").click();
  const said = d.locator("[data-pass]");
  await expect(said).toHaveText("SWDIO's channel, digital_3_2, has no edges.");
  // On its data line, it decodes, and says nothing of why not.
  await edit(view, "SWD", {}, { "SWD: SWDIO": "digital_3_1" });
  await row(view, "SWD").click();
  await expect(said).toHaveText("decoded: 191 items", { timeout: 20_000 });
});

test('at 390, on the Open page, "Row" over a capture just converted opens the sheet in sight; once a stack\'s form adds, the focus goes back to it', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const capture = join(new URL("../..", import.meta.url).pathname, "testdata/saleae/identify-swd");
  await page.goto(`${SITE}open.html`);
  await page.locator("#files").setInputFiles(["digital_3_0.bin", "digital_3_1.bin", "digital_3_2.bin"].map((f) => join(capture, f)));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await settled(view);
  const d = await openAdd(view);
  await expect.poll(() => d.evaluate((e) => {
    const r = e.getBoundingClientRect();
    return r.top >= 0 && r.bottom <= window.innerHeight;
  })).toBe(true);
  await addDecoder(view, "mem", "SWD, ADIv5, MEM-AP", { "SWD: SWDIO": "digital_3_1" });
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await expect(d).toBeHidden();
  await settled(view);
  await expect(row(view, "SWD")).toBeVisible();
  await expect(adds(view)).toBeFocused();
});

test("a decoder the page lacks is left out and named, and the others decode; on the Open page a change of one keeps the other's table in the sidecar as the file has it", async ({ page }) => {
  const lacking = '\n# Beside the wires.\n[[decode]]\nid = "swo"\ndecoder = "itm"\nversion = 3   # a later one\ninputs = { transfers = { analysis = "wire" } }\nsettings = { ports = ["a", "b"], share = 0.250 }\n';
  const wire = 'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
  const sidecar = OPEN_SIDECAR.replace(wire, wire + lacking);
  await page.route("**/fixtures/lacking.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/lacking.annotations.toml`);
  const view = page.locator("tickwave-view");
  await page.waitForFunction(() => document.querySelector("tickwave-view") !== null && customElements.get("tickwave-view") !== undefined);
  await settled(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(view);
  expect((await decoders(view)).map(([id]) => id)).toEqual(["wire"]);
  await expect(view.locator(".notice")).toHaveText('decode "swo" does not bind: swo: no decoder itm of major version 3; this tickwave has no decoder of that name');
  // In a window this low it stands over the form's own.
  await page.locator("#problem").getByRole("button", { name: "Shut" }).click();
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
  await expect.poll(handed).toBe(sidecar.replace(wire, `${wire}settings = { turnaround = 2 }\n`));
  // The analysis it reads removed: the file refuses tables that would leave it reading none.
  await remove(view, "SWD");
  await expect(page.locator("#problem")).toContainText('decode "swo": input "transfers": no [[decode]] table is "wire"');
  expect(await handed()).toContain(lacking);
});

test("on the Open page a change in a decoder's form goes into the sidecar's text, which the view takes without binding again, and saved, opens the same", async ({ page }) => {
  expect(OPEN_SIDECAR).toContain("[[decode]]");
  let served = OPEN_SIDECAR;
  await page.route("**/fixtures/c6b.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: served }));
  const binds = await countBinds(page);
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/c6b.annotations.toml`);
  const view = page.locator("tickwave-view");
  await page.waitForFunction(() => document.querySelector("tickwave-view") !== null && customElements.get("tickwave-view") !== undefined);
  await settled(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(view);
  expect(await binds()).toBe(1);
  // Each text the editor hands the view.
  await page.evaluate(() => {
    const proto = customElements.get("tickwave-view")!.prototype as object;
    const d = Object.getOwnPropertyDescriptor(proto, "annotationsText")!;
    const w = window as unknown as { texts: (string | null)[] };
    w.texts = [];
    Object.defineProperty(proto, "annotationsText", {
      ...d,
      set(this: HTMLElement, t: string | null) {
        w.texts.push(t);
        d.set!.call(this, t);
      },
    });
  });
  const texts = () => page.evaluate(() => (window as unknown as { texts: (string | null)[] }).texts);
  await selecting(view);
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  const changed = OPEN_SIDECAR.replace('inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n', 'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\nsettings = { turnaround = 2 }\n');
  await expect.poll(handed).toBe(changed);
  await expect(page.locator("#save")).toBeVisible();
  // The editor read the file then, and wrote the change in before the view had it: the view never
  // had the tables it no longer runs.
  expect([...new Set(await texts())]).toEqual([changed]);
  await settled(view);
  expect(await binds()).toBe(1);
  await expect(details(view)).toBeVisible();
  // The recording's settings again: the file as it was read, so nothing to save.
  await useRecording(view);
  await expect.poll(handed).toBe(OPEN_SIDECAR);
  await expect(page.locator("#save")).toBeHidden();
  await useRecording(view);
  await expect.poll(handed).toBe(changed);
  expect(await binds()).toBe(1);
  // Saved, it is the text the editor holds with the stretch on screen, and the page opens with the
  // same decoders.
  const [d] = await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
  const included = 'include = ["identify-swd.swd.jsonl"]\n';
  served = readFileSync((await d.path())!, "utf8");
  expect(served).toBe(changed.replace(included, `${included}\n[view]\nstart = "377.000000 ms"\nend = "377.150000 ms"\n`));
  await page.reload();
  await settled(page.locator("tickwave-view"));
  await expect.poll(() => settings(page.locator("tickwave-view"))).toMatchObject({ turnaround: 2 });
});

test("on the Open page a recording that bundles its sidecar: the editor starts from the bundle's text, and a decoder change keeps its annotations and alias, the shelf, and the recording's settings to go back to; the sidecar downloaded holds them with the change", async ({ page }) => {
  await page.goto(`${SITE}open.html?src=../../fixtures/decoding.bundle.tickwave`);
  const view = page.locator("tickwave-view");
  await page.waitForFunction(() => document.querySelector("tickwave-view") !== null && customElements.get("tickwave-view") !== undefined);
  await settled(view);
  await page.evaluate(() => {
    const w = window as unknown as { errors: string[] };
    w.errors = [];
    document.querySelector("tickwave-view")!.addEventListener("tickwave-error", (e) => w.errors.push((e as CustomEvent<{ message: string }>).detail.message));
  });
  const errors = () => page.evaluate(() => (window as unknown as { errors: string[] }).errors);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(view);
  // The bundle's annotations: the 16 WAITs its included file gives, and the note on one of them;
  // every part is read once the list of them opens.
  const waits = list(view).locator(".chips").getByRole("button", { name: /^wait/ });
  await openList(view, "notes");
  await expect(waits).toHaveText("wait17");
  await entry(view, "notes").click();
  await settled(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(view);
  // The editor reads the bundle's text: its annotations listed, the included file's too, and
  // nothing to save.
  await notesBeside(page);
  await expect(page.locator("#notes .what", { hasText: /^attach/ })).toHaveCount(1);
  expect(await page.locator("#notes li").count()).toBeGreaterThan(600);
  await expect(page.locator("#save")).toBeHidden();
  // A decoder change from its form.
  await selecting(view);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await expect(page.locator("#save")).toBeVisible();
  await settled(view);
  // The shelf and the selection as they were, and the recording's settings to go back to.
  await expect(details(view)).toBeVisible();
  expect(await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe(TRANSFER);
  await about(page);
  await expect(inName(page, "Use the recording's settings")).not.toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  // The annotations and the alias stay.
  await openList(view, "notes");
  await expect(waits).toHaveText("wait17");
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("first-read"));
  expect(await errors()).toEqual([]);
  // The sidecar downloaded: the bundle's annotations, its include and alias, with the change.
  const [d] = await Promise.all([page.waitForEvent("download"), saveAlone(page)]);
  const text = readFileSync((await d.path())!, "utf8");
  for (const held of ['include = ["identify-swd.swd.jsonl"]', 'id = "first-read"', 'id = "attach"', "turnaround = 2"]) expect(text).toContain(held);
});

/** The SWD table as OPEN_SIDECAR writes it. */
const WIRE_TABLE = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';

/** `text` with `n` notes after it, so the foot's count says when the view has read `text`: the same
 * pass of the view compares its tables with the decode's. */
const marked = (text: string, n: number) => text + Array.from({ length: n }, (_, i) => `\n[[annotation]]\nid = "more-${i}"\nstart = "377.12 ms"\nkind = "mark"\n`).join("");

test("a view handed the tables of a reader's change binds nothing while the reader has made a later one no text has named; once a text has, or the view has bound other tables, it binds them", async ({ page }) => {
  await page.route("**/fixtures/c6b.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: OPEN_SIDECAR }));
  const binds = await countBinds(page);
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/c6b.annotations.toml&window=${READ.start}%20${READ.end}`);
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  await selecting(view);
  const step = async (n: number) => {
    await edit(view, "SWD", { "Turnaround cycles": String(n) });
    await expect.poll(() => settings(view)).toMatchObject({ turnaround: n });
  };
  const turned = (n: number) => OPEN_SIDECAR.replace(WIRE_TABLE, `${WIRE_TABLE}settings = { turnaround = ${n} }\n`);
  const own = Number(await noted(view).textContent());
  let more = 0;
  const hand = async (text: string) => {
    await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), marked(text, ++more));
    await expect(noted(view)).toHaveText(String(own + more));
    await settled(view);
  };
  // Three changes, the third back to the first's tables, and their texts read after all three:
  // the decode goes on with the third.
  await step(2);
  await step(3);
  await step(2);
  for (const n of [2, 3, 2]) {
    await hand(turned(n));
    expect(await binds()).toBe(1);
    expect(await settings(view)).toMatchObject({ turnaround: 2 });
  }
  // The page has caught up: the second's tables are the page's to ask for.
  await hand(turned(3));
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 3 });
  expect(await binds()).toBe(2);
  // A change no text names, then other tables bound: the change's tables bind too.
  await selecting(view);
  await step(4);
  await hand(turned(2));
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  expect(await binds()).toBe(3);
  await hand(turned(4));
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 4 });
  expect(await binds()).toBe(4);
});

test("a view binds again for another recording with the same tables, and for an alias of a decoded item the tables bind no differently for", async ({ page }) => {
  await page.route("**/fixtures/c6b.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: OPEN_SIDECAR }));
  const binds = await countBinds(page);
  // swd-long's bundle and its copy with a decode record hold the same sidecar, its one table.
  const view = await open(page, `src=fixtures/swd-long.bundle.tickwave&window=${END.start}%20${END.end}`);
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  expect(await binds()).toBe(1);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/swd-long.record.tickwave"));
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  expect(await binds()).toBe(2);
  // The same tables with an alias of a decoded item added: bound again, which the alias needs.
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await view.evaluate((v) => v.setAttribute("annotations", "../../fixtures/c6b.annotations.toml"));
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  await settled(view);
  const before = await binds();
  const own = Number(await noted(view).textContent());
  const aliased = `${OPEN_SIDECAR}\n[[annotation]]\nid = "the-read"\nref = "${TRANSFER}"\nlabel = "The read"\n`;
  await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), marked(aliased, 1));
  await expect(noted(view)).toHaveText(String(own + 2));
  await expect.poll(binds).toBe(before + 1);
});

test("on the Open page a sidecar whose tables the editor can't write takes no change into its text, says so, and the view keeps the change", async ({ page }) => {
  // The table as an inline array: the reader takes it, the editor's [[decode]] tables don't.
  const inline = OPEN_SIDECAR.replace(`\n# The wire.\n${WIRE_TABLE}`, '\ndecode = [{ id = "wire", decoder = "swd", version = 1, inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" } }]\n');
  expect(inline).toContain("decode = [");
  await page.route("**/fixtures/c6b-inline.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: inline }));
  const binds = await countBinds(page);
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/c6b-inline.annotations.toml`);
  const view = page.locator("tickwave-view");
  await page.waitForFunction(() => document.querySelector("tickwave-view") !== null && customElements.get("tickwave-view") !== undefined);
  await settled(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(view);
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  await selecting(view);
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
  const problem = page.locator("#problem");
  // While the editor reads the file, and once it has: put away between, so the second change has to
  // say it again.
  for (const n of [2, 3]) {
    if (await problem.isVisible()) await problem.getByRole("button", { name: "Shut" }).click();
    await edit(view, "SWD", { "Turnaround cycles": String(n) });
    await expect(problem).toHaveText("The decoders' change can't go into the sidecar: `decode` is an inline array, `decode = [...]`; the editor edits `[[decode]]` tables only");
    await expect.poll(handed).toBe(inline);
    await expect.poll(() => settings(view)).toMatchObject({ turnaround: n });
    await expect(dialog(view)).toBeHidden();
  }
  expect(await binds()).toBe(1);
});

/** The heading the shelf gives the item `citation` names, once it is selected. */
async function headingOf(view: Locator, citation: string): Promise<Locator> {
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe(citation);
  return details(view).locator(".heading");
}

/** The lines of analysis `id`'s text, its list opened and, where that starts on its items, on its
 * text `named`. */
async function textLines(view: Locator, id: string, named?: string): Promise<Locator> {
  await openList(view, id);
  if (named !== undefined) await view.locator('[part~="list-kinds"]').selectOption({ label: named });
  return rows(view).locator(".words");
}

/** `sent` as a list's lines say it, a line with a character in doubt marked. */
const lined = (sent: string[]) => sent.map((t) => new RegExp(`^${escaped(t)}!?$`));

test("the UART's form asks for the rate first and offers to measure it next, and measuring reads a line whose rate was typed wrong", async ({ page }) => {
  const view = await open(page, `src=${UART}`);
  const form = await pickToAdd(view, "uart", "UART");
  await expect(form.locator(".settings label").nth(0)).toHaveText("Baud rate");
  await expect(form.locator(".settings label").nth(1)).toHaveText("Measure the baud rate");
  await expect(form.getByRole("textbox", { name: "Baud rate", exact: true })).toHaveValue("115200");
  await form.getByRole("combobox", { name: "UART: line", exact: true }).selectOption("TX");
  await edit(view, "UART", { "Baud rate": "9600", "Measure the baud rate": true });
  await expect.poll(() => settings(view)).toMatchObject({ baud: 9600, measure: true });
  await settled(view);
  await expect(await headingOf(view, `uart/rate/${FIRST}`)).toHaveText("115,200 baud, measured");
  await expect(await headingOf(view, `uart/byte/${FIRST}`)).toHaveText("0x68 'h'");
});

test("a UART's list reads as the text it sent, a line at each newline", async ({ page }) => {
  const view = await open(page, `src=${UART}`);
  await addDecoder(view, "uart", "UART", { "UART: line": "TX" });
  await settled(view);
  await expect(await textLines(view, "uart")).toHaveText(lined(SENT.TX));
});

test("MEM-AP's text is of the whole recording whatever the window, and a character pressed selects its item", async ({ page }) => {
  // swd-long's whole recording: MEM-AP reads 0, then 0x9e3779b1, a word every 12 µs.
  const view = await open(page, "src=fixtures/swd-long.tickwave");
  const form = await pickToAdd(view, "mem", "SWD, ADIv5, MEM-AP");
  await press(form, "Put it on").click();
  await expect(row(view, "MEM-AP")).toBeVisible();
  await settled(view);
  const mem = (await decoders(view)).at(-1)![0];
  const lines = await textLines(view, mem, "lines");
  await expect(lines.first()).toHaveText(/^\\x00\\x00\\x00\\x00\\xb1y7\\x9e/);
  // Read into and the window moved, the lines and where the reader is in them stay: with all of them
  // there, as a list with a line or two has nowhere to scroll.
  await expect(count(view)).toHaveText(/^all /, { timeout: 20_000 });
  const box = view.locator('[part~="list-rows"]');
  await box.evaluate((l) => void (l.scrollTop = 5));
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(24_000_000, 48_000_000));
  await settled(view);
  await page.waitForTimeout(700);
  await expect(lines.first()).toHaveText(/^\\x00\\x00\\x00\\x00\\xb1y7\\x9e/);
  expect(await box.evaluate((l) => l.scrollTop)).toBe(5);
  await inHead(view, "as-text").click();
  await rows(view).first().locator(".char").first().click();
  await expect(details(view).locator(".heading")).toHaveText(/^\S/);
  await expect.poll(async () => (await selected(view))?.analysis).toBe(mem);
});

test("a character whose parity is wrong is underlined in the text, its row marked, and the copied text says so", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { copied: string[] };
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void w.copied.push(t) } });
  });
  const view = await open(page, `src=${UART}&style=${encodeURIComponent("--attention-ink: rgb(230, 0, 0)")}`);
  const form = await pickToAdd(view, "uart", "UART");
  await form.getByRole("combobox", { name: "UART: line", exact: true }).selectOption("TX");
  await form.getByRole("combobox", { name: "Parity bit", exact: true }).selectOption("even");
  await edit(view, "UART", { "Data bits": "7" });
  await settled(view);
  // Each byte sent has 8 data bits, the last low, which reads as the parity bit here. A return in
  // doubt shows, where one before a newline is dropped.
  const lines = await textLines(view, "uart");
  await expect(lines).toHaveText([/^hello from TX\\r\\n/, /^\\tand a tab\\r\\n/]);
  const odd = (c: string) => [...c.charCodeAt(0).toString(2)].filter((b) => b === "1").length % 2 === 1;
  const line = rows(view).first();
  const attention = "rgb(230, 0, 0)";
  await expect(line.locator(".mark")).toHaveText("!");
  await expect(line.locator(".mark")).toHaveCSS("color", attention);
  await inHead(view, "copy").click();
  const copied = () => page.evaluate(() => (window as unknown as { copied: string[] }).copied.at(-1) ?? "");
  await expect.poll(copied).toMatch(/\thello from TX\\r\\n\t!\n/);
  await inHead(view, "as-text").click();
  await expect(line.locator(".char.doubted")).toHaveCount([..."hello from TX"].filter(odd).length + 1);
  await expect(line.locator(".char.doubted").first()).toHaveCSS("color", attention);
  await expect(line.locator(".char:not(.doubted)").first()).not.toHaveCSS("color", attention);
});

test("the preset of a UART's two directions adds a track for each, TX and RX, each reading the channel of its name", async ({ page }) => {
  const view = await open(page, `src=${UART}`);
  const form = await pickToAdd(view, "uart", "UART, both directions");
  for (const c of ["TX", "RX"]) await expect(form.getByRole("combobox", { name: `UART ${c}: line`, exact: true })).toHaveValue(c);
  await press(form, "Put it on").click();
  for (const c of ["TX", "RX"]) await expect(row(view, `UART ${c}`)).toBeVisible();
  await settled(view);
  const ids = (await decoders(view)).map(([id]) => id);
  for (const [k, c] of (["TX", "RX"] as const).entries()) await expect(await textLines(view, ids[k])).toHaveText(lined(SENT[c]));
});

test("I2C is added on the channels named SCL and SDA, and its transfer shows what was addressed and moved", async ({ page }) => {
  const view = await open(page, `src=${I2C}`);
  const form = await pickToAdd(view, "i2c", "I2C");
  for (const c of ["SCL", "SDA"]) await expect(form.getByRole("combobox", { name: `I2C: ${c}`, exact: true })).toHaveValue(c);
  await press(form, "Put it on").click();
  await settled(view);
  await expect(await headingOf(view, `i2c/transfer/${I2C_START}`)).toHaveText("Write 0x50, 1 byte: 0x00");
});

for (const lines of [4, 8] as const) {
  test(`SPI on ${lines} data lines starts on the channels there, and waits for each that the lines chosen need`, async ({ page }) => {
    const view = await open(page, `src=${SPI[lines]}`);
    const form = await pickToAdd(view, "spi", "SPI");
    const called = ["MOSI, IO0", "MISO, IO1", ...Array.from({ length: lines - 2 }, (_, k) => `IO${k + 2}`)];
    const port = (name: string) => form.getByRole("combobox", { name: `SPI: ${name}`, exact: true });
    const ports = form.getByRole("combobox", { name: /^SPI: (MOSI|MISO|IO)/ });
    const put = press(form, "Put it on");
    const count = form.getByRole("combobox", { name: "Data lines", exact: true });
    await expect(count).toHaveValue(String(lines));
    await expect(ports).toHaveCount(lines);
    for (const [k, name] of called.entries()) await expect(port(name)).toHaveValue(`IO${k}`);
    await expect(put).toBeEnabled();

    // A row whose channel is taken away stays, the last ones' too.
    for (const name of called.slice(lines / 2).reverse()) await port(name).selectOption("");
    await expect(ports).toHaveCount(lines);
    await expect(count).toHaveValue(String(lines));
    await expect(put).toBeDisabled();

    // On two, the others give up their channels, and one of the two may be left out.
    await count.selectOption("2");
    await expect(ports).toHaveCount(2);
    await port("MISO, IO1").selectOption("");
    await expect(put).toBeEnabled();
    await port("MOSI, IO0").selectOption("");
    await expect(form.locator(".lacks")).toHaveText("Data lines needs a channel for MOSI or MISO");
    await expect(put).toBeDisabled();

    // On all of them, each is needed, and the form says which has none.
    await count.selectOption(String(lines));
    await expect(ports).toHaveCount(lines);
    for (const [k, name] of called.slice(0, -1).entries()) await port(name).selectOption(`IO${k}`);
    await expect(form.locator(".lacks")).toHaveText(`Data lines takes 2, 4 or 8 lines: for ${lines}, IO${lines - 1} needs a channel`);
    await expect(put).toBeDisabled();
    await port(called.at(-1)!).selectOption(`IO${lines - 1}`);
    await expect(form.locator(".lacks")).toHaveCount(0);
    await put.click();
    await settled(view);
    await expect(await headingOf(view, `spi/transaction/${SPI_START}`)).toHaveText("0x9F, 4 bytes");
    // The text read on one line is MISO's, and what came on all of them is a text of its own.
    for (const of of ["lines of miso", "lines of wide"]) await expect((await textLines(view, "spi", of)).first()).toContainText("hello from flash\\n");
  });
}

test("an SPI bus changed to two data lines decodes as two again", async ({ page }) => {
  const view = await open(page, `src=${SPI[4]}`);
  await addDecoder(view, "spi", "SPI");
  await settled(view);
  await row(view, "SPI").click();
  const form = dialog(view);
  await form.getByRole("combobox", { name: "Data lines", exact: true }).selectOption("2");
  await press(form, "Shut").click();
  await settled(view);
  await row(view, "SPI").click();
  await expect(form.getByRole("combobox", { name: "Data lines", exact: true })).toHaveValue("2");
  await expect(form.getByRole("combobox", { name: "SPI: MISO, IO1", exact: true })).toHaveValue("IO1");
});

test("a press on a button of the form does what it says, though it also takes a value typed", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const form = dialog(view);
  /** `name` pressed with a setting just typed, and let go once the decode has it. */
  const pressed = async (cycles: number, name: string) => {
    await row(view, "SWD").click();
    await form.getByRole("textbox", { name: "Turnaround cycles", exact: true }).fill(String(cycles));
    const at = (await press(form, name).boundingBox())!;
    await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2);
    await page.mouse.down();
    await expect.poll(() => settings(view)).toMatchObject({ turnaround: cycles });
    await settled(view);
    await page.mouse.up();
  };
  await pressed(2, "Shut");
  await expect(form).toBeHidden();
  await pressed(1, "Take it off");
  await expect(row(view, "SWD")).toHaveCount(0);
});
