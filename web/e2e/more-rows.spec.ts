// What a reader does with rows beside moving them: hidden and brought back, kept at the top while the
// others scroll, a saved channel's sheet at its name, the menus of a right click, a merge's group at
// its head, a decoder named as it is added, and annotations opened from a file.

import { test, expect, type Locator, type Page, type Route } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { fromName } from "./corner.ts";
import { addingRow, rowOrder, rowSheet } from "./menus.ts";
import { addNote } from "./note.ts";
import { rowMiddle, rowNames } from "./rows.ts";
import { details, noted, openList, rows as listed } from "./shelf.ts";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;

type Viewer = HTMLElement & {
  settled(): Promise<void>;
  setWindow(a: number, b: number): void;
  recipe: string | null;
  decoders: { id: string; label: string }[];
  aligns: Record<string, number>;
  select(citation: string): Promise<unknown>;
};

/** On octal.tickwave. */
const SPI = '[[decode]]\nid = "spi"\ndecoder = "spi"\nversion = 1\ninputs = { SCK = "SCK", CS = "CS", MOSI = "IO0", MISO = "IO1" }\n';

const settled = (view: Locator) => view.evaluate((v) => (v as Viewer).settled());

async function open(page: Page, query: string): Promise<Locator> {
  await page.addInitScript(() => {
    const w = window as unknown as { copied: string[] };
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void w.copied.push(t) } });
  });
  await page.goto(`/e2e/pages/view.html?open&editor&${query}`);
  const view = page.locator("#v");
  await settled(view);
  return view;
}

const copied = (page: Page) => page.evaluate(() => (window as unknown as { copied: string[] }).copied);
const nameOf = (view: Locator, name: string) => view.locator('[part~="row-name"]').getByRole("button", { name, exact: true });
const entryOf = (sheet: Locator, name: string) => sheet.getByRole("button", { name, exact: true });
/** The options of `+ Row` that bring rows back. */
const hidden = (view: Locator) => view.locator(".decoder-dialog").getByRole("option").filter({ hasText: /hidden/ });
const scrollTo = async (view: Locator, y: number) => {
  await view.evaluate((v, y) => void (v.shadowRoot!.querySelector(".scroll")!.scrollTop = y), y);
  await settled(view);
};
const menu = (view: Locator) => view.getByRole("menu");
/** A right click on the row `name`, `x` px into the plot. */
async function askRow(page: Page, view: Locator, name: string, x = 300): Promise<void> {
  const plot = (await view.locator(".drawing").boundingBox())!;
  await page.mouse.click(plot.x + x, plot.y + (await rowMiddle(view, name)), { button: "right" });
}

test("a row hidden at its name goes, and + Row brings back one or all, each in its own place; the last can't go", async ({ page }) => {
  const view = await open(page, "src=fixtures/energy.tickwave");
  const all = await rowNames(view);
  expect(all).toEqual(["V", "I", "range", "under_range", "DIO0", "P"]);
  for (const name of ["I", "range", "P"]) await entryOf(await rowSheet(view, name), "Hide it").click();
  await expect.poll(() => rowNames(view)).toEqual(["V", "under_range", "DIO0"]);
  await addingRow(view);
  await expect(hidden(view)).toHaveText(["All 3 hidden channels", /^I/, /^range/, /^P/]);
  await hidden(view).nth(2).click();
  await expect.poll(() => rowNames(view)).toEqual(["V", "range", "under_range", "DIO0"]);
  await expect(view.locator(".decoder-dialog")).toBeHidden();
  await addingRow(view);
  await hidden(view).first().click();
  await expect.poll(() => rowNames(view)).toEqual(all);
  await addingRow(view);
  await expect(view.locator(".decoder-dialog").getByRole("option").first()).toBeVisible();
  await expect(hidden(view)).toHaveCount(0);
  await page.keyboard.press("Escape");
  for (const name of all.slice(1)) await entryOf(await rowSheet(view, name), "Hide it").click();
  await expect.poll(() => rowNames(view)).toEqual(["V"]);
  await expect((await rowSheet(view, "V")).locator("#row-hide")).toHaveAttribute("aria-disabled", "true");
});

test("a press on a row's sheet is heard though the rows are laid out again while it's held", async ({ page }) => {
  const view = await open(page, "src=fixtures/i2c.tickwave");
  await entryOf(await rowSheet(view, "SCL"), "Hide it").hover();
  await page.mouse.down();
  await view.evaluate((v) => (v as Viewer).setWindow(1000, 90_000));
  await settled(view);
  await page.mouse.up();
  await expect(nameOf(view, "SCL")).toHaveCount(0);
});

test("a press on a hidden row under + Row is heard though the decoders come while it's held", async ({ page }) => {
  let arrived!: (r: Route) => void;
  const asked = new Promise<Route>((done) => (arrived = done));
  await page.route("**/tickwave-decode-worker.js", (r) => arrived(r));
  const view = await open(page, "src=fixtures/i2c.tickwave");
  await entryOf(await rowSheet(view, "SCL"), "Hide it").click();
  const options = (await addingRow(view)).getByRole("option");
  await expect(options).toHaveCount(1);
  await options.hover();
  await page.mouse.down();
  await (await asked).continue();
  await expect(options.nth(1)).toBeVisible({ timeout: 30_000 });
  await page.mouse.up();
  await expect(nameOf(view, "SCL")).toBeVisible();
});

test("a saved channel's sheet has its greatest and least over the whole recording, or its edges, and fits its scale and gives it back", async ({ page }) => {
  // The window has none of V's greatest.
  const view = await open(page, "src=fixtures/energy.tickwave&window=0%2096000");
  const v = await rowSheet(view, "V");
  // Its 2,600 samples go from 2.95 V to 3.35 V.
  await expect(v.locator(".reach span")).toHaveText([/^3\.\d+\sV$/, /^\d\.\d+\sV$/]);
  const [greatest, least] = (await v.locator(".reach span").allTextContents()).map(parseFloat);
  expect(greatest).toBeGreaterThan(least);
  const fit = v.locator("#row-fit");
  await expect(fit).toHaveText("Fit its values to the window");
  await fit.click();
  await expect(fit).toHaveText("Back to the whole scale");
  await expect(fit).toBeFocused();
  await fit.click();
  await expect(fit).toHaveText("Fit its values to the window");
  await expect(v.locator("canvas")).toHaveCount(1);
  // Its name puts it away again.
  await nameOf(view, "V").click();
  await expect(v).toBeHidden();
  const d = await rowSheet(view, "DIO0");
  await expect(d.locator(".reach")).toHaveText("8 edges");
  await expect(d.locator("#row-fit")).toHaveCount(0);
  // Along the foot of a narrow window, as wide as that.
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 390, height: 844 });
  await settled(view);
  expect(await (await rowSheet(view, "DIO0")).evaluate((e) => [e.getBoundingClientRect().left, e.getBoundingClientRect().right, innerHeight - e.getBoundingClientRect().bottom])).toEqual([0, 390, 0]);
});

test("a row kept at the top stays where it is as the others scroll, its name still opens its sheet, and let go it scrolls with the rest", async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 700 });
  const view = await open(page, "src=fixtures/octal.tickwave&style=height:360px");
  const sheet = await rowSheet(view, "IO3");
  await entryOf(sheet, "Keep it at the top").click();
  // It stands first, whole; what is there to move it among is what is kept.
  await expect.poll(async () => (await rowNames(view))[0]).toBe("IO3");
  await expect(sheet.locator("#row-up")).toHaveAttribute("aria-disabled", "true");
  await expect(sheet.locator("#row-down")).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  const kept = view.locator(".kept-rows button.name");
  await expect(kept).toHaveCount(1);
  await expect(kept).toHaveAccessibleName("IO3");
  await scrollTo(view, 40);
  const [at, second] = [(await kept.boundingBox())!, (await nameOf(view, "SCK").boundingBox())!];
  await scrollTo(view, 90);
  expect((await kept.boundingBox())!).toEqual(at);
  expect((await nameOf(view, "SCK").boundingBox())!.y).toBeCloseTo(second.y - 50, 0);
  // What is drawn there is its trace too: the copy's pixels are the plot's own at the top.
  const same = await view.evaluate((v) => {
    const [from, to] = [".drawing", ".kept-axis canvas"].map((s) => v.shadowRoot!.querySelector<HTMLCanvasElement>(s)!);
    const read = (c: HTMLCanvasElement) => c.getContext("2d")!.getImageData(0, 0, to.width, to.height).data;
    const [a, b] = [read(from), read(to)];
    return { drawn: b.some((x) => x !== 0), differ: a.reduce((n, x, i) => n + (x === b[i] ? 0 : 1), 0) };
  });
  expect(same).toEqual({ drawn: true, differ: 0 });
  await kept.click();
  await expect(sheet.locator("h2")).toHaveText("IO3");
  await entryOf(sheet, "Let it scroll with the rest").click();
  await page.keyboard.press("Escape");
  await expect(kept).toHaveCount(0);
});

test("a decoder kept at the top takes a press there, and what is selected stays marked there as the others scroll", async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 700 });
  const view = await open(page, "src=fixtures/octal.tickwave&style=height:360px");
  await view.evaluate((v, r) => void ((v as Viewer).recipe = r), SPI);
  await nameOf(view, "SPI").click({ timeout: 20_000 });
  await entryOf(view.locator(".decoder-dialog"), "Keep it at the top").click();
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await rowNames(view))[0]).toMatch(/^SPI/);
  await scrollTo(view, 60);
  const picked = () => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? null);
  const at = (await view.locator(".kept-axis canvas").boundingBox())!;
  const middle = at.y + (await rowMiddle(view, "SPI"));
  await expect(async () => {
    for (let x = 250; x < 1000 && (await picked()) === null; x += 30) {
      await page.mouse.click(at.x + x, middle);
      await settled(view);
    }
    expect(await picked()).toMatch(/^spi\//);
  }).toPass({ timeout: 20_000 });
  const outline = view.locator(".outline:visible");
  await expect(outline).toHaveCount(1);
  const marked = (await outline.boundingBox())!;
  expect(Math.abs(marked.y + marked.height / 2 - middle)).toBeLessThan(12);
  await scrollTo(view, 100);
  expect(await outline.boundingBox()).toEqual(marked);
});

test("a right click on a row has what its sheet does with it, and none of it where the view is for reading", async ({ page }) => {
  const view = await open(page, "src=fixtures/energy.tickwave");
  await askRow(page, view, "V");
  await expect(menu(view).locator(".of")).toHaveText("V");
  await expect(menu(view).getByRole("menuitem")).toHaveText(["Fit its values to the window", "Move up", "Move down", "Keep it at the top", "Hide it"]);
  await menu(view).getByRole("menuitem", { name: "Fit its values" }).click();
  await askRow(page, view, "V");
  await menu(view).getByRole("menuitem", { name: "Back to the whole scale" }).click();
  await askRow(page, view, "range");
  await menu(view).getByRole("menuitem", { name: "Hide it" }).click();
  await expect.poll(() => rowNames(view)).not.toContain("range");
  await page.goto("/e2e/pages/view.html?open&src=fixtures/energy.tickwave");
  await settled(view);
  await askRow(page, view, "V");
  await expect(menu(view)).toBeHidden();
});

test("a right click on a note, in its lane and its list, copies its id, and copies it for a page once it's in a file", async ({ page }) => {
  const view = await open(page, "src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  await openList(view, "notes");
  const first = listed(view).filter({ hasText: "ID register" }).first();
  await first.click({ button: "right" });
  await expect(menu(view).locator(".of")).toContainText("ID register");
  await menu(view).getByRole("menuitem", { name: "Copy its id" }).click();
  await first.click({ button: "right" });
  await menu(view).getByRole("menuitem", { name: "Copy for a page" }).click();
  const [id, phrase] = await copied(page);
  expect(phrase).toMatch(new RegExp(`^<tickwave-ref src="[^"]*identify-swd\\.tickwave"[^>]* annotation="${id}">.*ID register.*</tickwave-ref>$`));
  // A page can't show what no file has yet.
  await page.goto("/dist/site/open.html?src=../../fixtures/identify-swd.tickwave");
  const site = page.locator("tickwave-view");
  await settled(site);
  await addNote(site, "Only here");
  await openList(site, "notes");
  await listed(site).filter({ hasText: "Only here" }).click({ button: "right" });
  const items = menu(site).getByRole("menuitem");
  await expect(items).toHaveText(["Edit…", "Copy its id", /^Copy for a page/]);
  await expect(items.last()).toHaveAttribute("aria-disabled", "true");
  await expect(items.last()).toContainText("Save the notes first");
  await items.first().click();
  await expect(details(site).getByLabel("What happens here")).toHaveValue("Only here");
});

test("a decoder is given its name as it's added", async ({ page }) => {
  const view = await open(page, "src=fixtures/uart.tickwave");
  const form = await addingRow(view);
  await form.locator("input.find").fill("uart");
  await form.getByRole("option").filter({ has: page.locator(".label", { hasText: /^UART$/ }) }).click();
  await expect(form.locator("h2")).toHaveText("Add UART");
  await form.locator(".wires select").first().selectOption("TX");
  await form.getByRole("textbox", { name: "Name", exact: true }).fill("Debug console");
  await form.getByRole("button", { name: "Put it on" }).click();
  await expect(nameOf(view, "Debug console")).toBeVisible();
  expect(await view.evaluate((v) => (v as Viewer).recipe)).toContain('label = "Debug console"');
});

test("a decoder that is there is named in the same place", async ({ page }) => {
  const view = await open(page, "src=fixtures/uart.tickwave");
  await view.evaluate((v) => void ((v as Viewer).recipe = '[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\n'));
  const form = view.locator(".decoder-dialog");
  const field = form.getByRole("textbox", { name: "Name", exact: true });
  const recipe = () => view.evaluate((v) => (v as Viewer).recipe);
  await nameOf(view, "UART").click({ timeout: 20_000 });
  await settled(view);
  await expect(field).toHaveValue("");
  await expect(field).toHaveAttribute("placeholder", "UART");
  // Over all else of the form, as while a decoder is added.
  const first = () => form.locator(".form-of :is(input, select, button)").first().getAttribute("id");
  expect(await first()).toBe("form-name");
  await field.fill("  Debug console ");
  await field.press("Enter");
  await expect(nameOf(view, "Debug console")).toBeVisible();
  await expect(form.locator("h2")).toHaveText("Debug console");
  await expect(form).toHaveAccessibleName("Debug console: its wires and settings");
  await expect(field).toHaveValue("Debug console");
  await expect(field).toBeFocused();
  expect(await recipe()).toContain('label = "Debug console"');
  // Let go of, what is typed changes nothing.
  await field.fill("Other");
  await field.press("Escape");
  await expect(form).toBeHidden();
  // Without a name, its decoder's own; taken as the form is shut.
  await nameOf(view, "Debug console").click();
  await expect(field).toHaveValue("Debug console");
  await field.fill(" ");
  await form.getByRole("button", { name: "Shut", exact: true }).click();
  await expect(nameOf(view, "UART")).toBeVisible();
  await expect.poll(recipe).not.toContain("label");
  // Being added, the focus is on what it needs: its wire.
  const adding = await addingRow(view);
  await adding.locator("input.find").fill("uart");
  await adding.getByRole("option").filter({ has: page.locator(".label", { hasText: /^UART$/ }) }).click();
  expect(await first()).toBe("form-name");
  await expect(adding.locator(".wires select").first()).toBeFocused();
});

test("a decoder just added on the Open page has no settings of the recording's to go back to", async ({ page }) => {
  await page.goto("/dist/site/open.html?src=../../fixtures/uart.tickwave");
  const view = page.locator("tickwave-view");
  await settled(view);
  const form = await addingRow(view);
  await form.getByRole("option", { name: "UART, both directions" }).click();
  await form.getByRole("button", { name: "Put it on" }).click();
  // The page has it in the sidecar's text by the time Save is offered.
  await expect(page.locator("#save")).toBeVisible();
  await nameOf(view, "UART TX").click();
  await expect(form.getByRole("textbox", { name: "Baud rate" })).toBeVisible();
  await expect(form.getByRole("group", { name: "Settings" })).toHaveCount(0);
});

for (const shut of ["Shut", "Escape"]) {
  test(`a setting pressed while the one typed before it is still being made is made too, the sheet shut by ${shut === "Shut" ? "its ×" : shut} at once`, async ({ page }) => {
    const view = await open(page, "src=fixtures/uart.tickwave");
    await view.evaluate((v) => void ((v as Viewer).recipe = '[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\nlabel = "UART"\ninputs = { line = "TX" }\n'));
    const bound = () => view.evaluate((v) => (v as unknown as { decoders: { settings: Record<string, unknown> }[] }).decoders[0]?.settings);
    await nameOf(view, "UART").click({ timeout: 20_000 });
    const sheet = view.locator(".decoder-dialog");
    const was = await bound();
    // The rate is sent as its field loses the focus. No task ends before the tick and the shut, so the
    // worker's answer can't have come.
    await sheet.getByRole("textbox", { name: "Baud rate", exact: true }).fill("9600");
    await sheet.evaluate(async (d, shut) => {
      d.querySelector<HTMLElement>('input[type="checkbox"]')!.focus();
      for (let i = 0; i < 100; i++) await Promise.resolve();
      d.querySelector<HTMLElement>('input[type="checkbox"]')!.click();
      if (shut === "Shut") d.querySelector<HTMLElement>('[aria-label="Shut"]')!.click();
      else d.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, composed: true, cancelable: true }));
    }, shut);
    await expect(sheet).toBeHidden();
    await expect.poll(async () => Object.entries((await bound()) ?? {}).filter(([k, v]) => JSON.stringify(v) !== JSON.stringify(was?.[k])).map(([, v]) => v).sort()).toEqual([9600, true]);
  });
}

test("what is being typed in a setting stays there as the change before it is made", async ({ page }) => {
  const view = await open(page, "src=fixtures/uart.tickwave");
  await view.evaluate((v) => void ((v as Viewer).recipe = '[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\nlabel = "UART"\ninputs = { line = "TX" }\n'));
  const bound = () => view.evaluate((v) => (v as unknown as { decoders: { settings: Record<string, unknown> }[] }).decoders[0]?.settings);
  await nameOf(view, "UART").click({ timeout: 20_000 });
  const sheet = view.locator(".decoder-dialog");
  const bits = sheet.getByRole("textbox", { name: "Data bits", exact: true });
  await sheet.getByRole("textbox", { name: "Baud rate", exact: true }).fill("9600");
  await bits.evaluate(async (e) => {
    e.focus();
    for (let i = 0; i < 100; i++) await Promise.resolve();
    Object.assign(e, { value: "7" }).dispatchEvent(new Event("input", { bubbles: true }));
  });
  await expect.poll(bound).toMatchObject({ baud: 9600, data: 8 });
  await expect(bits).toHaveValue("7");
  await expect(bits).toBeFocused();
  await bits.press("Enter");
  await expect.poll(bound).toMatchObject({ baud: 9600, data: 7 });
});

for (const [what, src, tables, form] of [
  ["list", "identify-swd", '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n[[decode]]\nid = "own"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\nsettings = { idr = [0x24770011] }\n', {
    name: "ADIv5", field: "APs' IDRs: AP 1", typed: "0x04770031", setting: "idr", theirs: [0x24770011], own: [0x24770011, 0x04770031] }],
  ["time", "i2c", '[[decode]]\nid = "own"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\nsettings = { pulse = "100 ns" }\n', {
    name: "I2C", field: "Ignore pulses shorter than", typed: "0.2 us", setting: "pulse", theirs: "100 ns", own: "200 ns" }],
] as const) {
  test(`the recording's settings and the reader's own go round for a ${what} as for a number`, async ({ page }) => {
    const id = execFileSync(...tickwaveCommand("info", `web/fixtures/${src}.tickwave`), { cwd: REPO, encoding: "utf8" }).match(/blake3:[0-9a-f]{64}/)![0];
    await page.route("**/fixtures/own.annotations.toml", (r) => r.fulfill({ contentType: "text/plain", body: `format = "tickwave-annotations/1.1"\nrecording_id = "${id}"\n\n${tables}` }));
    const view = await open(page, `src=fixtures/${src}.tickwave&annotations=fixtures/own.annotations.toml`);
    await nameOf(view, form.name).click({ timeout: 20_000 });
    const sheet = view.locator(".decoder-dialog");
    const bound = () => view.evaluate((v, s) => (v as unknown as { decoders: { id: string; settings: Record<string, unknown> }[] }).decoders.find((d) => d.id === "own")!.settings[s], form.setting);
    await expect.poll(bound).toEqual(form.theirs);
    const field = sheet.getByRole("textbox", { name: form.field });
    await field.fill(form.typed);
    await field.press("Enter");
    await expect.poll(bound).toEqual(form.own);
    await entryOf(sheet, "the recording's").click();
    await expect.poll(bound).toEqual(form.theirs);
    await entryOf(sheet, "yours").click();
    await expect.poll(bound).toEqual(form.own);
  });
}


async function chosen(page: Page, ...files: string[]): Promise<Locator> {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(files.map((f) => `fixtures/${f}`));
  const view = page.locator("tickwave-view");
  await settled(view);
  return view;
}

test("a merge's group takes its alignment typed or dragged at its band, and folds away under its head", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const view = await chosen(page, "uart.tickwave");
  await page.locator("#add-files").setInputFiles("fixtures/octal.tickwave");
  await expect(page.locator(".take-head")).toHaveCount(2);
  await settled(view);
  const align = page.getByLabel("Align octal.tickwave by");
  const band = view.locator('.grip.head[aria-label^="Move octal.tickwave,"]');
  const by = () => view.evaluate((v) => (v as Viewer).aligns["octal.tickwave"]);
  // A press on the alignment, let go where it was, has it typed; Enter gives the band the keys.
  const pill = (await align.boundingBox())!;
  const press = [pill.x + pill.width / 2, pill.y + pill.height / 2] as const;
  await page.mouse.click(...press);
  await expect(align).toBeFocused();
  await page.keyboard.type("+100 us");
  await page.keyboard.press("Enter");
  await expect(band).toBeFocused();
  await expect(align).toHaveValue(/^\+100\.0*\s[uµ]s$/);
  expect(await by()).toBe(100_000);
  await expect(align).toHaveAttribute("aria-invalid", "false");
  await page.keyboard.press("ArrowRight");
  await expect.poll(by).toBeGreaterThan(100_000);
  // The same press moved is a drag of the band, and nothing is typed.
  await page.mouse.move(...press);
  await page.mouse.down();
  await page.mouse.move(press[0] + 90, press[1], { steps: 6 });
  await page.mouse.up();
  await expect.poll(by).toBeGreaterThan(200_000);
  await expect(align).not.toBeFocused();
  // Folded, its head stays where it was and its rows go, and it stays so with another beside it.
  const fold = page.getByRole("button", { name: "octal.tickwave: its rows" });
  const head = (await fold.boundingBox())!;
  const io = page.locator('.take-row[data-source="IO0"]');
  await expect(io).toBeVisible();
  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  await expect(io).toBeHidden();
  expect((await fold.boundingBox())!).toEqual(head);
  await expect(page.locator('.take-row[data-source="TX"]')).toBeVisible();
  await page.locator("#add-files").setInputFiles("fixtures/middle-gap.tickwave");
  await expect(page.locator(".take-head")).toHaveCount(3);
  await settled(view);
  await expect(io).toBeHidden();
  await expect.poll(by).toBeGreaterThan(200_000);
  await fold.click();
  await expect(io).toBeVisible();
  expect((await rowOrder(page)).slice(0, 3)).toEqual(["TX", "RX", "SCK"]);
});

test("Open annotations from a file… has a recording from this computer take others, says what is missing without the .toml, and asks before unsaved ones go", async ({ page }) => {
  const view = await chosen(page, "identify-swd.tickwave");
  await expect(noted(view)).toHaveText("0");
  const LABEL = "Open annotations from a file…";
  const use = async (...files: string[]) => {
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), fromName(page, LABEL)]);
    await chooser.setFiles(files.map((f) => `fixtures/${f}`));
  };
  // Playwright's Firefox opens a chooser of its own where nothing listens.
  page.on("filechooser", () => {});
  await use("identify-swd.swd.jsonl");
  await expect(page.locator("#problem")).toHaveText("Choose the annotations' .toml file: the .jsonl files only go along with it.");
  await expect(noted(view)).toHaveText("0");
  await use("identify-swd.annotations.toml", "identify-swd.swd.jsonl");
  await expect(noted(view)).toHaveText("695");
  await expect(page.locator("#problem")).toBeHidden();
  await settled(view);
  await addNote(view, "Mine");
  await expect(noted(view)).toHaveText("696");
  const asked: string[] = [];
  let yes = false;
  page.on("dialog", (d) => (asked.push(d.message()), void (yes ? d.accept() : d.dismiss())));
  await use("roles.annotations.toml");
  await expect.poll(() => asked).toEqual(["The annotations have changes that aren't saved. Open others and lose them?"]);
  await expect(noted(view)).toHaveText("696");
  yes = true;
  await use("roles.annotations.toml");
  await expect(noted(view)).not.toHaveText(/69\d/);
  expect(asked).toHaveLength(2);
});

test("a sheet taller than the room under the page's header lies over it, its × in reach", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 420 });
  const view = await chosen(page, "octal.tickwave");
  await view.evaluate((v, r) => void ((v as Viewer).recipe = r), SPI);
  await nameOf(view, "SPI").click({ timeout: 20_000 });
  const form = view.locator(".decoder-dialog");
  const box = (await form.boundingBox())!;
  const header = (await page.locator("header").first().boundingBox())!;
  expect(box.y).toBeLessThan(header.y + header.height);
  await form.getByRole("button", { name: "Shut" }).click({ timeout: 2000 });
  await expect(form).toBeHidden();
});
