// A decoded view's decoders, configured in its decoder dialog, on e2e/pages/view.html: each action
// a reader takes there, from the toolbar's ⋯ and a track's name, grip and ⋯, what it does to the
// decode and to `decoders`, `tickwave-recipe`, and the controls holding their places; the window a
// change decodes ahead of the pass; and the Open page's editor taking the tables into the sidecar's
// text. On the fixtures scripts/generate.ts writes with the CLI.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { hold, holdable, letGo } from "./held-decode.ts";
import { fromMenu, menuItems, pickerButton, pickerField, pickerOptions } from "./menus.ts";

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
/** A UART's two lines at 115,200 baud, and what each sent as the Text tab writes it. */
const UART = "fixtures/uart.tickwave";
const SENT = { TX: ["hello from TX\\n", "\\tand a tab\\n"], RX: ["ok?go on\\n"] };
/** The first start bit on its TX, which cites the first byte and the rate from there on. */
const FIRST = 100_000;
/** An I2C bus: a memory's text read once its place is written, from this START on. */
const I2C = "fixtures/i2c.tickwave";
const I2C_START = 100_000;
const SITE = "/dist/site/";

test.skip(![RECORD, LONG, UART, I2C, "dist/site/open.html"].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it, and the site built");

/** Opens a view, counting each `tickwave-recipe` it fires with its recipe. Its panel opens under
 * the plot, as these tests measure it. */
async function open(page: Page, query: string): Promise<Locator> {
  await page.addInitScript(() => {
    const w = window as unknown as { recipes: string[] };
    w.recipes = [];
    document.addEventListener("DOMContentLoaded", () =>
      document.querySelector("#v")!.addEventListener("tickwave-recipe", (e) => w.recipes.push((e as CustomEvent<{ recipe: string }>).detail.recipe)),
    );
  });
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  await view.evaluate((v) => (v as HTMLElement).style.setProperty("--tickwave-panel-beside", "none"));
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
  await settled(view);
  return view;
}

const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** The decoder dialog. */
const dialog = (view: Locator) => view.locator("dialog.decoder-dialog");

/** The toolbar's "Add decoder…": the dialog on the list of what can be added. The toolbar at the
 * screen's top first, so its menu opens on screen under it. */
async function openAdd(view: Locator): Promise<Locator> {
  await view.locator('[part~="toolbar-menu-button"]').evaluate((b) => b.scrollIntoView({ block: "start" }));
  await fromMenu(view, "toolbar", "Add decoder…");
  const d = dialog(view);
  await expect(d.locator("input.find")).toBeFocused();
  return d;
}

/** The add list's options. */
const options = (d: Locator) => d.locator("[role=option]");

/** The dialog's add list, opened where it isn't, filtered by `typed`, and the option `label` names
 * taken: its form opens in the dialog. */
async function pickToAdd(view: Locator, typed: string, label: string): Promise<Locator> {
  const d = (await dialog(view).locator("input.find").isVisible()) ? dialog(view) : await openAdd(view);
  await d.locator("input.find").fill(typed);
  await options(d).filter({ has: view.page().locator(".label", { hasText: new RegExp(`^${escaped(label)}$`) }) }).first().click();
  await expect(d.getByRole("button", { name: "Save", exact: true })).toBeVisible();
  return d;
}

/** Adds `label` from "Add decoder…", its ports as its form starts them but those `ports` names,
 * and saves it: one change. */
async function addDecoder(view: Locator, typed: string, label: string, ports: Record<string, string> = {}): Promise<void> {
  const form = await pickToAdd(view, typed, label);
  for (const [name, channel] of Object.entries(ports)) await form.getByRole("combobox", { name, exact: true }).selectOption(channel);
  await form.getByRole("button", { name: "Save", exact: true }).click();
}

/** Analysis `label`'s name in the names column, which opens its decoder dialog. */
const row = (view: Locator, label: string) => view.locator(".track-name > button.name").and(view.getByRole("button", { name: label, exact: true }));

/** Opens analysis `label`'s dialog, sets `values` in it, a whole number, time or list's row typed
 * and a flag ticked or not, and its ports `ports` names; and saves them as one change. */
async function edit(view: Locator, label: string, values: Record<string, string | boolean>, ports: Record<string, string> = {}): Promise<void> {
  const form = dialog(view);
  if (!(await form.isVisible())) await row(view, label).click();
  for (const [name, channel] of Object.entries(ports)) await form.getByRole("combobox", { name, exact: true }).selectOption(channel);
  for (const [name, v] of Object.entries(values)) {
    if (typeof v === "boolean") await form.getByRole("checkbox", { name, exact: true }).setChecked(v);
    else await form.getByRole("textbox", { name, exact: true }).fill(v);
  }
  await form.getByRole("button", { name: "Save", exact: true }).click();
}

/** Track `label`'s ⋯ menu, opened from its name: the item `item` taken. */
async function fromTrackMenu(view: Locator, label: string, item: string): Promise<void> {
  await row(view, label).focus();
  await view.getByRole("button", { name: `More for ${label}`, exact: true }).click();
  await menuItems(view, "track").filter({ visible: true }).getByText(item, { exact: true }).click();
}

/** "Use the recording's settings", or "Use my settings", from the toolbar's ⋯. */
const useRecording = (view: Locator) => fromMenu(view, "toolbar", /^Use (the recording's|my) settings$/);

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const decoders = (view: Locator) => view.evaluate((v) => (v as unknown as { decoders: { id: string; from: string }[] }).decoders.map((d) => [d.id, d.from]));
const settings = (view: Locator, k = 0) => view.evaluate((v, k) => (v as unknown as { decoders: { settings: Record<string, unknown> }[] }).decoders[k]?.settings ?? null, k);
const recipes = (page: Page) => page.evaluate(() => (window as unknown as { recipes: string[] }).recipes);
const selected = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { analysis: string } | null }).selectedItem);

/** Clicks the tracks at tick `t`, `dy` CSS pixels under the first track's first lane. */
async function clickTracks(page: Page, view: Locator, t: number, dy = 0): Promise<void> {
  const at = await view.evaluate(
    (v, [t, dy]) => {
      const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
      const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
      const [a, b] = [c.width * 0.4, c.width * 0.6];
      const [ta, tb] = [tickAt(a), tickAt(b)];
      const handles = [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part="row-handle"]')];
      return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + handles.at(-1)!.offsetTop + 16 + dy };
    },
    [t, dy] as const,
  );
  await page.mouse.click(at.x, at.y);
}

/** The panel opened as a reader opens it, an item selected; and the decoder dialog. */
async function tab(view: Locator): Promise<Locator> {
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), TRANSFER);
  await expect(view.locator(".panel")).toBeVisible();
  return dialog(view);
}

/** Where `l` is on screen: null while a redraw of the tab has it between elements. */
const box = async (l: Locator) => {
  const b = await l.boundingBox();
  return b && { x: Math.round(b.x), y: Math.round(b.y), width: Math.round(b.width) };
};

/** Where `l` is on screen, scrolled into the dialog's view: as often as a late answer drawing the
 * dialog again takes. */
async function placed(l: Locator): Promise<NonNullable<Awaited<ReturnType<typeof box>>>> {
  let at: Awaited<ReturnType<typeof box>> = null;
  await expect(async () => {
    await l.scrollIntoViewIfNeeded();
    at = await box(l);
    expect(at).not.toBeNull();
  }).toPass();
  return at!;
}

test("a decoder the reader added stays, with the panel and the selection, when a wider window reads more of the bundled sidecar, and the sidecar's alias keeps its place", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await tab(view);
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
  // The alias of a decoded transfer ends the hand-written file, after the clock note: its kind
  // comes next in the kinds a view steps through, which keep the sidecar's order.
  const kinds = await view.locator("select.kind option").evaluateAll((os) => os.map((o) => (o as HTMLOptionElement).value));
  expect(kinds.indexOf("transfer"), kinds.join(" ")).toBe(kinds.indexOf("clock") + 1);
  await expect(view.locator(".panel")).toBeVisible();
  expect(await selected(view)).toEqual(item);
});

/** A decoder added from the decoder dialog, by a click or a tap on its form's Save, with nothing on
 * the page after the view and the page, taller than the screen, scrolled to its end: the panel's
 * top on screen at every frame from just before the press until the change has decoded. */
async function addedAtTheEnd(page: Page, tap: boolean): Promise<number[]> {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&last&style=${encodeURIComponent("margin-top: 900px")}`);
  await tab(view);
  const fit = (await pickToAdd(view, "adi", "ADIv5 on SWD")).getByRole("button", { name: "Save", exact: true });
  await placed(fit);
  await page.evaluate(() => window.scrollTo(0, document.scrollingElement!.scrollHeight));
  await page.evaluate(() => new Promise(requestAnimationFrame));
  await view.evaluate((v) => {
    const w = window as unknown as { tops: number[] };
    w.tops = [];
    const panel = v.shadowRoot!.querySelector(".panel")!;
    const watch = () => {
      w.tops.push(Math.round(panel.getBoundingClientRect().top));
      requestAnimationFrame(watch);
    };
    watch();
  });
  if (tap) await fit.tap();
  else await fit.click();
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adiv5", "pass"],
  ]);
  await settled(view);
  await page.evaluate(() => new Promise(requestAnimationFrame));
  return page.evaluate(() => (window as unknown as { tops: number[] }).tops);
}

test("a decoder added with the view last on the page, scrolled to its end, leaves the panel where it was", async ({ page }) => {
  const tops = await addedAtTheEnd(page, false);
  expect(new Set(tops), JSON.stringify(tops)).toEqual(new Set([tops[0]]));
});

test.describe("at 390 on a touch screen", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a decoder added by a tap with the view last on the page, scrolled to its end, leaves the panel where it was", async ({ page }) => {
    const tops = await addedAtTheEnd(page, true);
    expect(new Set(tops), JSON.stringify(tops)).toEqual(new Set([tops[0]]));
  });
});

test("a setting typed, a flag ticked, a decoder added on SWD, a list's row typed and the decoder removed: each saved fires tickwave-recipe once, the dialog giving the focus back to the name that opened it, which stays where it was", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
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
  // A decoder reading SWD's transfers: the panel stays open.
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adiv5", "pass"],
  ]);
  await expect(view.locator(".panel")).toBeVisible();
  expect((await recipes(page)).length).toBe(3);
  // A list's row, typed in hex and saved with Enter, shows as typed.
  await row(view, "ADIv5").click();
  const ap0 = d.getByRole("textbox", { name: "APs' IDRs: AP 0" });
  await ap0.fill("0x2477_0011");
  await ap0.press("Enter");
  await expect.poll(() => settings(view, 1)).toMatchObject({ idr: [0x24770011] });
  await row(view, "ADIv5").click();
  await expect(d.getByRole("textbox", { name: "APs' IDRs: AP 0" })).toHaveValue("0x24770011");
  expect((await recipes(page)).length).toBe(4);
  // Junk is refused in the decoders' words: nothing changes, and the dialog stays with what was typed.
  const ap1 = d.getByRole("textbox", { name: "APs' IDRs: AP 1" });
  await ap1.fill("zz");
  await ap1.press("Enter");
  await expect(d.locator(".status")).toHaveText("Not done: APs' IDRs: At most 256 whole numbers, each from -1 to 0xFFFFFFFF.");
  await expect(d.getByRole("textbox", { name: "APs' IDRs: AP 1" })).toHaveValue("zz");
  await expect(d.getByRole("textbox", { name: "APs' IDRs: AP 1" })).toHaveAttribute("aria-invalid", "true");
  expect(await settings(view, 1)).toMatchObject({ idr: [0x24770011] });
  expect((await recipes(page)).length).toBe(4);
  await d.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(d).toBeHidden();
  await expect(row(view, "ADIv5")).toBeFocused();
  // Removed from its name's ⋯, and every decoder reading it with it.
  await row(view, "ADIv5").focus();
  await view.getByRole("button", { name: "More for ADIv5", exact: true }).click();
  await expect(menuItems(view, "track").filter({ visible: true }).last()).toHaveAttribute("title", "Remove ADIv5, and every decoder that reads it");
  await menuItems(view, "track").filter({ visible: true }).getByText("Remove", { exact: true }).click();
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  expect((await recipes(page)).length).toBe(5);
});

test("a wire decoder and a preset added through the dialog, Cancel and Escape closing it, a decimal typed, and the toolbar's menu putting the recording's settings back and the reader's again", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
  // A pick's form opens in the dialog, titled for what it adds; Cancel closes it, the focus back on
  // the ⋯ that opened it, and Escape too.
  const form = await pickToAdd(view, "swd", "SWD");
  await expect(form.locator(".title")).toHaveText("Add SWD");
  await expect(form.getByRole("combobox", { name: "SWD: SWCLK", exact: true })).toBeFocused();
  await form.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(d).toBeHidden();
  await expect(view.locator('[part~="toolbar-menu-button"]')).toBeFocused();
  await pickToAdd(view, "swd", "SWD");
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await expect(view.locator('[part~="toolbar-menu-button"]')).toBeFocused();
  // JTAG's TMS and TDI match no channel by name: Save waits for them.
  const jtag = await pickToAdd(view, "jtag", "JTAG");
  await expect(jtag.getByRole("button", { name: "Save", exact: true })).toBeDisabled();
  await jtag.getByRole("button", { name: "Cancel", exact: true }).click();
  // The clock's port matches no channel by name: it starts on SWCLK, with clearly the most edges.
  const clock = await pickToAdd(view, "clock", "Clock");
  await expect(clock.getByRole("combobox", { name: "Clock: clock" })).toHaveValue("SWCLK");
  await expect(clock.getByRole("button", { name: "Save", exact: true })).toBeEnabled();
  await clock.getByRole("combobox", { name: "Clock: clock" }).selectOption("SWDIO");
  await clock.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "record"],
    ["clock", "pass"],
  ]);
  await expect(d).toBeHidden();
  expect((await recipes(page)).at(-1)).toContain('clock = "SWDIO"');
  // A decimal with up to 2 places, typed; one with 3 is refused, by its label, with what it takes.
  await edit(view, "Clock", { "Group share, %": "0.125" });
  await expect(d.locator(".status")).toHaveText("Not done: Group share, %: A number from 0 to 100, with at most 2 decimal places.");
  await edit(view, "Clock", { "Group share, %": "0.5" });
  await expect.poll(() => settings(view, 1)).toMatchObject({ share: 0.5 });
  expect((await recipes(page)).at(-1)).toContain("share = 0.5");
  // A preset's stack, its ports on the channels of their names: its SWD is the one there, which
  // the rest of it reads. Its form has a section a decoder.
  const stack = await pickToAdd(view, "mem", "SWD, ADIv5, MEM-AP");
  await expect(stack.locator(".section")).toHaveText(["SWD", "ADIv5", "MEM-AP"]);
  await stack.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["clock", "pass"],
    ["adi", "pass"],
    ["mem", "pass"],
  ]);
  expect((await recipes(page)).at(-1)).toContain('analysis = "wire"');
  expect((await recipes(page)).length).toBe(3);
  // The tables back whole, the reader's kept; then the reader's back.
  const toolbar = () => menuItems(view, "toolbar").filter({ hasText: /^Use / });
  await view.locator('[part~="toolbar-menu-button"]').click();
  await expect(toolbar()).toHaveText(["Use the recording's settings"]);
  await page.keyboard.press("Escape");
  await useRecording(view);
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  await view.locator('[part~="toolbar-menu-button"]').click();
  await expect(toolbar()).toHaveText(["Use my settings"]);
  await page.keyboard.press("Escape");
  await useRecording(view);
  await expect.poll(() => decoders(view)).toHaveLength(4);
  expect((await recipes(page)).length).toBe(5);
});

test("a decoder change keeps the panel open on its tab, and the selection where its analysis stays bound; an analysis left out takes its selection with it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await tab(view);
  const on = (t: string) => expect(view.locator(`[role=tab][data-tab=${t}]`)).toHaveAttribute("aria-selected", "true");
  const cited = async () => (await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem))?.citation ?? null;
  const recipe = (r: string) => view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), r);
  await expect.poll(cited).toBe(TRANSFER);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await on("selected");
  expect(await cited()).toBe(TRANSFER);
  // An analysis added from the dialog, on SWD.
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await on("selected");
  expect(await cited()).toBe(TRANSFER);
  // One added by the page's recipe, with the List showing.
  const adiv5 = '[[decode]]\nid = "adiv5"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  const memAp = '[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adiv5" } }\n';
  await view.locator("[role=tab][data-tab=list]").click();
  await recipe(`${WIRE_TABLE}\n${adiv5}\n${memAp}`);
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await on("list");
  await expect(view.locator(".panel")).toBeVisible();
  expect(await cited()).toBe(TRANSFER);
  // Two left out, with Selected showing: it shows the selection still.
  await view.locator("[role=tab][data-tab=selected]").click();
  await recipe(WIRE_TABLE);
  await expect.poll(() => decoders(view)).toHaveLength(1);
  await on("selected");
  await expect(view.locator(".panel .heading")).toHaveText(READ_LABEL);
  expect(await cited()).toBe(TRANSFER);
  // An item of ADIv5's selected, then ADIv5 left out from its name's ⋯: the selection goes, the
  // panel stays.
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await settled(view);
  await view.locator("canvas").scrollIntoViewIfNeeded();
  let picked: { analysis: string } | null = null;
  for (let dy = 5 * 24; dy < 12 * 24 && picked?.analysis !== "adiv5"; dy += 8) {
    await clickTracks(page, view, 377_120_000, dy);
    picked = await selected(view);
  }
  expect(picked).toMatchObject({ analysis: "adiv5" });
  await fromTrackMenu(view, "ADIv5", "Remove");
  await expect.poll(() => decoders(view)).toHaveLength(1);
  await expect.poll(cited).toBeNull();
  await expect(view.locator(".panel")).toBeVisible();
});

/** The names the view's tracks draw, top down, from here on, and their rows' labels: each frame's,
 * as drawn last. */
async function trackNames(page: Page): Promise<void> {
  await page.addInitScript(() => {
    type Drawn = [string, number, number][];
    const w = window as unknown as { names: Drawn; drawing: Drawn; labels: Drawn; labelling: Drawn };
    [w.names, w.drawing, w.labels, w.labelling] = [[], [], [], []];
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, max?: number) {
      const width = Math.min(this.measureText(text).width, max ?? Infinity);
      // A track's name sits at the names column's left, 6 px in: its text, its line and how wide it
      // draws, in CSS px. A row's label ends at the column's right: its text, line and start.
      if (x === 6 && this.textAlign === "left") w.drawing.push([text, y, width]);
      else if (this.textAlign === "right") w.labelling.push([text, y, x - width]);
      return (fill as (...a: unknown[]) => void).call(this, text, x, y, max);
    };
    const frame = () => {
      if (w.drawing.length > 0) [w.names, w.drawing, w.labels, w.labelling] = [w.drawing, [], w.labelling, []];
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
}

const drawnNames = (page: Page) => page.evaluate(() => (window as unknown as { names: [string, number, number][] }).names.toSorted((a, b) => a[1] - b[1]).map(([t]) => t));

/** The label drawn on the line of the track name drawn as `name`, and where it starts, in CSS px. */
const rowLabel = (page: Page, name: string) =>
  page.evaluate((name) => {
    const w = window as unknown as { names: [string, number, number][]; labels: [string, number, number][] };
    const y = w.names.find(([t]) => t === name)?.[1];
    const label = w.labels.find(([, ly]) => ly === y);
    return label ? { text: label[0], left: label[2] } : null;
  }, name);

/** How wide the name drawn as `text` draws, in CSS px. */
const drawnWidth = (page: Page, text: string) => page.evaluate((text) => (window as unknown as { names: [string, number, number][] }).names.find(([t]) => t === text)?.[2] ?? null, text);

test("the add list offers a decoder on an analysis, and a stack, only while it can be added; the worker refuses one that is there already; a track added later sits under the one it reads", async ({ page }) => {
  await trackNames(page);
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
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
  await d.getByRole("button", { name: "Cancel", exact: true }).click();
  // SWD's sessions on SWD, then MEM-AP removed and added again: its track comes right under
  // ADIv5's, which it reads, above the sessions'.
  await addDecoder(view, "sessions", "SWD sessions on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(4);
  await fromTrackMenu(view, "MEM-AP", "Remove");
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await addDecoder(view, "mem", "MEM-AP on ADIv5");
  await expect.poll(() => decoders(view)).toHaveLength(4);
  expect((await decoders(view)).map(([id]) => id)).toEqual(["wire", "adiv5", "swd-sessions", "mem-ap"]);
  await settled(view);
  const names = ["SWD", "ADIv5", "MEM-AP", "SWD sessions"];
  await expect.poll(async () => (await drawnNames(page)).filter((n) => names.includes(n))).toEqual(names);
  // Each track's name a button, top down, as the tracks draw them.
  const buttons = await view.locator(".track-name").evaluateAll((es) =>
    es.map((e) => [e.querySelector("button.name")!.getAttribute("aria-label")!, (e as HTMLElement).offsetTop] as const).toSorted((a, b) => a[1] - b[1]).map(([n]) => n),
  );
  expect(buttons).toEqual(names);
});

test("the dialog says why only of a change it sent while open: opened again it says nothing, and Save with nothing changed closes it; the add list and a page's refused recipe leave it nothing to say", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = dialog(view);
  const status = d.locator(".status");
  const turnaround = () => d.getByRole("textbox", { name: "Turnaround cycles", exact: true });
  // Refused: the form stays open, saying why, the setting marked.
  await row(view, "SWD").click();
  await turnaround().fill("9");
  await d.getByRole("button", { name: "Save", exact: true }).click();
  await expect(status).toHaveText("Not done: Turnaround cycles: A whole number from 1 to 4.");
  await expect(turnaround()).toHaveAttribute("aria-invalid", "true");
  await d.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(d).toBeHidden();
  // Opened again: the setting as bound, and nothing refused.
  await row(view, "SWD").click();
  await expect(turnaround()).toHaveValue("1");
  await expect(status).toHaveText("");
  await expect(turnaround()).toHaveAttribute("aria-invalid", "false");
  // Save with nothing changed sends nothing, and closes it.
  await d.getByRole("button", { name: "Save", exact: true }).click();
  await expect(d).toBeHidden();
  // The add list sends nothing, so it has nothing refused to say.
  await openAdd(view);
  await expect(d).not.toContainText("Not done");
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  // A recipe the page sets, refused: the view's notice says why; the dialog, which sent nothing,
  // says nothing.
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${WIRE_TABLE}settings = { turnaround = 9 }\n`);
  await expect(view.locator('[part="notice"]')).toContainText("wire: setting turnaround does not take that value");
  await row(view, "SWD").click();
  await expect(turnaround()).toHaveValue("1");
  await expect(d).not.toContainText("Not done");
  expect(await recipes(page)).toEqual([]);
});

test("the add list ranks what is typed, its matched letters marked, the field staying where it is as the list shortens, and lists the picks made on the page first while nothing is typed; the keys move along it and Enter opens the form", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
  const labels = () => options(d).locator(".label").allTextContents();
  const field = d.locator("input.find");
  await openAdd(view);
  await expect.poll(async () => (await labels()).length).toBeGreaterThan(5);
  const all = await labels();
  const at = await field.boundingBox();
  // Typed: those that match, best first, the letters matched marked; the dialog shorter, its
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
  await expect(d.locator(".title")).toHaveText("Add JTAG");
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  // Nothing typed: the pick just made comes first, then the rest in their order.
  await openAdd(view);
  await expect.poll(labels).toEqual(["JTAG", ...all.filter((l) => l !== "JTAG")]);
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await expect(view.locator('[part~="toolbar-menu-button"]')).toBeFocused();
});

/** The names column's pixels drawn opaque enough to read, from x0 to the plot's left, over the
 * middle 4 px of lane `lane` of the track whose name is drawn at `y` (its first lane's text line). */
async function namesInked(view: Locator, x0: number, plotLeft: number, y: number, lane: number): Promise<number> {
  return view.evaluate(
    (v, [x0, plotLeft, y, lane]) => {
      const c = v.shadowRoot!.querySelector("canvas")!;
      const s = c.width / c.getBoundingClientRect().width;
      const top = y - 16 + lane * 24 + 10;
      const d = c.getContext("2d")!.getImageData(Math.round(x0 * s), Math.round(top * s), Math.round((plotLeft - x0) * s), Math.round(4 * s)).data;
      let n = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i] > 40) n++;
      return n;
    },
    [x0, plotLeft, y, lane] as const,
  );
}

test("a row of more than one lane is bracketed in the names column down its lanes, so a lane under its name reads as its; a row of one lane is not", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { names: [string, number][] };
    w.names = [];
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, ...rest: number[]) {
      if (x === 6 && this.textAlign === "left" && !w.names.some(([t]) => t === text)) w.names.push([text, y]);
      return (fill as (...a: unknown[]) => void).call(this, text, x, y, ...rest);
    };
  });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const adi = '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  const sessions = '[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${WIRE_TABLE}\n${adi}\n${sessions}`);
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await settled(view);
  const at = async (name: string) => (await page.evaluate(() => (window as unknown as { names: [string, number][] }).names)).find(([t]) => t === name)?.[1];
  await expect.poll(() => at("SWD sessions")).toBeDefined();
  const [swd, adiv5, groups] = [(await at("SWD"))!, (await at("ADIv5"))!, (await at("SWD sessions"))!];
  const plotLeft = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    const [a, b] = [c.width * 0.4, c.width * 0.6];
    return a + ((t - tickAt(a)) / (tickAt(b) - tickAt(a))) * (b - a);
  }, READ.start);
  // ADIv5's one row takes two lanes, as two AP reads may overlap; the sessions' groups take lanes
  // 1 to 3 and their data 5 to 7. Each lane past a row's first has ink in the names column.
  const further = [["ADIv5", adiv5, 1], ["SWD sessions", groups, 2], ["SWD sessions", groups, 3], ["SWD sessions", groups, 6], ["SWD sessions", groups, 7]] as const;
  for (const [name, y, lane] of further) expect(await namesInked(view, 0, plotLeft, y, lane), `${name}'s lane ${lane}`).toBeGreaterThan(0);
  // SWD's rows and the sessions' own and transfers' rows are a lane each: no bracket beside the plot.
  const single = [["SWD", swd, 0], ["SWD", swd, 1], ["SWD", swd, 3], ["SWD sessions", groups, 0], ["SWD sessions", groups, 4]] as const;
  for (const [name, y, lane] of single) expect(await namesInked(view, plotLeft - 5, plotLeft, y, lane), `${name}'s lane ${lane}`).toBe(0);
});

for (const width of [1280, 390, 320]) {
  test(`at ${width}, the dialog lies inside the viewport, 16 px in from either side, and a stack's form taller than it scrolls inside it, the page neither scrolling nor touched`, async ({ page }) => {
    await page.setViewportSize({ width, height: 420 });
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
    const d = dialog(view);
    const toolbar = view.locator('[part~="toolbar-menu-button"]');
    for (const [typed, label] of [
      ["swd", "SWD"],
      ["mem", "SWD, ADIv5, MEM-AP"],
    ]) {
      await toolbar.evaluate((b) => b.scrollIntoView({ block: "start" }));
      const page0 = await page.evaluate(() => [scrollY, document.documentElement.getAttribute("style"), document.body.getAttribute("style")]);
      await fromMenu(view, "toolbar", "Add decoder…");
      await pickToAdd(view, typed, label);
      const at = await d.evaluate((e) => {
        const r = e.getBoundingClientRect();
        const style = getComputedStyle(e);
        // A form taller than it, which the reader scrolls: a scroller, not a clip.
        const scroller = ["auto", "scroll"].includes(style.overflowY);
        return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, scrolls: scroller && e.scrollHeight > e.clientHeight, contain: style.overscrollBehaviorY };
      });
      expect(at.left).toBeGreaterThanOrEqual(16);
      expect(at.right).toBeLessThanOrEqual(width - 16);
      expect(at.top).toBeGreaterThanOrEqual(0);
      expect(at.bottom).toBeLessThanOrEqual(420);
      expect(at.contain).toBe("contain");
      if (label !== "SWD") expect(at.scrolls, "the stack's form scrolls inside it").toBe(true);
      expect(await page.evaluate(() => [scrollY, document.documentElement.getAttribute("style"), document.body.getAttribute("style")])).toEqual(page0);
      await page.keyboard.press("Escape");
      await expect(d).toBeHidden();
    }
  });
}

for (const [width, over] of [
  [320, true],
  [390, false],
  [1280, false],
] as const) {
  test(`at ${width}, a form's port dropdowns show each channel's name and edges whole, each label ${over ? "over" : "beside"} its dropdown`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
    const d = await pickToAdd(view, "swd", "SWD");
    const ports = await d.evaluate((dialog) =>
      [...dialog.querySelectorAll<HTMLSelectElement>(".grid select")].map((s) => {
        // As wide as its widest option needs: a copy with nothing to fit into.
        const copy = s.cloneNode(true) as HTMLSelectElement;
        copy.style.cssText = "position: absolute; visibility: hidden; max-width: none";
        dialog.append(copy);
        const whole = copy.getBoundingClientRect().width;
        copy.remove();
        const [r, label] = [s.getBoundingClientRect(), s.previousElementSibling!.getBoundingClientRect()];
        return { name: s.getAttribute("aria-label"), width: r.width, whole, over: label.bottom <= r.top + 0.5, beside: label.right <= r.left && label.top < r.bottom };
      }),
    );
    expect(ports.map((p) => p.name)).toEqual(["SWD: SWCLK", "SWD: SWDIO"]);
    for (const p of ports) {
      expect(p.width, `${p.name}: its widest option whole`).toBeGreaterThanOrEqual(p.whole - 0.5);
      expect([p.over, p.beside], `${p.name}: its label over it, beside it`).toEqual([over, !over]);
    }
  });
}

test("a wire port's dropdown names each channel as the view's names show it, and binds the port to the channel's own name", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
  await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { SWCLK: "CLOCK", SWDIO: "DATA" }));
  await row(view, "SWD").click();
  const port = d.getByRole("combobox", { name: "SWD: SWCLK", exact: true });
  await expect(port).toHaveValue("SWCLK");
  const said = () => port.locator("option").evaluateAll((os) => os.map((o) => [(o as HTMLOptionElement).value, (o as HTMLOptionElement).text]));
  await expect.poll(said).toEqual([
    ["", "none"],
    ["SWCLK", expect.stringMatching(/^CLOCK \(/)],
    ["SWDIO", expect.stringMatching(/^DATA \(/)],
  ]);
  // Renamed while the dialog shows: it follows.
  await view.evaluate((v) => ((v as unknown as { names: Record<string, string> }).names = { SWCLK: "TCK" }));
  await expect.poll(said).toEqual([
    ["", "none"],
    ["SWCLK", expect.stringMatching(/^TCK \(/)],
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

test("with two ports on one channel, the dialog says why nothing decodes by the name the view's names show the channel under, and follows a rename", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
  const names = (n: Record<string, string>) => view.evaluate((v, n) => ((v as unknown as { names: Record<string, string> }).names = n), n);
  await names({ SWCLK: "CLOCK", SWDIO: "DATA" });
  await edit(view, "SWD", {}, { "SWD: SWCLK": "SWDIO" });
  await expect.poll(() => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe ?? "")).toContain('SWCLK = "SWDIO"');
  await row(view, "SWD").click();
  const said = d.locator("[data-pass]");
  await expect(said).toHaveText("SWCLK and SWDIO are on the same channel, DATA.");
  // Renamed while the dialog shows: the words follow, as the port's dropdown does.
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
  await expect(d.locator(".title")).toHaveText("Add Clock");
  await page.keyboard.press("Escape");
  // The List's kinds, a list of the panel's.
  await view.getByRole("button", { name: "Panel", exact: true }).click();
  await view.getByRole("tab", { name: "List" }).click();
  await pickerButton(view, "list").click();
  await expect(pickerOptions(view, "list").first()).toBeVisible();
  await typed(pickerField(view, "list"), "transfer");
  await expect(pickerOptions(view, "list").first()).toHaveText(/^transfer$/);
  // Escape right behind it closes the list, and the choice still counts.
  await typed(pickerField(view, "list"), "transfer", "Escape");
  await expect(pickerOptions(view, "list").first()).toBeHidden();
  await pickerButton(view, "list").click();
  await pickerField(view, "list").fill("transfer");
  await expect(pickerOptions(view, "list").first()).toHaveText(/^✓transfer$/);
});

test("a wire port's dropdown in its analysis's dialog puts it on another channel, firing tickwave-recipe once saved, and back; the name stays where it was; on the other port's channel, the dialog says why nothing decodes", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
  const recipe = () => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe ?? "");
  const swd = row(view, "SWD");
  const at = await box(swd);
  await swd.click();
  await expect(d.getByRole("combobox", { name: "SWD: SWCLK" })).toHaveValue("SWCLK");
  await expect(d.getByRole("combobox", { name: "SWD: SWCLK" })).toBeFocused();
  const fired = (await recipes(page)).length;
  await edit(view, "SWD", {}, { "SWD: SWCLK": "SWDIO" });
  await expect.poll(recipe).toContain('SWCLK = "SWDIO"');
  expect((await recipes(page)).length).toBe(fired + 1);
  await expect.poll(() => box(swd)).toEqual(at);
  // Bound afresh, its name drawn again: the focus on it still.
  await expect(swd).toBeFocused();
  // Both ports on SWDIO: nothing decodes, and the dialog says why.
  await swd.click();
  const said = d.locator("[data-pass]");
  await expect(said).toHaveText("SWCLK and SWDIO are on the same channel, SWDIO.");
  await edit(view, "SWD", {}, { "SWD: SWCLK": "SWCLK" });
  await expect.poll(recipe).toContain('SWCLK = "SWCLK"');
  expect(await decoders(view)).toHaveLength(1);
  await swd.click();
  await expect(said).toHaveText(/^decoded: [\d,]+ items$/);
});

test("each setting in the dialog shows what it does and its default beside it, and where it differs from the recording's tables, their value; the decoder and the record in plain words, the worker's on hover", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
  await row(view, "SWD").click();
  const lines = d.locator(".quiet.line");
  await expect(lines.first()).toHaveText("swd decoder, version 1");
  await expect(lines.first()).toHaveAttribute("title", "swd 1");
  await expect(lines.nth(1)).toHaveText("From the recording's decode record.");
  await expect(lines.nth(1)).toHaveAttribute("title", "From the recording's decode record.\ndecode record: in use");
  const turnaround = d.locator(".setting").filter({ has: page.getByRole("textbox", { name: "Turnaround cycles", exact: true }) });
  await expect(turnaround.locator(".about")).toHaveText(/./);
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
  // Reset puts every setting at its default, saved as one change.
  await d.getByRole("button", { name: "Reset", exact: true }).click();
  await expect(d.getByRole("checkbox", { name: "Overrun detection", exact: true })).not.toBeChecked();
  await d.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: false, turnaround: 1 });
});

test("a double click on an option of the add list opens its form once and adds nothing", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const d = await tab(view);
  const ids = async () => (await decoders(view)).map(([id]) => id);
  await openAdd(view);
  await d.locator("input.find").fill("adi");
  const option = options(d).first();
  await expect(option.locator(".label")).toHaveText("ADIv5 on SWD");
  await option.dblclick();
  await expect(d.locator(".title")).toHaveText("Add ADIv5 on SWD");
  await page.waitForTimeout(800);
  await settled(view);
  expect(await ids()).toEqual(["wire"]);
  await expect(d).toBeVisible();
});

test("on a recording with no decode tables, Panel says where to add a decoder; a changed setting is marked as differing from its decoder's default, and the menu offers no recording's settings, which it hasn't", async ({ page }) => {
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  await view.locator(".toolbar button.panel-open").click();
  await expect(view.locator(".panel .note")).toHaveText("Nothing decoded yet: add a decoder with Add decoder… in the ⋯ menu beside Panel.");
  const d = dialog(view);
  const recording = () => menuItems(view, "toolbar").filter({ hasText: /^Use / });
  await addDecoder(view, "mem", "SWD, ADIv5, MEM-AP");
  await expect.poll(async () => (await decoders(view)).map(([id]) => id)).toHaveLength(3);
  await view.locator('[part~="toolbar-menu-button"]').click();
  await expect(recording()).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await row(view, "SWD").click();
  await expect(d.locator(".recorded")).toHaveCount(0);
  await expect(d.locator("label.differs")).toHaveCount(0);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await row(view, "SWD").click();
  await expect(d.locator("label.differs")).toHaveText(["Turnaround cycles"]);
  await expect(d.locator(".recorded")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await view.locator('[part~="toolbar-menu-button"]').click();
  await expect(recording()).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  expect(await decoders(view)).toHaveLength(3);
});

test("an item its track marks says why in the panel, and the Kinds list's choice of such items says what it shows", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=378800000%20379100000`);
  const adi = '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n';
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), `${WIRE_TABLE}\n${adi}`);
  await expect.poll(() => decoders(view)).toHaveLength(2);
  // An AP read whose value the decode couldn't know.
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "adi/ap-read/378858521"));
  await expect(view.locator(".panel .heading")).toHaveText("AP read 0x00 0x00080027");
  await expect(view.locator(".panel .marked")).toHaveText(/^Marked on its track: .+\.$/);
  await view.locator("[role=tab][data-tab=list]").click();
  await pickerButton(view, "list").click();
  const marked = pickerOptions(view, "list").filter({ has: page.locator(".label", { hasText: /^marked only$/ }) });
  await expect(marked.locator(".aside")).toHaveText("items marked on their tracks");
  await expect(marked.locator(".aside")).toBeVisible();
  await page.keyboard.press("Escape");
  // An item no track marks says nothing of it.
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), TRANSFER);
  await view.locator("[role=tab][data-tab=selected]").click();
  await expect(view.locator(".panel .heading")).toHaveText(READ_LABEL);
  await expect(view.locator(".panel .marked")).toHaveCount(0);
});

test("an item of a decoder the dialog added selects when clicked on its track, the panel on Selected; the List stays on a click", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await tab(view);
  const on = (t: string) => expect(view.locator(`[role=tab][data-tab=${t}]`)).toHaveAttribute("aria-selected", "true");
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await settled(view);
  await view.locator("canvas").scrollIntoViewIfNeeded();
  // SWD's track and its parts row, then ADIv5's: down until a box of ADIv5's is under the pointer.
  let picked: { analysis: string } | null = null;
  for (let dy = 5 * 24; dy < 12 * 24 && picked?.analysis !== "adiv5"; dy += 8) {
    await clickTracks(page, view, 377_120_000, dy);
    picked = await selected(view);
  }
  expect(picked).toMatchObject({ analysis: "adiv5", label: "DP read DPIDR 0x6BA02477" });
  await on("selected");
  await expect(view.locator(".panel .heading")).toHaveText("DP read DPIDR 0x6BA02477");
  // The List follows the selection: a click on SWD's transfer leaves it showing.
  await view.locator("[role=tab][data-tab=list]").click();
  await clickTracks(page, view, 377_120_000);
  await expect.poll(async () => (await selected(view))?.analysis).toBe("wire");
  await on("list");
});

test("a change from the dialog decodes the window at once, pale and dashed until the pass passes it; set back, the record gives it again with no pass", async ({ page }) => {
  const view = await open(page, `src=${LONG}&window=${END.start}%20${END.end}`);
  await clickTracks(page, view, (END.start + END.end) / 2);
  await expect.poll(() => selected(view)).not.toBeNull();
  const d = dialog(view);
  // SWD's dialog: the sidecar's three aliases of its items, a line each for the citation and where
  // it stands.
  await row(view, "SWD").click();
  await expect(d.locator(".section", { hasText: "Cited" })).toBeVisible();
  await expect(d.locator(".section ~ .figures.line")).toHaveCount(3);
  // Each frame from here: pixels in the transfers row drawn whole and drawn pale.
  await view.evaluate((v) => {
    const w = window as unknown as { frames: number[][]; sampling: boolean };
    [w.frames, w.sampling] = [[], true];
    const c = v.shadowRoot!.querySelector("canvas")!;
    const ctx = c.getContext("2d")!;
    const s = c.width / c.getBoundingClientRect().width;
    const sample = () => {
      const h = c.getBoundingClientRect().height;
      const x0 = Math.round(120 * s);
      const d = ctx.getImageData(x0, Math.round((h - 26 - 124 + 4) * s), c.width - x0, Math.round(24 * s)).data;
      let [whole, pale] = [0, 0];
      for (let i = 3; i < d.length; i += 4) {
        if (d[i] > 200) whole++;
        else if (d[i] > 40 && d[i] < 130) pale++;
      }
      w.frames.push([whole, pale]);
      if (w.sampling) requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
  });
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  // The worker's words, on hover, end with how far the pass has come.
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLElement>('[part="record-line"]')!.title), { timeout: 20_000 }).toMatch(/decoded$/);
  await settled(view);
  await page.waitForTimeout(200);
  const frames = await page.evaluate(() => {
    const w = window as unknown as { frames: number[][]; sampling: boolean };
    w.sampling = false;
    return w.frames;
  });
  expect(frames[0][0]).toBeGreaterThan(0);
  const provisional = frames.findIndex(([whole, pale]) => whole === 0 && pale > 0);
  expect(provisional, JSON.stringify(frames.slice(0, 40))).toBeGreaterThan(0);
  expect(frames.at(-1)![0], JSON.stringify(frames.at(-1))).toBeGreaterThan(0);
  // The pass has finished: the dialog says so, with its count.
  await row(view, "SWD").click();
  await expect(d.locator("[data-pass]")).toHaveText(/^decoded: [\d,]+ items$/);
  // Set back: the record gives the chain whole again, no pass runs, and the line keeps its room.
  await edit(view, "SWD", { "Turnaround cycles": "1" });
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  const line = view.locator('[part="record-line"]');
  await expect(line).toHaveCSS("visibility", "hidden");
  expect(await line.evaluate((l) => (l as HTMLElement).hidden)).toBe(false);
});

test("the keys: a track's name, focused, shows its grip and its ⋯ over its row; Enter opens its dialog, the focus on its first control, Escape closes it, the focus back on the name, brought into sight where the page has scrolled; Tab goes on to the grip, then the ⋯, as they sit", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const name = row(view, "SWD");
  const box = name.locator("..");
  const grip = box.locator(".track-grip");
  const more = box.locator(".menu-button");
  await expect(grip).toBeHidden();
  await expect(more).toBeHidden();
  await name.focus();
  await expect(grip).toBeVisible();
  await expect(more).toBeVisible();
  await expect(name).toHaveAttribute("title", "SWD: its ports and settings");
  await page.keyboard.press("Enter");
  const d = dialog(view);
  await expect(d).toBeVisible();
  await expect(d.getByRole("combobox", { name: "SWD: SWCLK" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(d).toBeHidden();
  await expect(name).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(grip).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(more).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Shift+Tab");
  await expect(name).toBeFocused();
  // The page scrolled under the dialog, the name out of sight: closing brings it back into sight.
  await page.evaluate(() => (document.body.style.paddingBottom = "4000px"));
  await name.click();
  await expect(d).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
  await expect(name).not.toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(name).toBeFocused();
  await expect(name).toBeInViewport();
});

test("Escape in the dialog closes a port's dropdown open in it first, the browser keeping that key from the page; the next closes the dialog", async ({ page, browserName }) => {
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

test("every key a track's controls and the dialog act on reaches the page's document, marked as taken; a key they leave reaches it unmarked", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  // As a page's own handler listens: on the document, after the view's.
  await page.evaluate(() => {
    const w = window as unknown as { keys: [string, boolean][] };
    w.keys = [];
    document.addEventListener("keydown", (e) => w.keys.push([e.key, e.defaultPrevented]));
  });
  const keys = () => page.evaluate(() => (window as unknown as { keys: [string, boolean][] }).keys.splice(0));
  const name = row(view, "SWD");
  const more = name.locator("..").locator(".menu-button");
  const grip = name.locator("..").locator(".track-grip");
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
  await more.focus();
  await page.keyboard.press("ArrowDown");
  await expect(more).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Escape");
  await expect(more).toHaveAttribute("aria-expanded", "false");
  await grip.focus();
  await page.keyboard.press("ArrowUp");
  expect(await keys()).toEqual([
    ["ArrowDown", true],
    ["ArrowDown", true],
    ["Escape", true],
    ["ArrowUp", true],
  ]);
});

test("a track moved from its ⋯, by its grip's keys and by a drag fires tickwave-recipe, its table moving in the recipe, and binds nothing again; the order alone offers the recording's settings, which put it back as moves", async ({ page }) => {
  // The sidecar with the clock on SWCLK beside SWD: two wire analyses.
  const two = OPEN_SIDECAR.replace(
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n',
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "SWCLK" }\n',
  );
  expect(two).toContain('id = "clock"');
  await page.route("**/fixtures/two.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: two }));
  const binds = await countBinds(page);
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/two.annotations.toml&window=${READ.start}%20${READ.end}`);
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["clock", "pass"],
  ]);
  const bound = await binds();
  expect(bound).toBeGreaterThan(0);
  const recipe = () => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe ?? "");
  const order = () =>
    view.locator(".track-name").evaluateAll((es) =>
      es.map((e) => [e.querySelector("button.name")!.getAttribute("aria-label")!, (e as HTMLElement).offsetTop] as const).toSorted((a, b) => a[1] - b[1]).map(([n]) => n),
    );
  const before = () => recipe().then((r) => r.indexOf('id = "clock"') < r.indexOf('id = "wire"'));
  const offered = async () => {
    await view.locator('[part~="toolbar-menu-button"]').click();
    const item = menuItems(view, "toolbar").filter({ hasText: /^Use / });
    const on = (await item.getAttribute("aria-disabled")) !== "true";
    await page.keyboard.press("Escape");
    return on;
  };
  // Each pass done, so one started again would show.
  const passed = async () => {
    for (const label of ["SWD", "Clock"]) {
      await row(view, label).click();
      await expect(dialog(view).locator("[data-pass]")).toHaveText(/^decoded: [\d,]+ items$/, { timeout: 20_000 });
      await page.keyboard.press("Escape");
    }
  };
  await passed();
  expect(await order()).toEqual(["SWD", "Clock"]);
  expect(await offered()).toBe(false);
  // Move up, from the clock's ⋯: the first among its siblings, it can't go up again.
  await row(view, "Clock").focus();
  await view.getByRole("button", { name: "More for Clock", exact: true }).click();
  const items = menuItems(view, "track").filter({ visible: true });
  await expect(items).toHaveText(["Move up", "Move down", "Remove"]);
  await expect(items.nth(1)).toHaveAttribute("aria-disabled", "true");
  await items.first().click();
  await expect.poll(order).toEqual(["Clock", "SWD"]);
  await expect.poll(before).toBe(true);
  expect((await recipes(page)).length).toBe(1);
  await passed();
  // The order alone differs from the recording's: its settings are offered, and put it back.
  expect(await offered()).toBe(true);
  await useRecording(view);
  await expect.poll(order).toEqual(["SWD", "Clock"]);
  await expect.poll(before).toBe(false);
  await passed();
  // The clock's grip, focused, ArrowUp: up again; ArrowDown: back.
  const grip = row(view, "Clock").locator("..").locator(".track-grip");
  await grip.focus();
  await page.keyboard.press("ArrowUp");
  await expect.poll(order).toEqual(["Clock", "SWD"]);
  await expect(grip).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect.poll(order).toEqual(["SWD", "Clock"]);
  // A drag of SWD's grip down past the clock's track, to the plot's foot.
  const swdGrip = row(view, "SWD").locator("..").locator(".track-grip");
  await row(view, "SWD").hover();
  const from = (await swdGrip.boundingBox())!;
  const canvas = (await view.locator("canvas").boundingBox())!;
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + from.width / 2, canvas.y + canvas.height - 30, { steps: 6 });
  await page.mouse.up();
  await expect.poll(order).toEqual(["Clock", "SWD"]);
  await passed();
  expect((await recipes(page)).length).toBe(5);
  expect(await binds()).toBe(bound);
});

/** The example's sidecar with SWD's sessions under its wire analysis and a clock on SWCLK beside
 * it: the clock and SWD move among each other, the sessions with SWD. */
const THREE = () =>
  OPEN_SIDECAR.replace(
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n',
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n\n[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "SWCLK" }\n',
  );

async function openThree(page: Page): Promise<Locator> {
  await page.route("**/fixtures/three.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: THREE() }));
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/three.annotations.toml&window=${READ.start}%20${READ.end}`);
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await settled(view);
  return view;
}

/** The tracks' names, top down, as their controls are placed. */
const trackOrder = (view: Locator) =>
  view.locator(".track-name").evaluateAll((es) =>
    es.map((e) => [e.querySelector("button.name")!.getAttribute("aria-label")!, (e as HTMLElement).offsetTop] as const).toSorted((a, b) => a[1] - b[1]).map(([n]) => n),
  );

const grip = (view: Locator, label: string) => row(view, label).locator("..").locator(".track-grip");

/** Starts recording track `label`'s top, as its controls are placed, each frame it changes. */
const watchTop = (view: Locator, label: string) =>
  view.evaluate((v, label) => {
    const w = window as unknown as { tops: number[] };
    w.tops = [];
    const box = [...v.shadowRoot!.querySelectorAll<HTMLElement>(".track-name")].find((e) => e.querySelector("button.name")?.getAttribute("aria-label") === label)!;
    const frame = () => {
      const top = parseFloat(box.style.top);
      if (w.tops.at(-1) !== top) w.tops.push(top);
      requestAnimationFrame(frame);
    };
    frame();
  }, label);
const tops = (page: Page) => page.evaluate(() => (window as unknown as { tops: number[] }).tops);
const topOf = (view: Locator, label: string) =>
  view.locator(".track-name").filter({ has: view.page().getByRole("button", { name: label, exact: true }) }).evaluate((e) => parseFloat((e as HTMLElement).style.top));

/** Presses track `label`'s grip and moves the pointer, held, to `y`. */
async function dragGrip(page: Page, view: Locator, label: string, y: number): Promise<void> {
  await row(view, label).hover();
  const g = (await grip(view, label).boundingBox())!;
  await page.mouse.move(g.x + g.width / 2, g.y + g.height / 2);
  await page.mouse.down();
  await page.mouse.move(g.x + g.width / 2, y, { steps: 6 });
}

test("Remove pressed again before the first press is answered removes that decoder alone: one tickwave-recipe, and nothing said", async ({ page }) => {
  // The sidecar with ADIv5 and the sessions on its SWD.
  const on = (id: string, decoder: string) => `\n[[decode]]\nid = "${id}"\ndecoder = "${decoder}"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n`;
  const three = `${OPEN_SIDECAR}${on("adi", "adiv5")}${on("sessions", "swd-sessions")}`;
  await page.route("**/fixtures/three.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: three }));
  await holdable(page);
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/three.annotations.toml&window=${READ.start}%20${READ.end}`);
  const ids = () => decoders(view).then((d) => d.map(([id]) => id));
  await expect.poll(ids).toEqual(["wire", "adi", "sessions"]);
  await hold(page);
  await fromTrackMenu(view, "ADIv5", "Remove");
  await fromTrackMenu(view, "ADIv5", "Remove");
  await letGo(page);
  await expect.poll(ids).not.toContain("adi");
  await settled(view);
  expect(await ids()).toEqual(["wire", "sessions"]);
  expect(await page.evaluate(() => (window as unknown as { recipes: string[] }).recipes.length)).toBe(1);
  await expect(view.locator('[part="notice"]')).toBeHidden();
});

test("a track's grip with nothing to move among, as the only decoder reading what it reads, shows dimmed and says why; a drag of it moves nothing and fires no tickwave-recipe", async ({ page }) => {
  const view = await open(page, `src=${SESSIONS}&window=${READ.start}%20${READ.end}`);
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await expect(grip(view, "SWD")).toHaveAttribute("aria-disabled", "true");
  await expect(grip(view, "SWD")).toHaveAttribute("title", "Nothing to move SWD among: no other decoder reads the channels");
  await expect(grip(view, "SWD sessions")).toHaveAttribute("aria-disabled", "true");
  await expect(grip(view, "SWD sessions")).toHaveAttribute("title", "Nothing to move SWD sessions among: no other decoder reads SWD");
  const top = (await row(view, "SWD").boundingBox())!.y;
  await dragGrip(page, view, "SWD sessions", top);
  await page.mouse.up();
  await settled(view);
  expect(await trackOrder(view)).toEqual(["SWD", "SWD sessions"]);
  expect(await recipes(page)).toEqual([]);
});

test("a track dragged by its grip shows, faded, where it would land before it's let go, those under it with it, and fires nothing until then; let go, it lands there opaque; Escape puts it back", async ({ page }) => {
  // Each track's name as last drawn, with the opacity it drew at.
  await page.addInitScript(() => {
    const w = window as unknown as { alphas: Record<string, number> };
    w.alphas = {};
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, ...rest: number[]) {
      if (x === 6 && this.textAlign === "left") w.alphas[text] = this.globalAlpha;
      return (fill as (...a: unknown[]) => void).call(this, text, x, y, ...rest);
    };
  });
  const alpha = (label: string) => page.evaluate((l) => (window as unknown as { alphas: Record<string, number> }).alphas[l], label);
  const view = await openThree(page);
  expect(await trackOrder(view)).toEqual(["SWD", "SWD sessions", "Clock"]);
  // The clock's grip held over SWD's first lane, above its track's middle.
  await dragGrip(page, view, "Clock", (await row(view, "SWD").boundingBox())!.y);
  await expect.poll(() => trackOrder(view)).toEqual(["Clock", "SWD", "SWD sessions"]);
  await expect.poll(() => alpha("Clock")).toBeLessThan(1);
  expect(await alpha("SWD")).toBe(1);
  expect(await recipes(page)).toEqual([]);
  // Let go, it stays where it was shown, while the move is made and after.
  await settled(view);
  await watchTop(view, "Clock");
  await page.mouse.up();
  await expect.poll(() => recipes(page).then((r) => r.length)).toBe(1);
  expect((await recipes(page))[0].indexOf('id = "clock"')).toBeLessThan((await recipes(page))[0].indexOf('id = "wire"'));
  expect(await trackOrder(view)).toEqual(["Clock", "SWD", "SWD sessions"]);
  await settled(view);
  expect(await tops(page)).toHaveLength(1);
  expect(await alpha("Clock")).toBe(1);
  // SWD's grip held over the clock: SWD and its sessions, faded, above it; Escape, and they're back.
  await dragGrip(page, view, "SWD", (await row(view, "Clock").boundingBox())!.y);
  await expect.poll(() => trackOrder(view)).toEqual(["SWD", "SWD sessions", "Clock"]);
  await expect.poll(() => alpha("SWD sessions")).toBeLessThan(1);
  await page.keyboard.press("Escape");
  await expect.poll(() => trackOrder(view)).toEqual(["Clock", "SWD", "SWD sessions"]);
  await page.mouse.up();
  await settled(view);
  expect(await alpha("SWD")).toBe(1);
  expect(await alpha("SWD sessions")).toBe(1);
  expect((await recipes(page)).length).toBe(1);
});

test("a grip the browser gives no focus when pressed, as Safari doesn't a button, takes it itself: Escape mid-drag puts the track back, and the page sees that key taken", async ({ page }) => {
  const view = await openThree(page);
  // As in Safari: a press moves no focus to the button pressed.
  await view.evaluate((v) =>
    v.shadowRoot!.addEventListener("mousedown", (e) => (e.target as Element).closest(".track-grip") && e.preventDefault(), { capture: true }),
  );
  await page.evaluate(() => {
    const w = window as unknown as { escapes: boolean[] };
    w.escapes = [];
    document.addEventListener("keydown", (e) => e.key === "Escape" && w.escapes.push(e.defaultPrevented));
  });
  await dragGrip(page, view, "Clock", (await row(view, "SWD").boundingBox())!.y);
  await expect.poll(() => trackOrder(view)).toEqual(["Clock", "SWD", "SWD sessions"]);
  await expect(grip(view, "Clock")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect.poll(() => trackOrder(view)).toEqual(["SWD", "SWD sessions", "Clock"]);
  expect(await page.evaluate(() => (window as unknown as { escapes: boolean[] }).escapes)).toEqual([true]);
  await page.mouse.up();
  await settled(view);
  expect(await trackOrder(view)).toEqual(["SWD", "SWD sessions", "Clock"]);
  expect(await recipes(page)).toEqual([]);
});

test("tracks slide to a new order over a few frames, quick at first; at once where the reader asks for less motion", async ({ page }) => {
  const view = await openThree(page);
  // The page's clock goes 16 ms a frame, so that the slide takes as many frames on any machine, and
  // no draw counts as slow, which would make it jump.
  await page.evaluate(() => {
    let now = performance.now();
    performance.now = () => now;
    const frame = () => {
      now += 16;
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  const first = await topOf(view, "SWD");
  await watchTop(view, "Clock");
  await row(view, "Clock").focus();
  await page.keyboard.press("Tab");
  await expect(grip(view, "Clock")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect.poll(() => trackOrder(view)).toEqual(["Clock", "SWD", "SWD sessions"]);
  await expect.poll(() => topOf(view, "Clock")).toBe(first);
  const slid = await tops(page);
  expect(slid.length, JSON.stringify(slid)).toBeGreaterThan(3);
  for (let i = 1; i < slid.length; i++) expect(slid[i], JSON.stringify(slid)).toBeLessThan(slid[i - 1]);
  // Quick at first: the first half of the way in fewer steps than the second.
  const half = (slid[0] + first) / 2;
  expect(slid.findIndex((t) => t <= half), JSON.stringify(slid)).toBeLessThan(slid.length / 2);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await watchTop(view, "Clock");
  await page.keyboard.press("ArrowDown");
  await expect.poll(() => trackOrder(view)).toEqual(["SWD", "SWD sessions", "Clock"]);
  await settled(view);
  expect(await tops(page), JSON.stringify(slid)).toEqual([first, slid[0]]);
});

/** SWD and its sessions, as Escapement's SWD view shows them. */
const SESSIONS = "fixtures/sessions.bundle.tickwave";

/** Whether `drawn` is `whole`, or `whole` cut short: its first six characters or more, then an
 * ellipsis. */
const cutFrom = (whole: string, drawn: string) => drawn === whole || (drawn.endsWith("…") && drawn.length > 6 && whole.startsWith(drawn.slice(0, -1)));

// At 390 as Escapement's SWD view shows them; at 320 the sessions' name takes the room its first
// row's name gives up for it. Where a name is cut depends on the page's font: the sessions' name is
// held to its whole name cut short, not to one length.
for (const width of [390, 320]) {
  test.describe(`at ${width}`, () => {
    test.use({ viewport: { width, height: 844 } });

    test("a decoded name stays whole with its grip and its ⋯ shown: they come after it, over its row, while it has the pointer or the focus, and the names drawn don't change", async ({ page }) => {
      await trackNames(page);
      const view = await open(page, `src=${SESSIONS}&window=${READ.start}%20${READ.end}`);
      await expect.poll(() => decoders(view)).toHaveLength(2);
      await settled(view);
      const drawn = await drawnNames(page);
      expect(drawn.slice(0, 3)).toEqual(["SWCLK", "SWDIO", "SWD"]);
      expect(drawn).toHaveLength(4);
      expect(cutFrom("SWD sessions", drawn[3]), `${drawn[3]} drawn for SWD sessions`).toBe(true);
      let covered = 0;
      for (const label of ["SWD", "SWD sessions"]) {
        const name = row(view, label);
        const box = name.locator("..");
        const shown = label === "SWD" ? "SWD" : drawn[3];
        await expect(box.locator(".track-grip")).toBeHidden();
        const before = await rowLabel(page, shown);
        await name.hover();
        await expect(box.locator(".track-grip")).toBeVisible();
        await expect(box.locator(".menu-button")).toBeVisible();
        // Over the name's row: the grip after the name, the ⋯ after the grip, each past the name's
        // end, so the name stays whole.
        const [n, g, m, plot] = await Promise.all([name.boundingBox(), box.locator(".track-grip").boundingBox(), box.locator(".menu-button").boundingBox(), view.locator("canvas").boundingBox()]);
        for (const b of [g!, m!]) {
          expect(b.y).toBeGreaterThanOrEqual(n!.y - 2);
          expect(b.y + b.height).toBeLessThanOrEqual(n!.y + n!.height + 2);
          expect(b.x).toBeGreaterThanOrEqual(plot!.x);
        }
        expect(g!.x).toBeGreaterThanOrEqual(n!.x + n!.width);
        expect(m!.x).toBeGreaterThanOrEqual(g!.x + g!.width);
        // The wash under the pointer lies over the name drawn, from its start.
        const w = await drawnWidth(page, shown);
        expect(w, `${shown} drawn`).not.toBeNull();
        expect(n!.x - plot!.x).toBeCloseTo(6, 0);
        expect(n!.width, `${label}'s button against ${shown} drawn`).toBeGreaterThanOrEqual(w! - 0.5);
        await page.evaluate(() => new Promise(requestAnimationFrame));
        await page.evaluate(() => new Promise(requestAnimationFrame));
        expect(await drawnNames(page)).toEqual(drawn);
        // The row's label they lie over is left off whole while they show, and drawn again once they
        // hide; one they don't reach stays.
        const under = before !== null && m!.x + m!.width > plot!.x + before.left;
        covered += Number(under);
        expect(await rowLabel(page, shown), `${label}'s row label under its grip and ⋯`).toEqual(under ? null : before);
        // The focus ring of each reaches no further out than the gap before it, so it doesn't
        // cover the name's last letter or the grip: with tickwave's ring, and a page's wider one.
        const reach = (l: Locator) => l.evaluate((e) => parseFloat(getComputedStyle(e).outlineWidth) + parseFloat(getComputedStyle(e).outlineOffset));
        for (const ring of [null, "4px"]) {
          if (ring) await view.evaluate((v, w) => (v as HTMLElement).style.setProperty("--focus-width", w), ring);
          await name.focus();
          for (const [control, before] of [[box.locator(".track-grip"), n!.x + n!.width], [box.locator(".menu-button"), g!.x + g!.width]] as const) {
            await page.keyboard.press("Tab");
            await expect(control).toBeFocused();
            const b = (await control.boundingBox())!;
            expect(await reach(control), `${label}'s ${await control.getAttribute("class")} ring, --focus-width ${ring ?? "unset"}`).toBeLessThanOrEqual(b.x - before + 0.01);
          }
        }
        await view.evaluate((v) => (v as HTMLElement).style.removeProperty("--focus-width"));
        await page.evaluate(() => {
          let a = document.activeElement;
          while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
          (a as HTMLElement | null)?.blur();
        });
        await page.mouse.move(1, 1);
        await expect(box.locator(".track-grip")).toBeHidden();
        await expect.poll(() => rowLabel(page, shown)).toEqual(before);
      }
      expect(covered, "a row label the grip and ⋯ lie over").toBeGreaterThan(0);
    });
  });

  test.describe(`at ${width} on a touch screen`, () => {
    test.use({ viewport: { width, height: 844 }, hasTouch: true });

    test("a first tap on a decoded name shows its grip and its ⋯, which reach Move up, Move down and Remove; the next opens its dialog", async ({ page }) => {
      const view = await open(page, `src=${SESSIONS}&window=${READ.start}%20${READ.end}`);
      await expect.poll(() => decoders(view)).toHaveLength(2);
      await settled(view);
      const name = row(view, "SWD sessions");
      const box = name.locator("..");
      await name.tap();
      await expect(box.locator(".menu-button")).toBeVisible();
      await expect(dialog(view)).toBeHidden();
      await box.locator(".menu-button").tap();
      await expect(menuItems(view, "track").filter({ visible: true })).toHaveText(["Move up", "Move down", "Remove"]);
      await page.keyboard.press("Escape");
      await name.tap();
      await expect(dialog(view)).toBeVisible();
      await expect(dialog(view).locator(".title")).toHaveText("SWD sessions");
    });
  });
}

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
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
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
  await expect(port("SWDIO")).toHaveValue("");
  const choices = await port("SWCLK").locator("option").allTextContents();
  expect(choices).toEqual(["none", "digital_3_0 (15,286 edges)", "digital_3_1 (1,874 edges)", "digital_3_2 (0 edges)"]);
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
  await d.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => decoders(view)).toHaveLength(1);
  // The page then hands the view the sidecar with the new table in it, and the view makes room for
  // its annotation lane: the track's name moves down. A click on it before then can press on the
  // name and release on what took its place, which opens nothing.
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

for (const [width, height] of [
  [1280, 800],
  [390, 844],
]) {
  test(`at ${width}, on the Open page, "Add decoder…" over a capture just converted opens the dialog in sight; once a stack's form adds, the focus goes back to the toolbar's ⋯`, async ({ page }) => {
    await page.setViewportSize({ width, height });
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
    await expect(view.locator('[part~="toolbar-menu-button"]')).toBeFocused();
  });
}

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
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
  await expect.poll(handed).toBe(sidecar.replace(wire, `${wire}settings = { turnaround = 2 }\n`));
  // The analysis it reads removed: the file refuses tables that would leave it reading none.
  await fromTrackMenu(view, "SWD", "Remove");
  await expect(page.locator("#edit-state")).toContainText('decode "swo": input "transfers": no [[decode]] table is "wire"');
  expect(await handed()).toContain(lacking);
});

test("on the Open page a change in the dialog goes into the sidecar's text, which the view takes without binding again, and saved, opens the same", async ({ page }) => {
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
  await tab(view);
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  const changed = OPEN_SIDECAR.replace('inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n', 'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\nsettings = { turnaround = 2 }\n');
  await expect.poll(handed).toBe(changed);
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
  // The editor read the file then, and wrote the change in before the view had it: the view never
  // had the tables it no longer runs.
  expect([...new Set(await texts())]).toEqual([changed]);
  await settled(view);
  expect(await binds()).toBe(1);
  await expect(view.locator(".panel")).toBeVisible();
  // The recording's settings again: the file as it was read, so nothing to save.
  await useRecording(view);
  await expect.poll(handed).toBe(OPEN_SIDECAR);
  await expect(page.locator("#edit-state")).toHaveText("");
  await useRecording(view);
  await expect.poll(handed).toBe(changed);
  expect(await binds()).toBe(1);
  // Saved, it is the text the editor holds, and the page opens with the same decoders.
  await page.locator("#edit").click();
  const [d] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Download the sidecar" }).click()]);
  expect(readFileSync((await d.path())!, "utf8")).toBe(changed);
  served = changed;
  await page.reload();
  await settled(page.locator("tickwave-view"));
  await expect.poll(() => settings(page.locator("tickwave-view"))).toMatchObject({ turnaround: 2 });
});

test("on the Open page a track moved goes into the sidecar's text, its table before the one it moved above, which the view takes without binding again", async ({ page }) => {
  const two = OPEN_SIDECAR.replace(
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n',
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "SWCLK" }\n',
  );
  expect(two).toContain('id = "clock"');
  await page.route("**/fixtures/two.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: two }));
  const binds = await countBinds(page);
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/two.annotations.toml`);
  const view = page.locator("tickwave-view");
  await page.waitForFunction(() => document.querySelector("tickwave-view") !== null && customElements.get("tickwave-view") !== undefined);
  await settled(view);
  await expect.poll(() => decoders(view)).toHaveLength(2);
  const bound = await binds();
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText ?? "");
  await fromTrackMenu(view, "Clock", "Move up");
  await expect.poll(async () => { const t = await handed(); return t.indexOf('id = "clock"') < t.indexOf('id = "wire"'); }).toBe(true);
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
  await settled(view);
  expect(await binds()).toBe(bound);
});

/** From the page's first script, the reads of a sidecar's text held as asked: `holding.set(text,
 * n)` lets `n` reads of `text` through and holds the next, which `held.get(text)()` sends,
 * resolving once its answer has been taken. */
async function holdTextReads(page: Page): Promise<void> {
  await page.addInitScript(() => {
    type Request = { op?: string; id?: number; hand?: string; requests?: Request[] };
    const w = window as unknown as { holding: Map<string, number>; held: Map<string, () => Promise<void>> };
    [w.holding, w.held] = [new Map(), new Map()];
    const post = Worker.prototype.postMessage as (this: Worker, ...a: unknown[]) => void;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      const all = (m as Request)?.op === "batch" ? (m as Request).requests! : [m as Request];
      const sent = all.filter((r) => {
        const through = r?.op === "sidecarText" ? w.holding.get(r.hand!) : undefined;
        if (through === undefined) return true;
        if (through > 0) {
          w.holding.set(r.hand!, through - 1);
          return true;
        }
        w.holding.delete(r.hand!);
        w.held.set(r.hand!, () => new Promise<void>((resolve) => {
          const answered = (e: MessageEvent) => {
            if ((e.data as Request)?.id !== r.id) return;
            this.removeEventListener("message", answered);
            // The page's handler ran first, and what it awaited with it.
            setTimeout(resolve);
          };
          this.addEventListener("message", answered);
          post.call(this, r);
        }));
        return false;
      });
      if (sent.length === all.length) post.call(this, m, ...rest);
      else if (sent.length > 0) post.call(this, sent.length === 1 ? sent[0] : { op: "batch", requests: sent });
    } as typeof Worker.prototype.postMessage;
  });
}

test("on the Open page the text the editor writes for a reader's change, read only once the reader has made the next, binds nothing, and the decode keeps the next", async ({ page }) => {
  await page.route("**/fixtures/c6b.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: OPEN_SIDECAR }));
  const binds = await countBinds(page);
  await holdTextReads(page);
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/c6b.annotations.toml`);
  const view = page.locator("tickwave-view");
  await page.waitForFunction(() => document.querySelector("tickwave-view") !== null && customElements.get("tickwave-view") !== undefined);
  await settled(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(view);
  await tab(view);
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
  const changed = OPEN_SIDECAR.replace('inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n', 'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\nsettings = { turnaround = 2 }\n');
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(handed).toBe(changed);
  await settled(view);
  expect(await binds()).toBe(1);
  // The recording's settings: the editor reads its text and hands it over, and the view's read of
  // it is held. Then the reader's again: the editor's read of their text is held.
  const holds = (texts: string[]) => page.evaluate((t) => t.filter((x) => (window as unknown as { held: Map<string, unknown> }).held.has(x)).length, texts);
  const release = (text: string) => page.evaluate((t) => (window as unknown as { held: Map<string, () => Promise<void>> }).held.get(t)!(), text);
  await page.evaluate(
    ([recording, reader]) => {
      const holding = (window as unknown as { holding: Map<string, number> }).holding;
      holding.set(recording, 1);
      holding.set(reader, 0);
    },
    [OPEN_SIDECAR, changed],
  );
  await useRecording(view);
  await expect.poll(handed).toBe(OPEN_SIDECAR);
  await expect.poll(() => holds([OPEN_SIDECAR])).toBe(1);
  await useRecording(view);
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await expect.poll(() => holds([changed])).toBe(1);
  // The recording's text read now, a change behind the decode; then the reader's.
  await release(OPEN_SIDECAR);
  await release(changed);
  await expect.poll(handed).toBe(changed);
  await settled(view);
  expect(await binds()).toBe(1);
  expect(await settings(view)).toMatchObject({ turnaround: 2 });
});

test("on the Open page a recording that bundles its sidecar: the editor starts from the bundle's text, and a decoder change keeps its annotations and alias, the panel, and the recording's settings to go back to; the sidecar downloaded holds them with the change", async ({ page }) => {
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
  // The bundle's annotations: the 16 WAITs its included file gives to step through, every part
  // read once a step asks.
  const waits = view.locator(".steps .count");
  await view.locator(".kind").selectOption("wait");
  await view.locator(".steps .next").click();
  await expect(waits).toHaveText("1 of 16");
  await settled(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(view);
  // The editor reads the bundle's text: its annotations listed, the included file's too, and
  // nothing to save.
  await page.locator("#edit").click();
  await expect(page.locator("#editor")).toBeVisible();
  await expect(page.locator("#notes .what", { hasText: /^attach/ })).toHaveCount(1);
  expect(await page.locator("#notes li").count()).toBeGreaterThan(600);
  await expect(page.locator("#edit-state")).toHaveText("");
  // A decoder change from the dialog.
  await tab(view);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
  await settled(view);
  // The panel, its tab and the selection as they were, and the recording's settings to go back to.
  await expect(view.locator(".panel")).toBeVisible();
  expect(await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe(TRANSFER);
  await view.locator('[part~="toolbar-menu-button"]').click();
  await expect(menuItems(view, "toolbar").filter({ hasText: /^Use / })).not.toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  // The annotations and the alias stay: the stepper, on the selected transfer's kind since it was
  // selected, back on the WAITs.
  await view.locator(".kind").selectOption("wait");
  await expect(waits).toHaveText(/ of 16$/);
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("first-read"));
  expect(await errors()).toEqual([]);
  // The sidecar downloaded: the bundle's annotations, its include and alias, with the change.
  const [d] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Download the sidecar" }).click()]);
  const text = readFileSync((await d.path())!, "utf8");
  for (const held of ['include = ["identify-swd.swd.jsonl"]', 'id = "first-read"', 'id = "attach"', "turnaround = 2"]) expect(text).toContain(held);
});

/** The SWD table as OPEN_SIDECAR writes it. */
const WIRE_TABLE = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';

/** `text` with an annotation of a kind of its own after it, so the view's kinds say when it has
 * read `text`: the same pass of the view compares its tables with the decode's. */
const marked = (text: string, kind: string) => `${text}\n[[annotation]]\nid = "${kind}"\nstart = "377.12 ms"\nkind = "${kind}"\n`;

test("a view handed a sidecar's text binds its decode again where the tables differ from the decode's, and not where they hold the same written otherwise", async ({ page }) => {
  await page.route("**/fixtures/c6b.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: OPEN_SIDECAR }));
  const binds = await countBinds(page);
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/c6b.annotations.toml&window=${READ.start}%20${READ.end}`);
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  expect(await binds()).toBe(1);
  const read = (kind: string) => expect(view.locator(`select.kind option[value=${kind}]`)).toHaveCount(1);
  const hand = (text: string) => view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), text);
  // The same table: its inputs as a table of their own, its keys in another order, its version in
  // hex. Read, and the decode as it was.
  const same = OPEN_SIDECAR.replace(WIRE_TABLE, '[[decode]]\nversion = 0x1\ndecoder = "swd"\nid = "wire"\n\n[decode.inputs]\nSWDIO = "SWDIO"\nSWCLK = "SWCLK"\n');
  expect(same).not.toBe(OPEN_SIDECAR);
  await hand(marked(same, "same"));
  await read("same");
  await settled(view);
  expect(await binds()).toBe(1);
  // A setting the decode doesn't have: bound again, decoding with it.
  const turned = OPEN_SIDECAR.replace(WIRE_TABLE, `${WIRE_TABLE}settings = { turnaround = 2 }\n`);
  await hand(marked(turned, "turned"));
  await read("turned");
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  expect(await binds()).toBe(2);
  // An analysis the decode doesn't have, the same.
  const added = OPEN_SIDECAR.replace(WIRE_TABLE, `${WIRE_TABLE}settings = { turnaround = 2 }\n\n[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n`);
  await hand(marked(added, "added"));
  await read("added");
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adi", "pass"],
  ]);
  expect(await binds()).toBe(3);
});

test("a view handed the tables of a reader's change binds nothing while the reader has made a later one no text has named; once a text has, or the view has bound other tables, it binds them", async ({ page }) => {
  await page.route("**/fixtures/c6b.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: OPEN_SIDECAR }));
  const binds = await countBinds(page);
  const view = await open(page, `src=fixtures/identify-swd.tickwave&annotations=fixtures/c6b.annotations.toml&window=${READ.start}%20${READ.end}`);
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  await tab(view);
  const step = async (n: number) => {
    await edit(view, "SWD", { "Turnaround cycles": String(n) });
    await expect.poll(() => settings(view)).toMatchObject({ turnaround: n });
  };
  const turned = (n: number) => OPEN_SIDECAR.replace(WIRE_TABLE, `${WIRE_TABLE}settings = { turnaround = ${n} }\n`);
  const hand = async (text: string, kind: string) => {
    await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), marked(text, kind));
    await expect(view.locator(`select.kind option[value=${kind}]`)).toHaveCount(1);
    await settled(view);
  };
  // Three changes, the third back to the first's tables, and their texts read after all three:
  // the decode goes on with the third.
  await step(2);
  await step(3);
  await step(2);
  for (const [n, kind] of [
    [2, "first"],
    [3, "second"],
    [2, "third"],
  ] as const) {
    await hand(turned(n), kind);
    expect(await binds()).toBe(1);
    expect(await settings(view)).toMatchObject({ turnaround: 2 });
  }
  // The page has caught up: the second's tables are the page's to ask for.
  await hand(turned(3), "again");
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 3 });
  expect(await binds()).toBe(2);
  // A change no text names, then other tables bound: the change's tables bind too.
  await tab(view);
  await step(4);
  await hand(turned(2), "other");
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  expect(await binds()).toBe(3);
  await hand(turned(4), "after");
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
  const aliased = `${OPEN_SIDECAR}\n[[annotation]]\nid = "the-read"\nref = "${TRANSFER}"\nlabel = "The read"\n`;
  await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), marked(aliased, "aliased"));
  await expect(view.locator("select.kind option[value=aliased]")).toHaveCount(1);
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
  await tab(view);
  const handed = () => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);
  const state = page.locator("#edit-state");
  // While the editor reads the file, and once it has: the line emptied between, so the second
  // change has to say it again.
  for (const n of [2, 3]) {
    await state.evaluate((e) => (e.textContent = ""));
    await edit(view, "SWD", { "Turnaround cycles": String(n) });
    await expect(state).toHaveText("The decoders' change can't go into the sidecar: `decode` is an inline array, `decode = [...]`; the editor edits `[[decode]]` tables only");
    await expect.poll(handed).toBe(inline);
    await expect.poll(() => settings(view)).toMatchObject({ turnaround: n });
    // The dialog closes after the settings land: the next change opens it afresh.
    await expect(dialog(view)).toBeHidden();
  }
  expect(await binds()).toBe(1);
});

/** The heading the panel gives the item `citation` names, once it is selected. */
async function headingOf(view: Locator, citation: string): Promise<Locator> {
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe(citation);
  return view.locator(".panel .heading");
}

/** The Text tab's lines, the tab opened. */
async function textLines(view: Locator): Promise<Locator> {
  if (!(await view.locator(".panel").isVisible())) await view.locator(".toolbar button.panel-open").click();
  await view.locator("[role=tab][data-tab=text]").click();
  return view.locator(".panel .rows.text .row .label");
}

test("the UART's form asks for the rate first and offers to measure it next, and measuring reads a line whose rate was typed wrong", async ({ page }) => {
  const view = await open(page, `src=${UART}`);
  const form = await pickToAdd(view, "uart", "UART");
  await expect(form.locator(".grid label").nth(0)).toHaveText("Baud rate");
  await expect(form.locator(".grid label").nth(1)).toHaveText("Measure the baud rate");
  await expect(form.getByRole("textbox", { name: "Baud rate", exact: true })).toHaveValue("115200");
  await form.getByRole("combobox", { name: "UART: line", exact: true }).selectOption("TX");
  await edit(view, "UART", { "Baud rate": "9600", "Measure the baud rate": true });
  await expect.poll(() => settings(view)).toMatchObject({ baud: 9600, measure: true });
  await settled(view);
  await expect(await headingOf(view, `uart/rate/${FIRST}`)).toHaveText("115,200 baud, measured");
  await expect(await headingOf(view, `uart/byte/${FIRST}`)).toHaveText("0x68 'h'");
});

test("the Text tab reads as the text a UART sent, a line at each newline", async ({ page }) => {
  const view = await open(page, `src=${UART}`);
  await addDecoder(view, "uart", "UART", { "UART: line": "TX" });
  await settled(view);
  await expect(await textLines(view)).toHaveText(SENT.TX);
});

test("zoomed out over a track that counts its items, the Text tab reads the window decoded for it, keeps its lines until a new window's are read, and a character selects its item", async ({ page }) => {
  // swd-long's whole recording: MEM-AP reads 0, then 0x9e3779b1, a word every 12 µs.
  const view = await open(page, "src=fixtures/swd-long.tickwave");
  const form = await pickToAdd(view, "mem", "SWD, ADIv5, MEM-AP");
  await form.getByRole("button", { name: "Save", exact: true }).click();
  await expect(row(view, "MEM-AP")).toBeVisible();
  await settled(view);
  const lines = await textLines(view);
  await expect(lines.first()).toHaveText(/^\\x00\\x00\\x00\\x00\\xb1y7\\x9e/);
  // Moved: the lines stay in every frame until the new window's take their place.
  await view.evaluate((v) => {
    const w = window as unknown as { emptied: number; watching: boolean };
    [w.emptied, w.watching] = [0, true];
    const look = () => {
      if (!v.shadowRoot!.querySelector(".panel .rows.text .row")) w.emptied++;
      if (w.watching) requestAnimationFrame(look);
    };
    look();
    (v as unknown as { setWindow(a: number, b: number): void }).setWindow(24_000_000, 48_000_000);
  });
  await expect(lines.first()).not.toHaveText(/^\\x00\\x00\\x00\\x00/);
  await expect(view.locator(".panel .rows.text .time").first()).toHaveText(/^2[34]\./);
  expect(await page.evaluate(() => {
    const w = window as unknown as { emptied: number; watching: boolean };
    w.watching = false;
    return w.emptied;
  })).toBe(0);
  await lines.first().locator(".char").first().click();
  await view.locator("[role=tab][data-tab=selected]").click();
  await expect(view.locator(".panel .heading")).toHaveText(/^\S/);
});

test("the List's span and the Text's window are decoded in turn, each again as its tab comes back", async ({ page }) => {
  const view = await open(page, "src=fixtures/swd-long.tickwave");
  const form = await pickToAdd(view, "mem", "SWD, ADIv5, MEM-AP");
  await form.getByRole("button", { name: "Save", exact: true }).click();
  await expect(row(view, "MEM-AP")).toBeVisible();
  await settled(view);
  const box = (await view.locator(".plot").boundingBox())!;
  for (const at of [0.5, 0.55]) await page.mouse.click(box.x + box.width * at, box.y + 30);
  await textLines(view);
  await view.locator("[role=tab][data-tab=list]").click();
  const panel = view.locator(".panel");
  await panel.getByRole("combobox", { name: "Analysis", exact: true }).selectOption({ label: "MEM-AP" });
  await expect(panel.locator(".note")).toHaveText("Zoom in to list items.");
  await panel.getByRole("combobox", { name: "Items over", exact: true }).selectOption({ label: "A to B" });
  const first = panel.locator(".rows .row").first();
  await expect(first).toBeVisible();
  const said = await first.textContent();
  const lines = await textLines(view);
  await expect(lines.first()).toHaveText(/^\\x00\\x00\\x00\\x00\\xb1y7\\x9e/);
  await view.locator("[role=tab][data-tab=list]").click();
  await expect(panel.getByRole("combobox", { name: "Items over", exact: true })).toHaveValue("cursors");
  await expect(first).toHaveText(said!);
});

test("a character whose parity is wrong is underlined in the Text tab, its row marked, and the copied text says so", async ({ page }) => {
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
  await expect(await textLines(view)).toHaveText(["hello from TX\\r\\n", "\\tand a tab\\r\\n"]);
  const odd = (c: string) => [...c.charCodeAt(0).toString(2)].filter((b) => b === "1").length % 2 === 1;
  const rows = view.locator(".panel .rows.text .row");
  await expect(rows.first().locator(".char.doubted")).toHaveText([...[..."hello from TX"].filter(odd), "\\", "r"]);
  await expect(rows.first().locator(".mark")).toHaveText("!");
  const attention = "rgb(230, 0, 0)";
  await expect(rows.first().locator(".char.doubted").first()).toHaveCSS("color", attention);
  await expect(rows.first().locator(".mark")).toHaveCSS("color", attention);
  await expect(rows.first().locator(".char:not(.doubted)").first()).not.toHaveCSS("color", attention);
  await fromMenu(view, "text", "Copy the text");
  const copied = () => page.evaluate(() => (window as unknown as { copied: string[] }).copied.at(-1) ?? "");
  await expect.poll(copied).toMatch(/\thello from TX\\r\\n\t!\n/);
});

test("the preset of a UART's two directions adds a track for each, TX and RX, each reading the channel of its name", async ({ page }) => {
  const view = await open(page, `src=${UART}`);
  const form = await pickToAdd(view, "uart", "UART, both directions");
  for (const c of ["TX", "RX"]) await expect(form.getByRole("combobox", { name: `UART ${c}: line`, exact: true })).toHaveValue(c);
  await form.getByRole("button", { name: "Save", exact: true }).click();
  for (const c of ["TX", "RX"]) await expect(row(view, `UART ${c}`)).toBeVisible();
  await settled(view);
  const lines = await textLines(view);
  for (const c of ["TX", "RX"] as const) {
    await view.locator(".panel").getByRole("combobox", { name: "Analysis", exact: true }).selectOption({ label: `UART ${c}` });
    await expect(lines).toHaveText(SENT[c]);
  }
});

test("I2C is added on the channels named SCL and SDA, and its transfer shows what was addressed and moved", async ({ page }) => {
  const view = await open(page, `src=${I2C}`);
  const form = await pickToAdd(view, "i2c", "I2C");
  for (const c of ["SCL", "SDA"]) await expect(form.getByRole("combobox", { name: `I2C: ${c}`, exact: true })).toHaveValue(c);
  await form.getByRole("button", { name: "Save", exact: true }).click();
  await settled(view);
  await expect(await headingOf(view, `i2c/transfer/${I2C_START}`)).toHaveText("Write 0x50, 1 byte");
});
