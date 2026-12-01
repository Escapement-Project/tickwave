// A decoded view's Decoders tab, on e2e/pages/view.html: each action a reader takes in it, what
// it does to the decode and to `decoders`, `tickwave-recipe`, and its controls holding their
// places; the window a change decodes ahead of the pass; and the Open page's editor taking the
// tables into the sidecar's text. On the fixtures scripts/generate.ts writes with the CLI.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fromMenu, menuButton, menuItems, pickerButton, pickerField, pickerOptions } from "./menus.ts";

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
const SITE = "/dist/site/";

test.skip(![RECORD, LONG, "dist/site/open.html"].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it, and the site built");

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

/** "+ Add decoder"'s list opened and filtered by `typed`, and the option `label` names taken: its
 * form opens in the tab. */
async function pickToAdd(view: Locator, typed: string, label: string): Promise<Locator> {
  if ((await pickerButton(view, "decoders").getAttribute("aria-expanded")) !== "true") await pickerButton(view, "decoders").click();
  await pickerField(view, "decoders").fill(typed);
  await pickerOptions(view, "decoders").filter({ has: view.page().locator(".label", { hasText: new RegExp(`^${escaped(label)}$`) }) }).first().click();
  const form = view.locator(".panel .form");
  await expect(form).toBeVisible();
  return form;
}

/** Adds `label` from "+ Add decoder", its ports as its form starts them but those `ports` names,
 * and saves it: one change. */
async function addDecoder(view: Locator, typed: string, label: string, ports: Record<string, string> = {}): Promise<void> {
  const form = await pickToAdd(view, typed, label);
  for (const [name, channel] of Object.entries(ports)) await form.getByRole("combobox", { name, exact: true }).selectOption(channel);
  await form.getByRole("button", { name: "Save", exact: true }).click();
}

/** Analysis `label`'s row in the Decoders tab, whose ▸ opens its form under it. */
const row = (view: Locator, label: string) => view.locator(".panel .analysis .open", { hasText: new RegExp(`^[▸▾] ${escaped(label)}$`) });

/** Opens analysis `label`'s form, sets `values` in it, a whole number, time or list's row typed and
 * a flag ticked or not, and its ports `ports` names; and saves them as one change. */
async function edit(view: Locator, label: string, values: Record<string, string | boolean>, ports: Record<string, string> = {}): Promise<void> {
  const form = view.locator(".panel .form");
  if ((await form.count()) === 0) await row(view, label).click();
  for (const [name, channel] of Object.entries(ports)) await form.getByRole("combobox", { name, exact: true }).selectOption(channel);
  for (const [name, v] of Object.entries(values)) {
    if (typeof v === "boolean") await form.getByRole("checkbox", { name, exact: true }).setChecked(v);
    else await form.getByRole("textbox", { name, exact: true }).fill(v);
  }
  await form.getByRole("button", { name: "Save", exact: true }).click();
}

/** "Use the recording's settings", or "Use my settings", from the Decoders tab's menu. */
const useRecording = (view: Locator) => fromMenu(view, "decoders", /^Use (the recording's|my) settings$/);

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

/** The Decoders tab, opened as a reader does: an item selected, then the tab. */
async function tab(view: Locator): Promise<Locator> {
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), TRANSFER);
  await expect(view.locator(".panel")).toBeVisible();
  await view.locator("[role=tab][data-tab=decoders]").click();
  return view.locator(".panel .body");
}

/** Where `l` is on screen: null while a redraw of the tab has it between elements. */
const box = async (l: Locator) => {
  const b = await l.boundingBox();
  return b && { x: Math.round(b.x), y: Math.round(b.y), width: Math.round(b.width) };
};

/** Where `l` is on screen, scrolled into the tab's view: as often as a late answer drawing the tab
 * again takes. */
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
  await expect(view.locator("[role=tab][data-tab=decoders]")).toHaveAttribute("aria-selected", "true");
  expect(await selected(view)).toEqual(item);
});

/** A decoder added from the Decoders tab, by a click or a tap on its form's Save, with nothing on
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

test("a setting typed, a flag ticked, a decoder added on SWD, a list's row typed and the decoder removed: each saved fires tickwave-recipe once, and the rows and + Add decoder stay where they were", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const body = await tab(view);
  const swd = row(view, "SWD");
  const at = await placed(swd);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await expect(body.locator(".form")).toHaveCount(0);
  await expect(swd).toBeFocused();
  await expect.poll(() => box(swd)).toEqual(at);
  expect((await recipes(page)).length).toBe(1);
  expect((await recipes(page))[0]).toContain("turnaround = 2");
  // The form opens on the settings as bound.
  await swd.click();
  await expect(body.locator(".form").getByRole("textbox", { name: "Turnaround cycles", exact: true })).toHaveValue("2");
  await edit(view, "SWD", { "Overrun detection": true });
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: true });
  await expect.poll(() => box(swd)).toEqual(at);
  expect((await recipes(page)).length).toBe(2);
  // A decoder reading SWD's transfers: the panel stays on the tab, and "+ Add decoder" where it
  // was, as ADIv5's track comes in above the panel.
  const add = pickerButton(view, "decoders");
  const addAt = await placed(add);
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toEqual([
    ["wire", "pass"],
    ["adiv5", "pass"],
  ]);
  await expect(view.locator("[role=tab][data-tab=decoders]")).toHaveAttribute("aria-selected", "true");
  await expect.poll(() => box(add)).toEqual(addAt);
  expect((await recipes(page)).length).toBe(3);
  // A list's row, typed in hex and saved with Enter, shows as typed.
  await row(view, "ADIv5").click();
  const ap0 = body.getByRole("textbox", { name: "APs' IDRs: AP 0" });
  await ap0.fill("0x2477_0011");
  await ap0.press("Enter");
  await expect.poll(() => settings(view, 1)).toMatchObject({ idr: [0x24770011] });
  await row(view, "ADIv5").click();
  await expect(body.getByRole("textbox", { name: "APs' IDRs: AP 0" })).toHaveValue("0x24770011");
  expect((await recipes(page)).length).toBe(4);
  // Junk is refused in the decoders' words: nothing changes, and the form stays with what was typed.
  const ap1 = body.getByRole("textbox", { name: "APs' IDRs: AP 1" });
  await ap1.fill("zz");
  await ap1.press("Enter");
  await expect(body.locator(".decoders-bar .status")).toHaveText("Not done: APs' IDRs: At most 256 whole numbers, each from -1 to 0xFFFFFFFF.");
  await expect(body.getByRole("textbox", { name: "APs' IDRs: AP 1" })).toHaveValue("zz");
  await expect(body.getByRole("textbox", { name: "APs' IDRs: AP 1" })).toHaveAttribute("aria-invalid", "true");
  expect(await settings(view, 1)).toMatchObject({ idr: [0x24770011] });
  expect((await recipes(page)).length).toBe(4);
  await body.locator(".form").getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(body.locator(".form")).toHaveCount(0);
  // Removed, and every decoder reading it with it.
  await body.getByRole("button", { name: "Remove ADIv5" }).click();
  await expect.poll(() => decoders(view)).toEqual([["wire", "pass"]]);
  expect((await recipes(page)).length).toBe(5);
  await expect(body.locator(".decoders-bar .status")).toHaveText("");
});

test("a wire decoder and a preset added through their forms, Cancel and Escape closing a form, and the tab's menu putting the recording's settings back and the reader's again", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const body = await tab(view);
  // A form opens in place of the rows, titled for what it adds; Cancel closes it, and Escape too.
  const form = await pickToAdd(view, "swd", "SWD");
  await expect(form.locator(".title")).toHaveText("Add SWD");
  await expect(body.locator(".analysis")).toHaveCount(0);
  await form.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(body.locator(".form")).toHaveCount(0);
  await expect(pickerButton(view, "decoders")).toBeFocused();
  await pickToAdd(view, "swd", "SWD");
  await page.keyboard.press("Escape");
  await expect(body.locator(".form")).toHaveCount(0);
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
  await expect(body.locator(".form")).toHaveCount(0);
  expect((await recipes(page)).at(-1)).toContain('clock = "SWDIO"');
  // A whole number from 0 to 100, typed.
  await edit(view, "Clock", { "Group share, %": "10" });
  await expect.poll(() => settings(view, 1)).toMatchObject({ share: 10 });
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
  await menuButton(view, "decoders").click();
  await expect(menuItems(view, "decoders")).toHaveText(["Use the recording's settings"]);
  await page.keyboard.press("Escape");
  await useRecording(view);
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  await menuButton(view, "decoders").click();
  await expect(menuItems(view, "decoders")).toHaveText(["Use my settings"]);
  await page.keyboard.press("Escape");
  await useRecording(view);
  await expect.poll(() => decoders(view)).toHaveLength(4);
  expect((await recipes(page)).length).toBe(5);
});

test("a decoder change keeps the panel open on its tab, and the selection where its analysis stays bound; an analysis left out takes its selection with it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const body = await tab(view);
  const on = (t: string) => expect(view.locator(`[role=tab][data-tab=${t}]`)).toHaveAttribute("aria-selected", "true");
  const cited = async () => (await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem))?.citation ?? null;
  const recipe = (r: string) => view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), r);
  await expect.poll(cited).toBe(TRANSFER);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await on("decoders");
  expect(await cited()).toBe(TRANSFER);
  // An analysis added from the tab, on SWD.
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await on("decoders");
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
  // An item of ADIv5's selected, then ADIv5 left out: the selection goes, the panel stays.
  await view.locator("[role=tab][data-tab=decoders]").click();
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await settled(view);
  // The tracks back on screen, where the click on the Add list scrolled the page past them.
  await view.locator("canvas").scrollIntoViewIfNeeded();
  let picked: { analysis: string } | null = null;
  for (let dy = 5 * 24; dy < 12 * 24 && picked?.analysis !== "adiv5"; dy += 8) {
    await clickTracks(page, view, 377_120_000, dy);
    picked = await selected(view);
  }
  expect(picked).toMatchObject({ analysis: "adiv5" });
  await view.locator("[role=tab][data-tab=decoders]").click();
  await body.getByRole("button", { name: "Remove ADIv5" }).click();
  await expect.poll(() => decoders(view)).toHaveLength(1);
  await expect.poll(cited).toBeNull();
  await on("decoders");
  await expect(view.locator(".panel")).toBeVisible();
});

/** The names the view's tracks draw, top down, from here on: each frame's, as drawn last. */
async function trackNames(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as { names: [string, number][]; drawing: [string, number][] };
    [w.names, w.drawing] = [[], []];
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, ...rest: number[]) {
      // A track's name sits at the names column's left, 6 px in.
      if (x === 6 && this.textAlign === "left") w.drawing.push([text, y]);
      return (fill as (...a: unknown[]) => void).call(this, text, x, y, ...rest);
    };
    const frame = () => {
      if (w.drawing.length > 0) [w.names, w.drawing] = [w.drawing, []];
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
}

const drawnNames = (page: Page) => page.evaluate(() => (window as unknown as { names: [string, number][] }).names.toSorted((a, b) => a[1] - b[1]).map(([t]) => t));

test("the + list offers a decoder on an analysis, and a stack, only while it can be added; the worker refuses one that is there already; a track added later sits under the one it reads", async ({ page }) => {
  await trackNames(page);
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const body = await tab(view);
  const status = body.locator(".decoders-bar .status");
  /** The + list's options, with nothing typed. */
  const offered = async () => {
    await pickerButton(view, "decoders").click();
    const all = await pickerOptions(view, "decoders").locator(".label").allTextContents();
    await page.keyboard.press("Escape");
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
  await body.locator(".form").getByRole("button", { name: "Cancel", exact: true }).click();
  // SWD's sessions on SWD, then MEM-AP removed and added again: its track and its row come right
  // under ADIv5's, which it reads, above the sessions'.
  await addDecoder(view, "sessions", "SWD sessions on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(4);
  await body.getByRole("button", { name: "Remove MEM-AP" }).click();
  await expect.poll(() => decoders(view)).toHaveLength(3);
  await addDecoder(view, "mem", "MEM-AP on ADIv5");
  await expect.poll(() => decoders(view)).toHaveLength(4);
  expect((await decoders(view)).map(([id]) => id)).toEqual(["wire", "adiv5", "swd-sessions", "mem-ap"]);
  await settled(view);
  const names = ["SWD", "ADIv5", "MEM-AP", "SWD sessions"];
  await expect.poll(async () => (await drawnNames(page)).filter((n) => names.includes(n))).toEqual(names);
  await expect(body.locator(".analysis .open")).toHaveText(names.map((n) => `▸ ${n}`));
});

test("the + list ranks what is typed, its matched letters marked, and lists the picks made on the page first while nothing is typed; the keys move along it and Enter opens the form", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await tab(view);
  const labels = () => pickerOptions(view, "decoders").locator(".label").allTextContents();
  const button = pickerButton(view, "decoders");
  await expect(button).toHaveText("+ Add decoder ▾");
  await button.focus();
  await page.keyboard.press("ArrowDown");
  await expect(pickerField(view, "decoders")).toBeFocused();
  const all = await labels();
  expect(all.length).toBeGreaterThan(5);
  // Typed: those that match, best first, the letters matched marked.
  await page.keyboard.type("jtg");
  await expect.poll(async () => (await labels()).length).toBeLessThan(all.length);
  const typed = await labels();
  expect(typed[0]).toBe("JTAG");
  await expect(pickerOptions(view, "decoders").first().locator(".matched")).toHaveText(["J", "T", "G"]);
  // The keys: down to the next, Enter opens its form.
  await page.keyboard.press("ArrowDown");
  const lit = await pickerField(view, "decoders").getAttribute("aria-activedescendant");
  expect(lit).toBe("decoders-picker-options-1");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(view.locator(".panel .form .title")).toHaveText("Add JTAG");
  await page.keyboard.press("Escape");
  await expect(button).toBeFocused();
  // Nothing typed: the pick just made comes first, then the rest in their order.
  await page.keyboard.press("ArrowDown");
  await expect.poll(labels).toEqual(["JTAG", ...all.filter((l) => l !== "JTAG")]);
  await page.keyboard.press("Escape");
  await expect(button).toBeFocused();
  await expect(button).toHaveAttribute("aria-expanded", "false");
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

test("a wire decoder's form, and a stack's, opens in place of the rows, from its top, in sight in a panel of 8 lines", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("--tickwave-panel-lines: 8")}`);
  const body = await tab(view);
  const scroll = body.locator(".decoders-scroll");
  // Whether the panel shows the form's title: its top inside the scroller's box.
  const shown = () =>
    scroll.evaluate((s) => {
      const title = s.querySelector(".form .title");
      const [box, f] = [s.getBoundingClientRect(), title?.getBoundingClientRect()];
      return !!f && f.top >= box.top && f.top < box.bottom;
    });
  await pickToAdd(view, "swd", "SWD");
  await expect.poll(shown).toBe(true);
  await page.keyboard.press("Escape");
  await pickToAdd(view, "mem", "SWD, ADIv5, MEM-AP");
  await expect.poll(shown).toBe(true);
});

test("a wire port's dropdown in its analysis's form puts it on another channel, firing tickwave-recipe once saved, and back; the row stays where it was; on the other port's channel, the row says why nothing decodes", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const body = await tab(view);
  const recipe = () => view.evaluate((v) => (v as unknown as { recipe: string | null }).recipe ?? "");
  const swd = row(view, "SWD");
  const at = await box(swd);
  await swd.click();
  await expect(swd).toHaveAttribute("aria-expanded", "true");
  await expect(body.getByRole("combobox", { name: "SWD: SWCLK" })).toHaveValue("SWCLK");
  const fired = (await recipes(page)).length;
  await edit(view, "SWD", {}, { "SWD: SWCLK": "SWDIO" });
  await expect.poll(recipe).toContain('SWCLK = "SWDIO"');
  expect((await recipes(page)).length).toBe(fired + 1);
  await expect.poll(() => box(swd)).toEqual(at);
  // Both ports on SWDIO: nothing decodes, and the row says why.
  const said = body.locator(".analysis .said").first();
  await expect(said).toHaveText("SWCLK and SWDIO are on the same channel, SWDIO.");
  await edit(view, "SWD", {}, { "SWD: SWCLK": "SWCLK" });
  await expect.poll(recipe).toContain('SWCLK = "SWCLK"');
  expect(await decoders(view)).toHaveLength(1);
  await expect(said).toHaveText(/^decoded: [\d,]+ items$/);
});

test("each setting in the form shows what it does and its default beside it, and where it differs from the recording's tables, their value; the decoder and the record in plain words, the worker's on hover", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const body = await tab(view);
  await row(view, "SWD").click();
  const lines = body.locator(".form .quiet.line");
  await expect(lines.first()).toHaveText("swd decoder, version 1");
  await expect(lines.first()).toHaveAttribute("title", "swd 1");
  await expect(lines.nth(1)).toHaveText("From the recording's decode record.");
  await expect(lines.nth(1)).toHaveAttribute("title", "From the recording's decode record.\ndecode record: in use");
  const turnaround = body.locator(".form .setting").filter({ has: page.getByRole("textbox", { name: "Turnaround cycles", exact: true }) });
  await expect(turnaround.locator(".about")).toHaveText(/./);
  await expect(turnaround.locator(".default").first()).toHaveText("default 1");
  // Named by its label, its key on hover.
  const named = body.locator(".form label", { hasText: "Turnaround cycles" });
  await expect(named).toHaveAttribute("title", "turnaround");
  await expect(turnaround.locator(".recorded")).toHaveCount(0);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await row(view, "SWD").click();
  await expect(turnaround.locator(".recorded")).toHaveText("recording's: 1");
  await expect(body.locator(".form label.differs")).toHaveText(["Turnaround cycles"]);
  await edit(view, "SWD", { "Turnaround cycles": "1" });
  await row(view, "SWD").click();
  await expect(turnaround.locator(".recorded")).toHaveCount(0);
  await expect(body.locator(".form label.differs")).toHaveCount(0);
  // A flag in the words a reader says it: on or off.
  await edit(view, "SWD", { "Overrun detection": true });
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: true });
  await row(view, "SWD").click();
  const orundetect = body.locator(".form .setting").filter({ has: page.getByRole("checkbox", { name: "Overrun detection", exact: true }) });
  await expect(orundetect.locator(".recorded")).toHaveText("recording's: off");
  await expect(orundetect.locator(".default").first()).toHaveText("default off");
  await expect(body.locator(".form label.differs")).toHaveText(["Overrun detection"]);
  // Reset puts every setting at its default, saved as one change.
  await body.locator(".form").getByRole("button", { name: "Reset", exact: true }).click();
  await expect(body.getByRole("checkbox", { name: "Overrun detection", exact: true })).not.toBeChecked();
  await body.locator(".form").getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => settings(view)).toMatchObject({ orundetect: false, turnaround: 1 });
});

test("a double click on an option of the + list opens its form once and adds nothing", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await tab(view);
  const ids = async () => (await decoders(view)).map(([id]) => id);
  await pickerButton(view, "decoders").click();
  await pickerField(view, "decoders").fill("adi");
  const option = pickerOptions(view, "decoders").first();
  await expect(option.locator(".label")).toHaveText("ADIv5 on SWD");
  // Where the list has settled: its second press lands where the list was.
  await option.dblclick();
  await expect(view.locator(".panel .form .title")).toHaveText("Add ADIv5 on SWD");
  await page.waitForTimeout(800);
  await settled(view);
  expect(await ids()).toEqual(["wire"]);
  await expect(view.locator(".panel .form")).toHaveCount(1);
});

test("on a recording with no decode tables, a changed setting is marked as differing from its decoder's default, and the menu offers no recording's settings, which it hasn't", async ({ page }) => {
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  await view.locator(".toolbar button.panel-open").click();
  const body = view.locator(".panel .body");
  await addDecoder(view, "mem", "SWD, ADIv5, MEM-AP");
  await expect.poll(async () => (await decoders(view)).map(([id]) => id)).toHaveLength(3);
  await menuButton(view, "decoders").click();
  await expect(menuItems(view, "decoders")).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await row(view, "SWD").click();
  await expect(body.locator(".form .recorded")).toHaveCount(0);
  await expect(body.locator(".form label.differs")).toHaveCount(0);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await row(view, "SWD").click();
  await expect(body.locator(".form label.differs")).toHaveText(["Turnaround cycles"]);
  await expect(body.locator(".form .recorded")).toHaveCount(0);
  await menuButton(view, "decoders").click();
  await expect(menuItems(view, "decoders")).toHaveAttribute("aria-disabled", "true");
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

test("an item of a decoder the tab added selects when clicked on its track, and the panel turns from the Decoders tab to Selected; the List stays on a click", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await tab(view);
  const on = (t: string) => expect(view.locator(`[role=tab][data-tab=${t}]`)).toHaveAttribute("aria-selected", "true");
  await addDecoder(view, "adi", "ADIv5 on SWD");
  await expect.poll(() => decoders(view)).toHaveLength(2);
  await settled(view);
  await on("decoders");
  // The tracks back on screen, where the click on the Add list scrolled the page past them.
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

test("a change from the tab decodes the window at once, pale and dashed until the pass passes it; set back, the record gives it again with no pass", async ({ page }) => {
  const view = await open(page, `src=${LONG}&window=${END.start}%20${END.end}`);
  await clickTracks(page, view, (END.start + END.end) / 2);
  await expect.poll(() => selected(view)).not.toBeNull();
  await view.locator("[role=tab][data-tab=decoders]").click();
  const body = view.locator(".panel .body");
  // The sidecar's three aliases, a line each for the citation and where it stands.
  await expect(body.locator(".section", { hasText: "Cited" })).toBeVisible();
  await expect(body.locator(".section ~ .figures.line")).toHaveCount(3);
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
  // The pass has finished: the row says so, with its count.
  await expect(body.locator(".analysis .said")).toHaveText(/^decoded: [\d,]+ items$/);
  // Set back: the record gives the chain whole again, no pass runs, and the line keeps its room.
  await edit(view, "SWD", { "Turnaround cycles": "1" });
  await expect.poll(() => decoders(view)).toEqual([["wire", "record"]]);
  const line = view.locator('[part="record-line"]');
  await expect(line).toHaveCSS("visibility", "hidden");
  expect(await line.evaluate((l) => (l as HTMLElement).hidden)).toBe(false);
});

test("the keys: Tab steps through the tab's controls, Enter opens a row's form, the focus on its first control, Escape closes it, the focus back on the row, and Escape again gives the focus back to the plot", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await tab(view);
  const focused = () => view.evaluate((v) => (v.shadowRoot!.activeElement as HTMLElement | null)?.dataset.key ?? v.shadowRoot!.activeElement?.className ?? null);
  await view.locator("[role=tab][data-tab=decoders]").focus();
  // Firefox stops on the tab's scrolling region too, as it does on any.
  const order: (string | null)[] = [];
  while (order.length < 4) {
    await page.keyboard.press("Tab");
    const at = await focused();
    if (at !== "scroll decoders-scroll") order.push(at);
  }
  expect(order).toEqual(["add", "menu", "open wire", "remove wire"]);
  await page.keyboard.press("Shift+Tab");
  expect(await focused()).toBe("open wire");
  await page.keyboard.press("Enter");
  await expect.poll(focused).toBe("form first");
  await expect(view.locator(".panel .form")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(view.locator(".panel .form")).toHaveCount(0);
  await expect.poll(focused).toBe("open wire");
  await page.keyboard.press("Escape");
  expect(await focused()).toBe("plot");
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

test("on the Open page, a capture's port dropdowns give each channel's edges and start the clock on the busiest; a port on a channel with no edges says why nothing decodes", async ({ page }) => {
  // The capture walked in the walks: SWCLK, SWDIO and a line that never moves, by Logic's names.
  const capture = join(new URL("../..", import.meta.url).pathname, "testdata/saleae/identify-swd");
  await page.goto(`${SITE}open.html`);
  await page.locator("#files").setInputFiles(["digital_3_0.bin", "digital_3_1.bin", "digital_3_2.bin"].map((f) => join(capture, f)));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await settled(view);
  await view.locator(".panel-open").click();
  const body = view.locator(".panel .body");
  await pickToAdd(view, "swd", "SWD");
  const port = (p: string) => body.getByRole("combobox", { name: `SWD: ${p}` });
  await expect(port("SWCLK")).toHaveValue("digital_3_0");
  await expect(port("SWDIO")).toHaveValue("");
  const options = await port("SWCLK").locator("option").allTextContents();
  expect(options).toEqual(["none", "digital_3_0 (15,286 edges)", "digital_3_1 (1,874 edges)", "digital_3_2 (0 edges)"]);
  await port("SWDIO").selectOption("digital_3_2");
  await body.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => decoders(view)).toHaveLength(1);
  const said = body.locator(".analysis .said");
  await expect(said).toHaveText("SWDIO's channel, digital_3_2, has no edges.");
  // On its data line, it decodes, and says nothing of why not.
  await edit(view, "SWD", {}, { "SWD: SWDIO": "digital_3_1" });
  await expect(said).toHaveText("decoded: 191 items", { timeout: 20_000 });
});

/** Whether `l` lies whole on screen and inside the Decoders tab's scroll. */
const inSight = (l: Locator) =>
  l.evaluate((e) => {
    const r = e.getBoundingClientRect();
    const s = e.closest(".decoders-scroll")!.getBoundingClientRect();
    return r.top >= Math.max(0, s.top) && r.bottom <= Math.min(window.innerHeight, s.bottom);
  });

for (const [width, height] of [
  [1280, 800],
  [390, 844],
]) {
  test(`at ${width}, on the Open page, Panel over a capture just converted brings "+ Add decoder" into sight; once a stack's form adds, the tab shows its top, the first analysis in sight`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const capture = join(new URL("../..", import.meta.url).pathname, "testdata/saleae/identify-swd");
    await page.goto(`${SITE}open.html`);
    await page.locator("#files").setInputFiles(["digital_3_0.bin", "digital_3_1.bin", "digital_3_2.bin"].map((f) => join(capture, f)));
    await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
    const view = page.locator("tickwave-view");
    await settled(view);
    await view.locator(".panel-open").click();
    const body = view.locator(".panel .body");
    const add = pickerButton(view, "decoders");
    await expect.poll(() => add.evaluate((e) => {
      const r = e.getBoundingClientRect();
      return r.top >= 0 && r.bottom <= window.innerHeight;
    })).toBe(true);
    await addDecoder(view, "mem", "SWD, ADIv5, MEM-AP", { "SWD: SWDIO": "digital_3_1" });
    await expect.poll(() => decoders(view)).toHaveLength(3);
    await settled(view);
    await expect.poll(() => body.locator(".decoders-scroll").evaluate((s) => s.scrollTop)).toBe(0);
    await expect.poll(() => inSight(body.locator(".analysis .open").first())).toBe(true);
  });
}

test("on the Open page a change in the tab goes into the sidecar's text, which the view takes without binding again, and saved, opens the same", async ({ page }) => {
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
  await expect(view.locator("[role=tab][data-tab=decoders]")).toHaveAttribute("aria-selected", "true");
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
  // A decoder change from the tab.
  await tab(view);
  await edit(view, "SWD", { "Turnaround cycles": "2" });
  await expect.poll(() => settings(view)).toMatchObject({ turnaround: 2 });
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
  await settled(view);
  // The panel, its tab and the selection as they were, and the recording's settings to go back to.
  await expect(view.locator(".panel")).toBeVisible();
  await expect(view.locator("[role=tab][data-tab=decoders]")).toHaveAttribute("aria-selected", "true");
  expect(await view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe(TRANSFER);
  await menuButton(view, "decoders").click();
  await expect(menuItems(view, "decoders")).not.toHaveAttribute("aria-disabled", "true");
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
    await expect(state).toHaveText("The decoders' change can't go into the sidecar");
    await expect.poll(handed).toBe(inline);
    await expect.poll(() => settings(view)).toMatchObject({ turnaround: n });
  }
  expect(await binds()).toBe(1);
});
