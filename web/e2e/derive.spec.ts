// A channel worked out from others, added to a capture on the Open page: it shows at once, and Save
// writes what `tickwave convert` does.

import { test, expect, type Locator, type Page, type Route } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fromName } from "./corner.ts";
import { notesBeside } from "./lists.ts";
import { addFrom, addingRow, fromRow, openTimes } from "./menus.ts";
import { addNote, label, noteButton, put } from "./note.ts";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const EXPORT = join(REPO, "testdata/saleae/session50-cut");

/** The export converted, its two voltages named VDD and VSENSE. */
async function open(page: Page): Promise<void> {
  await page.goto("/dist/site/open.html");
  await page.locator("#folder").setInputFiles(EXPORT);
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  await name(page, "analog_0", "VDD");
  await name(page, "analog_1", "VSENSE");
}

const row = (page: Page, source: string) => page.locator(`.take-row[data-source="${source}"]`);
const name = (page: Page, source: string, to: string) => row(page, source).locator("input.name").fill(to);
const ADDING = "A channel worked out from others…";
const adding = (page: Page) => fromRow(page.locator("tickwave-view"), ADDING);
/** What the sheet of channel `source` says it is, opened at its row. */
async function saysOf(page: Page, source: string): Promise<Locator> {
  await openTimes(page, source);
  return page.locator("#channel");
}
const form = (page: Page) => page.locator("#derive");
/** The greatest and the least of what the sheet's figures come to, as it draws them. */
const reach = (page: Page) => form(page).locator(".out:not(.stale) .reach span");
const shown = (page: Page) => page.locator("tickwave-view").evaluate((v) => v.getAttribute("channels"));

/** The form filled for a sensor on VSENSE that gives 100 mV for each milliamp, and 3 mV for none. */
async function amps(page: Page, as = "I"): Promise<void> {
  await adding(page);
  await form(page).getByLabel("Sensor").selectOption({ label: "VSENSE" });
  const byOutput = form(page).getByRole("button", { name: "By what its output stands for" });
  if (await byOutput.isVisible()) await byOutput.click();
  await form(page).getByLabel("Its output").fill("100 mV");
  await form(page).getByLabel("is a reading of").fill("1 mA");
  await form(page).getByLabel("Output at 0").fill("3 mV");
  await form(page).getByLabel("Name").fill(as);
}

/** Add pressed, and the capture shown again with the channel in it. */
async function added(page: Page, as: string): Promise<void> {
  await form(page).getByRole("button", { name: "Add the row" }).click();
  await expect(row(page, as)).toBeVisible({ timeout: 30_000 });
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  await expect(form(page)).toBeHidden();
}

test("a sensor's reading shows as soon as it's added, and Save writes what the command line does", async ({ page }) => {
  test.setTimeout(240_000);
  await open(page);
  await amps(page);
  await added(page, "I");
  await expect(await saysOf(page, "I")).toContainText("from VSENSE: 100 mV is 1 mA, 0 at 3 mV");
  await page.keyboard.press("Escape");
  await expect(row(page, "I").locator(".unit")).toHaveText("A");
  // Its row is under the channel it's from, in the table and in the view.
  await expect.poll(() => shown(page)).toMatch(/analog_1 I\b/);
  // The names typed stay, and it says the new one of its channel's.
  await expect(row(page, "analog_1").locator("input.name")).toHaveValue("VSENSE");
  await name(page, "analog_1", "SHUNT");
  await expect(await saysOf(page, "I")).toContainText("from SHUNT:");
  await page.keyboard.press("Escape");
  const names = await page.locator(".take-row[data-source]").evaluateAll((all) => all.map((tr) => [(tr as HTMLElement).dataset.source!, tr.querySelector<HTMLInputElement>("input.name")!.value || (tr as HTMLElement).dataset.source!]));
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  const saved = readFileSync(await download.path());
  const dir = mkdtempSync(join(tmpdir(), "escapement-tickwave-cli-"));
  try {
    const out = join(dir, "out.tickwave");
    const channels = names.filter(([source]) => source !== "I").flatMap(([source, to]) => ["--channel", `${source}=${to}`]);
    const args = ["convert", "saleae", EXPORT, "-o", out, ...channels, "--sensor", "I=SHUNT:100mV=1mA,0=3mV"];
    execFileSync(...tickwaveCommand(...args), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
    expect(saved.equals(readFileSync(out))).toBe(true);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a power takes the current just added, which can't go before it", async ({ page }) => {
  test.setTimeout(120_000);
  await open(page);
  await amps(page);
  await added(page, "I");
  await adding(page);
  await form(page).getByRole("button", { name: "Power" }).click();
  await form(page).getByLabel("Voltage").selectOption({ label: "VDD" });
  await form(page).getByRole("combobox", { name: "Current" }).selectOption({ label: "I" });
  await form(page).getByLabel("Name").fill("P");
  await added(page, "P");
  await expect(row(page, "P").locator(".unit")).toHaveText("W");
  const remove = async (channel: string) => (await saysOf(page, channel)).getByRole("button", { name: `Remove ${channel}` }).click();
  await expect(await saysOf(page, "P")).toContainText("from VDD × I");
  await remove("I");
  await expect(page.locator("#problem")).toContainText("P is worked out from I: remove it first.");
  await remove("P");
  await remove("I");
  await expect(row(page, "I")).toHaveCount(0);
  await expect.poll(() => shown(page)).not.toMatch(/\bI\b|\bP\b/);
});

test("as the capture is set up like another recording, what's worked out here goes with the channel it's from", async ({ page }) => {
  test.setTimeout(120_000);
  page.on("filechooser", () => {});
  await open(page);
  await amps(page);
  await added(page, "I");
  await adding(page);
  await form(page).getByRole("button", { name: "Power" }).click();
  await form(page).getByRole("combobox", { name: "Voltage" }).selectOption({ label: "VDD" });
  await form(page).getByRole("combobox", { name: "Current" }).selectOption({ label: "I" });
  await form(page).getByLabel("Name").fill("P");
  await added(page, "P");
  await expect.poll(() => shown(page)).toMatch(/analog_0 P analog_1 I\b/);
  const dir = mkdtempSync(join(tmpdir(), "escapement-tickwave-cli-"));
  try {
    const last = join(dir, "last.tickwave");
    const args = ["convert", "saleae", EXPORT, "-o", last, "--channel", "analog_1=SHUNT", "--channel", "analog_0=RAIL"];
    execFileSync(...tickwaveCommand(...args), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), fromName(page, "Take names and decoders from a recording…")]);
    await chooser.setFiles(last);
    await expect(page.locator("#setup-said")).toContainText("set up as in last.tickwave");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  await expect.poll(() => shown(page)).toMatch(/^analog_1 I analog_0 P\b/);
  await expect(row(page, "I").locator("input.take")).toBeChecked();
});

test("figures that don't make a channel are refused beside them, and nothing converts", async ({ page }) => {
  await open(page);
  await amps(page);
  await expect(reach(page)).toHaveCount(2, { timeout: 30_000 });
  const add = form(page).getByRole("button", { name: "Add the row" });
  const before = await add.boundingBox();
  await form(page).getByLabel("Its output").fill("100 mA");
  await form(page).getByLabel("Name").press("Enter");
  await expect(form(page).getByRole("alert")).toHaveText(`I: "100 mA" isn't in V, as VSENSE is`);
  expect(await add.boundingBox()).toEqual(before);
  await expect(page.locator("#running")).toBeHidden();
  await expect(row(page, "I")).toHaveCount(0);
  // Shut and opened again, it still has what was typed.
  await form(page).getByRole("button", { name: "Shut" }).click();
  await expect(form(page)).toBeHidden();
  await adding(page);
  await expect(form(page).getByLabel("Its output")).toHaveValue("100 mA");
  // A name that's taken is said in the picture's place too, which has the picture again with another name.
  await form(page).getByLabel("Its output").fill("100 mV");
  await expect(reach(page)).toHaveCount(2, { timeout: 30_000 });
  await form(page).getByLabel("Name").fill("VDD");
  await add.click();
  await expect(form(page).getByRole("alert")).toHaveText("VDD: there are two channels by this name");
  await expect(reach(page).first()).toBeHidden();
  expect(await add.boundingBox()).toEqual(before);
  await form(page).getByLabel("Name").fill("I");
  await expect(form(page).getByRole("alert")).toBeHidden();
  await expect(reach(page).first()).toBeVisible();
});

/** Whether the picture of what the figures come to has anything drawn on it. */
const drawn = (page: Page) =>
  form(page).locator('[data-field="result"]').evaluate((c) => {
    const { width, height } = c as HTMLCanvasElement;
    return width > 0 && (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, width, height).data.some((v) => v !== 0);
  });

test("what a sensor's figures come to is drawn with its greatest and least before it's added, by its shunt and gain, and again as they change", async ({ page }) => {
  await open(page);
  await adding(page);
  const f = form(page);
  // The channel a sensor is likely on comes chosen; without its shunt there is nothing to draw.
  await expect(f.getByLabel("Sensor").locator("option:checked")).toHaveText("VSENSE");
  expect(await drawn(page)).toBe(false);
  // VSENSE goes from -2.025 V to 5.533 V: over 0.5 Ω and 10 times, 5 V an amp.
  await f.getByLabel("Shunt, Ω").fill("0.5");
  await f.getByLabel("Gain").fill("10");
  await expect(reach(page)).toHaveText(["1.1066\u00a0A", "−405.0\u00a0mA"], { timeout: 30_000 });
  await expect.poll(() => drawn(page)).toBe(true);
  await f.getByLabel("At no current, mV").fill("500");
  await expect(reach(page)).toHaveText(["1.0066\u00a0A", "−505.0\u00a0mA"], { timeout: 30_000 });
  // Shut and opened again, it's drawn afresh: in the page's colours as they are by then.
  const ink = () => form(page).locator('[data-field="result"]').evaluate((c) => {
    const { width, height } = c as HTMLCanvasElement;
    const { data } = (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, width, height);
    const at = data.findIndex((v, i) => i % 4 === 3 && v === 255);
    return at < 0 ? null : data[at - 3] > 128 ? "light" : "dark";
  });
  await expect.poll(ink).toBe("dark");
  await page.keyboard.press("Escape");
  await expect(f).toBeHidden();
  await page.emulateMedia({ colorScheme: "dark" });
  await adding(page);
  await expect.poll(ink, { timeout: 30_000 }).toBe("light");
  await expect(reach(page)).toHaveText(["1.0066\u00a0A", "−505.0\u00a0mA"]);
  // Nothing has changed in the capture meanwhile.
  await expect(row(page, "I")).toHaveCount(0);
  await added(page, "I");
  await expect(await saysOf(page, "I")).toContainText("from VSENSE: 5 mV is 1 mA, 0 at 500 mV");
});

test("a power before there's a current says so, and goes to work one out", async ({ page }) => {
  await open(page);
  await adding(page);
  const f = form(page);
  await f.getByRole("button", { name: "Power" }).click();
  await expect(f.getByLabel("Voltage").locator("option:checked")).toHaveText("VDD");
  await f.getByRole("button", { name: "Add the row" }).click();
  await expect(f.getByRole("alert")).toHaveText("There's no channel for Current.");
  await f.getByRole("button", { name: "Work one out first" }).click();
  await expect(f.getByRole("button", { name: "Current" })).toHaveAttribute("aria-pressed", "true");
  await expect(f.getByLabel("Shunt, Ω")).toBeVisible();
});

test("a press on what + Row drops down is heard though the decoders come while it's held", async ({ page }) => {
  let arrived!: (r: Route) => void;
  const asked = new Promise<Route>((done) => (arrived = done));
  await page.route("**/tickwave-decode-worker.js", (r) => arrived(r));
  await open(page);
  const sheet = await addingRow(page.locator("tickwave-view"));
  await expect(sheet.getByRole("option")).toHaveCount(0);
  await sheet.getByRole("button", { name: ADDING }).hover();
  await page.mouse.down();
  await (await asked).continue();
  await expect(sheet.getByRole("option", { name: "SWD", exact: true })).toBeVisible({ timeout: 30_000 });
  await page.mouse.up();
  await expect(form(page).getByRole("button", { name: "Power" })).toBeVisible();
});

test("the window, the cursors, a trim and a note stay as a channel is added", async ({ page }) => {
  test.setTimeout(120_000);
  await open(page);
  const view = page.locator("tickwave-view");
  await openTimes(page, "analog_1");
  await page.getByLabel("Keep analog_1 from").fill("5 µs");
  await page.getByLabel("Keep analog_1 from").press("Tab");
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(1000, 9000));
  await expect.poll(() => view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start)).toBe(1000);
  const cursors = (to?: { a: number; b: number }) =>
    view.evaluate((v, to) => {
      const at = v as unknown as { cursors: { a: number | null; b: number | null } };
      if (to) at.cursors = to;
      return at.cursors;
    }, to);
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await addNote(view, "here");
  await expect(page.locator("#notes")).toContainText("here");
  await cursors({ a: 2000, b: 4000 });
  await amps(page);
  await added(page, "I");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window)).toEqual({ start: 1000, end: 9000 });
  expect(await cursors()).toEqual({ a: 2000, b: 4000 });
  await expect(page.getByLabel("Keep analog_1 from")).toHaveValue(/^5\.0*\sµs$/);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { shape: Record<string, { keep: { from: number } | null }> }).shape.analog_1?.keep?.from ?? null)).not.toBeNull();
  await notesBeside(page);
  await expect(page.locator("#notes")).toContainText("here");
  await expect(page.locator("#problem")).toBeHidden();
});

for (const hidden of [false, true]) {
  test(`a decoder on a capture with no note stays as a channel is added${hidden ? ", hidden as it was" : ""}, and Save writes it`, async ({ page }) => {
    test.setTimeout(120_000);
    await open(page);
    const view = page.locator("tickwave-view");
    const d = await addFrom(view, "clock", /^Clock$/);
    await d.locator("select").first().selectOption({ index: 1 });
    await d.getByRole("button", { name: "Put it on", exact: true }).click();
    const its = view.locator('[part~="row-name"]').getByRole("button", { name: "Clock", exact: true });
    await expect(its).toBeVisible({ timeout: 30_000 });
    if (hidden) {
      await its.click({ button: "right" });
      await view.getByRole("menu").getByRole("menuitem", { name: "Hide it" }).click();
      await expect(its).toHaveCount(0);
    }
    await amps(page);
    await added(page, "I");
    const decoders = () => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id));
    await expect.poll(decoders).toEqual(["clock"]);
    await expect(its).toHaveCount(hidden ? 0 : 1);
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
    const bundled = (...name: string[]) => execFileSync(process.execPath, ["scripts/bundled.ts", ...name], { encoding: "utf8" });
    const saved = await download.path();
    const [sidecar] = JSON.parse(bundled(saved)) as string[];
    expect(sidecar).toBeDefined();
    const text = bundled(saved, sidecar);
    expect(text).toContain('[[decode]]\nid = "clock"');
    expect(text.includes('hidden_decoders = ["clock"]')).toBe(hidden);
    await expect.poll(decoders).toEqual(["clock"]);
  });
}

/** Add pressed, with the conversion it starts held at its worker's script: `go` answers that, and
 * the two more tries that one that fails has. */
async function heldAdding(page: Page): Promise<(how: "continue" | "abort") => Promise<void>> {
  await amps(page);
  // What it comes to is drawn first, by a worker of its own.
  await expect(reach(page)).toHaveCount(2, { timeout: 30_000 });
  // The first worker works out the unit; the second converts.
  let asked = 0;
  let says: "continue" | "abort" = "continue";
  let arrived!: (r: Route) => void;
  const held = new Promise<Route>((done) => (arrived = done));
  await page.route("**/tickwave-convert-worker.js", (r) => (++asked === 2 ? arrived(r) : asked < 5 ? r[says]() : r.continue()));
  await form(page).getByRole("button", { name: "Add the row" }).click();
  const r = await held;
  return (how) => r[(says = how)]();
}

test("Save waits while a channel is being added, then writes the capture with it", async ({ page }) => {
  test.setTimeout(120_000);
  await open(page);
  const go = await heldAdding(page);
  let saved = 0;
  page.on("download", () => saved++);
  const save = page.locator("#save");
  await expect(save).toHaveAttribute("aria-disabled", "true");
  await save.click({ force: true });
  await expect(page.locator("#running")).toBeVisible();
  await go("continue");
  await expect(save).toBeFocused({ timeout: 30_000 });
  await expect(save).not.toHaveAttribute("aria-disabled");
  await expect.poll(() => shown(page)).toMatch(/analog_1 I\b/);
  expect(saved).toBe(0);
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), save.click()]);
  expect(readFileSync(await download.path()).length).toBeGreaterThan(0);
  await expect(page.locator("#problem")).toBeHidden();
});

for (const how of ["another capture is opened", "the converter stops"]) {
  test(`where ${how} while a channel is being added, its row goes and the next Save writes a file`, async ({ page }) => {
    test.setTimeout(120_000);
    await open(page);
    const go = await heldAdding(page);
    let source = "analog_0";
    if (how === "the converter stops") {
      await go("abort");
      await expect(page.locator("#problem")).toContainText("The converter stopped");
    } else {
      source = "libsigrok.D0";
      // The page asks before it leaves the capture.
      page.once("dialog", (d) => void d.accept());
      await page.locator("#files").setInputFiles(join(REPO, "testdata/import/demo-logic.vcd"));
      await expect(row(page, source)).toBeVisible({ timeout: 30_000 });
      await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
    }
    await expect(row(page, "I")).toHaveCount(0);
    await expect(page.locator(".take-all")).toHaveText(source === "analog_0" ? "3 of 3 kept" : "8 of 8 kept");
    await name(page, source, "RENAMED");
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
    expect(readFileSync(await download.path()).includes("RENAMED")).toBe(true);
  });
}

test("a recording added takes a channel's new name along, leaves out one not taken, and Remove brings the table back", async ({ page }) => {
  await open(page);
  await amps(page);
  await added(page, "I");
  await amps(page, "SPARE");
  await added(page, "SPARE");
  await name(page, "I", "AMPS");
  await page.getByLabel("Take SPARE").uncheck();
  await page.locator("#add-files").setInputFiles(join(REPO, "web/fixtures/identify-swd.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names.I)).toBe("AMPS");
  expect(await shown(page)).toMatch(/\bI\b/);
  expect(await shown(page)).not.toContain("SPARE");
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  const info = execFileSync(...tickwaveCommand("info", await download.path()), { cwd: REPO, encoding: "utf8" });
  expect(info).toMatch(/^ {2}AMPS +derived, .*VSENSE/m);
  expect(info).not.toMatch(/^ {2}(I|SPARE) /m);

  await fromName(page, "Shape again");
  await expect(page.locator(".take-head")).toHaveCount(2);
  await page.getByRole("button", { name: "Remove identify-swd.tickwave" }).click();
  await expect(row(page, "I").locator("input.name")).toHaveValue("AMPS");
  await expect(page.getByLabel("Take SPARE")).not.toBeChecked();
});

for (const width of [1280, 390]) {
  test(`at ${width}, an empty field that has to be filled gives an example of what to type, all of it in sight`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await page.goto("/dist/site/open.html");
    await page.locator("#folder").setInputFiles(EXPORT);
    await expect(row(page, "analog_0")).toBeVisible({ timeout: 30_000 });
    await adding(page);
    await expect(form(page)).toBeVisible();
    const fields = await form(page).locator("[data-by] input").evaluateAll(async (all) => {
      await document.fonts.ready;
      const g = document.createElement("canvas").getContext("2d")!;
      return (all as HTMLInputElement[]).map((i) => {
        const [has, own] = [getComputedStyle(i), getComputedStyle(i, "::placeholder")];
        g.font = `${own.fontSize} ${own.fontFamily}`;
        return { says: i.placeholder, over: g.measureText(i.placeholder).width - (i.clientWidth - parseFloat(has.paddingLeft) - parseFloat(has.paddingRight)) };
      });
    });
    expect(fields.filter((f) => f.says.startsWith("such as "))).toHaveLength(3);
    for (const f of fields) expect(f.over, f.says).toBeLessThanOrEqual(0);
  });
}

test("a channel isn't added while a note is half written, on a capture or on a recording", async ({ page }) => {
  await open(page);
  const view = page.locator("tickwave-view");
  for (const saved of [false, true]) {
    if (saved) {
      await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
      await expect(view).not.toHaveAttribute("shaping");
      // Until the recording saved is shown, there is nothing for Enter to put a cursor on.
      await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    }
    await view.locator(".plot").focus();
    await page.keyboard.press("Enter");
    await noteButton(view).click();
    await label(view).fill("Half written");
    await amps(page, saved ? "I2" : "I");
    await form(page).getByRole("button", { name: "Add the row" }).click();
    await expect(form(page)).toContainText("Add the note you're writing first, or drop it.");
    await expect(label(view)).toHaveValue("Half written");
    await page.keyboard.press("Escape");
    await put(view);
  }
});

test("a capture without voltages offers nothing to work out", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(REPO, "testdata/import/demo-logic.vcd"));
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  const rows = await addingRow(page.locator("tickwave-view"));
  await expect(rows.getByRole("button", { name: "Add a recording to this one…" })).toBeVisible();
  await expect(rows.getByRole("button", { name: ADDING })).toHaveCount(0);
});
