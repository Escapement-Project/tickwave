// The converter on the site's Open page, built into dist/site/. A capture converts at once with every
// channel, and Save converts it again with the table's settings when they change anything. Each conversion's saved file must be the CLI's, byte
// for byte, from the same capture and settings (../test/cli.ts).

import { test, expect, type Download, type Locator, type Page } from "@playwright/test";
import { fromMenu, fromPageMenu, menuButton, menuItems, openTimes, pick as pickFrom } from "./menus.ts";
import { channelsBeside, notesBeside } from "./lists.ts";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";
import { v0Copy } from "../test/saleae-v0.ts";
import { timeText } from "../../site/editor-fields.ts";
import { SIDECAR_ALONE } from "../../site/files.ts";

const PAGE = "/dist/site/open.html";
const REPO = new URL("../..", import.meta.url).pathname;
const DATA = join(REPO, "testdata");

function cli(args: string[]): Buffer {
  const dir = mkdtempSync(join(tmpdir(), "escapement-tickwave-cli-"));
  try {
    const out = join(dir, "out.tickwave");
    execFileSync(...tickwaveCommand("convert", ...args, "-o", out), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
    return readFileSync(out);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Folders a test made, removed after it. */
const made: string[] = [];
test.afterEach(() => {
  for (const dir of made.splice(0)) rmSync(dir, { recursive: true, force: true });
});

function scratch(prefix: string): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  made.push(dir);
  return dir;
}

/** Waits for a capture's first conversion, which shows it with Save focused. */
async function converted(page: Page): Promise<void> {
  const save = page.locator("#save");
  await expect(save).toBeVisible({ timeout: 30_000 });
  // The next thing to do is save it.
  await expect(save).toBeFocused();
}

/** Save, and the bytes of the recording it gives: the capture as converted when nothing changed,
 * else a conversion with the table's settings first. */
async function save(page: Page): Promise<Buffer> {
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), page.locator("#save").click()]);
  return readFileSync(await download.path());
}

/** The first conversion, saved as it is. */
async function saveConverted(page: Page): Promise<Buffer> {
  await converted(page);
  return save(page);
}

test("a Saleae export's folder: its channels in number order, named and converted as the CLI converts them", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#folder").setInputFiles(join(DATA, "saleae/swd50-cut"));
  // It converts at once, every channel under the capture's own name.
  const first = await saveConverted(page);
  const all = ["--channel", "analog_0=analog_0", "--channel", "analog_1=analog_1", "--channel", "digital_4_0=digital_4_0"];
  expect(first.equals(cli(["saleae", join(DATA, "saleae/swd50-cut"), ...all])), "the first recording is the CLI's").toBe(true);
  // Saved, it opens as a recording; Shape again goes back to the capture.
  await expect(page.locator("#settings")).toBeHidden();
  await fromPageMenu(page, "stage", "Shape again");
  await expect(page.locator("#source")).toHaveText("swd50-cut");
  await expect(page.locator("#channels tr[data-source]")).toHaveText([/^analog_0 analog, 50,000 samples/, /^analog_1 analog, 50,000 samples/, /^digital_4_0 digital, 0 edges/]);
  await expect(page.getByLabel("Unit for analog_0")).toHaveValue("V");
  await page.getByLabel("Name for analog_0").fill("VTREF");
  await page.getByLabel("Name for analog_1").fill("I");
  await page.getByLabel("Unit for analog_1").fill("mA");
  await page.getByLabel("Name for digital_4_0").fill("SWCLK");
  const saved = await save(page);
  await expect(page.locator("#save")).toHaveText("Save swd50-cut.tickwave");
  await expect(page.locator("#found")).toHaveText("VTREF (12 bits) and I (10 bits) are stored exactly, as whole-number codes.");
  const native = cli(["saleae", join(DATA, "saleae/swd50-cut"), "--channel", "analog_0=VTREF", "--channel", "analog_1=I", "--channel", "digital_4_0=SWCLK", "--unit", "I=mA"]);
  expect(saved.equals(native), "the saved recording is the CLI's").toBe(true);
  // The recording saved opens, with its facts; Shape again brings the settings back as they were.
  await expect(page.locator("#facts")).toContainText("VTREF (analog, V), I (analog, mA), SWCLK");
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await expect(page.locator("#stage tickwave-view")).not.toHaveAttribute("shaping");
  await fromPageMenu(page, "stage", "Shape again");
  await expect(page.getByLabel("Name for analog_0")).toHaveValue("VTREF");
  await expect(page.locator("#stage tickwave-view")).toHaveAttribute("shaping", "");
});

test("a version 0 Saleae export: the page asks for the rate it doesn't record, infers it when left empty, and takes one given", async ({ page }) => {
  const v0 = v0Copy(join(DATA, "saleae/identify-swd"), join(scratch("tickwave-v0-"), "identify-swd-v0"));
  await page.goto(PAGE);
  await page.locator("#folder").setInputFiles(v0);
  // The first conversion infers the rate; the table then asks for one.
  const inferred = await saveConverted(page);
  const channels = ["--channel", "digital_3_0=digital_3_0", "--channel", "digital_3_1=digital_3_1", "--channel", "digital_3_2=digital_3_2"];
  await fromPageMenu(page, "stage", "Shape again");
  await expect(page.locator("#source")).toHaveText("identify-swd-v0");
  const rate = page.getByLabel("Sample rate");
  await expect(rate).toBeVisible();
  await expect(rate).toHaveValue("");
  await expect(rate).toHaveAccessibleDescription(/doesn't record its digital channels' sample rate/);
  expect(inferred.equals(cli(["saleae", v0, ...channels])), "the inferred rate's recording is the CLI's").toBe(true);
  await expect(page.locator("#facts")).toContainText("Sample rateinferred from the edges");
  await rate.fill("500M");
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toContainText("off the sample grid");
  await rate.fill("1G");
  const given = await save(page);
  expect(given.equals(cli(["saleae", v0, ...channels, "--rate", "1G"])), "the given rate's recording is the CLI's").toBe(true);
  await expect(page.locator("#facts")).toContainText("Sample rategiven when it was converted");
  // An export that records its rate asks for none.
  await page.locator("#opener > summary").click();
  await page.locator("#folder").setInputFiles(join(DATA, "saleae/swd50-cut"));
  await converted(page);
  await expect(page.locator("#source")).toHaveText("swd50-cut");
  await expect(rate).toBeHidden();
});

test("one chooser: a capture converts and shows the converter's settings, and a recording chosen after it opens in their place", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await expect(page.locator("#source")).toHaveText("demo-logic.vcd");
  await expect(page.locator("#settings")).toBeVisible();
  await page.locator("#opener > summary").click();
  await page.locator("#files").setInputFiles("fixtures/identify-swd.tickwave");
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await expect(page.locator("#facts")).toContainText("SWCLK, SWDIO");
  await expect(page.locator("#settings")).toBeHidden();
  await expect(page.locator("#saving")).toBeHidden();
  // And a capture after a recording puts the recording away.
  await page.locator("#opener > summary").click();
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await expect(page.locator("#settings")).toBeVisible();
  await expect(page.locator("#facts")).toContainText("demo-logic.vcd");
});

test("a sigrok file with a channel left out, one renamed, a title, metadata and other encoding", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await converted(page);
  await expect(page.locator("#source")).toHaveText("demo-mixed.sr");
  await page.getByLabel("Take D0").uncheck();
  await page.getByLabel("Name for A1").fill("I");
  await page.locator("#title").fill("demo, mixed");
  await page.locator("#settings summary").click();
  await page.locator("#level").fill("5");
  await page.locator("#block").fill("16");
  await page.locator("#meta").fill("probe = verge\n\nsource=sigrok demo ");
  const saved = await save(page);
  const channels = ["D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "D11", "A0", "A1=I"].flatMap((c) => ["--channel", c.includes("=") ? c : `${c}=${c}`]);
  const native = cli(["sigrok", join(DATA, "import/demo-mixed.sr"), ...channels, "--title", "demo, mixed", "--level", "5", "--block-kib", "16", "--meta", "probe=verge", "--meta", "source=sigrok demo"]);
  expect(saved.equals(native), "the saved recording is the CLI's").toBe(true);
});

test("a dropped VCD file converts with every one-bit signal", async ({ page }) => {
  await page.goto(PAGE);
  const text = readFileSync(join(DATA, "import/demo-logic.vcd"), "utf8");
  await page.locator("#drop").evaluate((drop, text) => {
    const data = new DataTransfer();
    data.items.add(new File([text], "demo-logic.vcd"));
    drop.dispatchEvent(new DragEvent("drop", { dataTransfer: data, bubbles: true, cancelable: true }));
  }, text);
  const saved = await saveConverted(page);
  await expect(page.locator("#source")).toHaveText("demo-logic.vcd");
  expect(saved.equals(cli(["vcd", join(DATA, "import/demo-logic.vcd")])), "the saved recording is the CLI's").toBe(true);
});

test("a CSV file converts, and the list under it names a column whose times are uneven; one that can't be read is refused with the row and column", async ({ page }) => {
  const dir = scratch("tickwave-csv-");
  const table = (name: string, text: string) => {
    writeFileSync(join(dir, name), text);
    return join(dir, name);
  };
  await page.goto(PAGE);
  const scope = table("scope.csv", "Time [ms],Trigger,VBUS (V),Temp (V)\n0,0,4.9,1.5\n0.5,1,5.1,\n1,1,5.0,1.6\n1.5,0,5.0,1.7\n");
  await page.locator("#files").setInputFiles(scope);
  const saved = await saveConverted(page);
  await expect(page.locator("#source")).toHaveText("scope.csv");
  await expect(page.locator("#source-facts")).toHaveText("a CSV table, with 2 channels tickwave can take.");
  await expect(page.locator("#skipped")).toHaveText("Left out: Temp: its samples do not lie evenly in time, and an analog channel's have to.");
  expect(saved.equals(cli(["csv", scope])), "the saved recording is the CLI's").toBe(true);

  const problem = page.locator("#problem");
  await page.locator("#files").setInputFiles(table("log.csv", "Time [s],D\n0,1\nend,0\n"));
  await expect(problem).toHaveText('log.csv couldn\'t be read: row 3, column 1: "end" is no time, which is a number, such as 0.0015');
  await page.locator("#files").setInputFiles(table("clock.csv", "When,D\n2026-12-25 10:00,1\n"));
  await expect(problem).toHaveText(/^clock\.csv couldn't be read: row 2, column 1: "2026-12-25 10:00" is no time/);
  await page.locator("#files").setInputFiles(table("uneven.csv", "Time [s],A\n0,1.5\n1,2.5\n5,1.5\n9,2.5\n"));
  await expect(problem).toContainText("uneven.csv has no channels tickwave can take.");
  await expect(problem).toContainText("A: its samples do not lie evenly in time");
});

test("says what is wrong: no capture, two captures, a file that is not one, and the form's own mistakes", async ({ page }) => {
  const dir = scratch("tickwave-convert-");
  const notes = join(dir, "notes.txt");
  writeFileSync(notes, "nothing to convert");
  const bad = join(dir, "analog_9.bin");
  writeFileSync(bad, "not an export either");
  await page.goto(PAGE);
  const problem = page.locator("#problem");

  await page.locator("#files").setInputFiles(notes);
  await expect(problem).toHaveText(/^There's nothing here to open or convert/);
  const sal = join(dir, "session.sal");
  writeFileSync(sal, "PK");
  await page.locator("#files").setInputFiles(sal);
  await expect(problem).toHaveText(/^tickwave doesn't read Logic 2's own .sal files\..*Export Raw Data/);
  const dsl = join(dir, "bench.dsl");
  writeFileSync(dsl, "PK");
  await page.locator("#files").setInputFiles(dsl);
  await expect(problem).toHaveText(/^tickwave doesn't read DSView's own .dsl files\. In DSView, open bench\.dsl, choose File, then Export/);
  await page.locator("#files").setInputFiles([join(DATA, "import/marker.sr"), join(DATA, "import/marker.vcd")]);
  await expect(problem).toHaveText(/^Choose one capture at a time/);
  // A sidecar chosen with a capture: the capture converts, and its list says what it left out.
  const sidecar = join(dir, "marker.annotations.toml");
  writeFileSync(sidecar, "");
  await page.locator("#files").setInputFiles([join(DATA, "import/marker.vcd"), sidecar]);
  await converted(page);
  await expect(page.locator("#skipped")).toBeVisible();
  await expect(page.locator("#skipped")).toHaveText(/^Left out: marker\.annotations\.toml: a sidecar/);
  await page.locator("#files").setInputFiles([join(DATA, "saleae/identify-swd/digital_3_0.bin"), bad]);
  await converted(page);
  await expect(problem).toBeHidden();
  await expect(page.locator("#channels tr[data-source]")).toHaveCount(1);
  await expect(page.locator("#skipped")).toHaveText(/^Left out: analog_9\.bin: .*not a Saleae binary export/);

  await page.getByLabel("Name for digital_3_0").fill(" ");
  await page.locator("#save").click();
  await expect(problem).toHaveText("Give digital_3_0 a name.");
  await page.getByLabel("Take digital_3_0").uncheck();
  await page.locator("#save").click();
  await expect(problem).toHaveText("Take at least one channel.");
  await page.getByLabel("Take digital_3_0").check();
  await page.getByLabel("Name for digital_3_0").fill("SWCLK");
  await page.locator("#settings summary").click();
  await page.locator("#meta").fill("no equals sign");
  await page.locator("#save").click();
  await expect(problem).toHaveText("Each metadata line is key = value; this one isn't: no equals sign");
});

test("leaving a converted capture asks only once something in its table has changed, and not after Save", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const asked: string[] = [];
  page.on("dialog", (d) => {
    asked.push(d.type());
    void d.dismiss();
  });
  const name = page.getByLabel("Name for libsigrok.D1", { exact: true });
  const guide = page.locator('header a[href="docs/index.html"]').first();
  await name.click();
  await guide.click();
  await expect(page).toHaveURL(/docs/);
  expect(asked, "nothing changed").toEqual([]);

  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await name.click();
  await name.fill("SCL");
  await guide.click();
  await expect.poll(() => asked).toEqual(["beforeunload"]);
  await expect(name).toHaveValue("SCL");
  // Another recording asks too, in words.
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await expect.poll(() => asked).toEqual(["beforeunload", "confirm"]);
  await expect(name).toHaveValue("SCL");

  await save(page);
  await guide.click();
  await expect(page).toHaveURL(/docs/);
  expect(asked, "saved").toEqual(["beforeunload", "confirm"]);
});

test("a sidecar chosen alone over a converted capture is refused in words, and the capture stays as it was, its notes and moves with it, nothing asking first", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const asked: string[] = [];
  page.on("dialog", (d) => {
    asked.push(d.message());
    void d.dismiss();
  });
  await openTimes(page, "libsigrok.D1");
  const move = page.getByLabel("Move libsigrok.D1 by", { exact: true });
  await move.fill("-10");
  await move.press("Tab");
  const moved = await move.inputValue();
  await noteAtA(page, "Kept");
  await page.locator("#files").setInputFiles({ name: "notes.annotations.toml", mimeType: "text/plain", buffer: Buffer.from('format = "tickwave-annotations/1"\n') });
  await expect(page.locator("#problem")).toHaveText(SIDECAR_ALONE);
  expect(asked).toEqual([]);
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await expect(page.locator("#notes li")).toHaveCount(1);
  await expect(move).toHaveValue(moved);
});

test("a channel moved by one tick at 31.5 kHz, 31.746 µs, which the Time field writes as 30 µs, saves as the CLI converts it moved by that tick", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await converted(page);
  await openTimes(page, "D0");
  const moved = page.getByLabel("Move D0 by", { exact: true });
  await moved.fill("1");
  await moved.press("Tab");
  await expect(moved).toHaveValue("30 µs");
  const saved = await save(page);
  const native = cli(["sigrok", join(DATA, "import/demo-mixed.sr"), "--offset", "D0=1"]);
  expect(saved.equals(native), "the saved recording is the CLI's").toBe(true);
});

test("a channel's time that doesn't read marks its field aria-invalid=\"true\", and the row's others \"false\"; put right, \"false\"", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await openTimes(page, "libsigrok.D1");
  const [moved, from, to] = ["Move libsigrok.D1 by", "Keep libsigrok.D1 from", "Keep libsigrok.D1 to"].map((l) => page.getByLabel(l, { exact: true }));
  await moved.fill("ten");
  await moved.press("Tab");
  await expect(page.locator("#problem")).toHaveText("libsigrok.D1: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms.");
  await expect(moved).toHaveAttribute("aria-invalid", "true");
  for (const f of [from, to]) await expect(f).toHaveAttribute("aria-invalid", "false");
  await moved.fill("-10");
  await moved.press("Tab");
  await expect(moved).toHaveAttribute("aria-invalid", "false");
});

test("the block size takes up to 2048 KiB, as --block-kib does: 2049 is refused in its field and converts nothing", async ({ page }) => {
  await page.goto(PAGE);
  const vcd = join(DATA, "import/demo-logic.vcd");
  await page.locator("#files").setInputFiles(vcd);
  await converted(page);
  await page.locator("#settings summary").click();
  const block = page.locator("#block");
  const downloads: unknown[] = [];
  page.on("download", (d) => downloads.push(d));
  await block.fill("2049");
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toHaveText("Block size is a whole number of KiB from 1 to 2048.");
  await expect(block).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#running")).toBeHidden();
  expect(downloads).toHaveLength(0);
  // Put right while another check answers first, the field's mark goes all the same.
  await block.fill("2048");
  const name = page.getByLabel(/^Name for /).first();
  const was = await name.inputValue();
  await name.fill(" ");
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toHaveText(/^Give .* a name\.$/);
  await expect(block).toHaveAttribute("aria-invalid", "false");
  await name.fill(was);
  const saved = await save(page);
  await expect(block).toHaveAttribute("aria-invalid", "false");
  await expect(page.locator("#problem")).toBeHidden();
  expect(saved.equals(cli(["vcd", vcd, "--block-kib", "2048"])), "the saved recording is the CLI's").toBe(true);
});

test("a capture whose analog channels have no unit says so over the table, pointing at Unit, and the readout says so; how each is stored is said in words", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await converted(page);
  await expect(page.locator("#source-facts")).toHaveText("a sigrok session, with 14 channels tickwave can take. A0 and A1 have no unit in the capture: type one under Unit to give their values one.");
  await expect(page.locator("#found")).toHaveText("A0 (1 bit) is stored exactly, as whole-number codes. A1 is stored as 32-bit floating point, to about 7 significant digits.");
  // Cursor A on the plot: each analog channel's line says it has no unit.
  const view = page.locator("#stage tickwave-view");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  const lines = view.locator(".readout > .line");
  await expect(lines.filter({ hasText: /^A0 / })).toHaveText(/ no unit$/);
  await expect(lines.filter({ hasText: /^A1 / })).toHaveText(/ no unit$/);
});

test("a channel renamed in the table shows under its new name in the view as it is typed, with no new shape; Take none and Take all switch every row", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { drawn: Set<string>; shapes: number };
    [w.drawn, w.shapes] = [new Set(), 0];
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
      if (this.textAlign === "left") w.drawn.add(text);
      return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
    };
    addEventListener("tickwave-shape", () => w.shapes++, { capture: true });
  });
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(["digital_3_0.bin", "digital_3_1.bin", "digital_3_2.bin"].map((f) => join(DATA, "saleae/identify-swd", f)));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const shapes = () => page.evaluate(() => (window as unknown as { shapes: number }).shapes);
  const before = await shapes();
  const name = page.getByRole("textbox", { name: "Name for digital_3_0" });
  await name.fill("");
  await name.pressSequentially("SWCLK");
  await expect.poll(() => page.evaluate(() => [...(window as unknown as { drawn: Set<string> }).drawn])).toContain("SWCLK");
  expect(await view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names)).toEqual({ digital_3_0: "SWCLK" });
  // The summary's line names it so too.
  await expect(view.locator('[part~="fact-channels"]')).toHaveText("3 channels: SWCLK, digital_3_1, digital_3_2");
  expect(await shapes()).toBe(before);
  // Every row out, then in again; the button says what its next press does.
  const takeAll = page.locator("#take-all");
  const says = () => takeAll.locator(".swap > span:not(.off)").textContent();
  const takes = () => page.locator("#channels input.take").evaluateAll((cs) => cs.map((c) => (c as HTMLInputElement).checked));
  expect(await says()).toBe("Take none");
  await takeAll.click();
  expect(await takes()).toEqual([false, false, false]);
  expect(await says()).toBe("Take all");
  await page.locator("#channels input.take").nth(1).check();
  expect(await says()).toBe("Take all");
  await takeAll.click();
  expect(await takes()).toEqual([true, true, true]);
  expect(await says()).toBe("Take none");
});

/** The view's "Add decoder…", its list filtered by `typed`, and the option `label` names taken:
 * its form in the decoder dialog. */
async function addFrom(view: Locator, typed: string, label: RegExp): Promise<Locator> {
  await view.locator('[part~="toolbar-menu-button"]').evaluate((b) => b.scrollIntoView({ block: "start" }));
  await fromMenu(view, "toolbar", "Add decoder…");
  const d = view.locator("dialog.decoder-dialog");
  await d.locator("input.find").fill(typed);
  await d.locator("[role=option]").filter({ has: view.page().locator(".label", { hasText: label }) }).first().click();
  return d;
}

test("a converted capture takes notes and decoders, and Save puts them in the recording it writes: a note on one channel moves with it, the rest keep their time, a decoder stays on the channels kept", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  // A tick is 100 ns, the VCD's timescale.
  const t = (ticks: number) => String(timeText(ticks, { num: 10_000_000, den: 1 }));
  await page.locator("#edit").click();
  await expect(page.locator("#editor")).toBeVisible();
  await expect(page.locator("#sidecar-name")).toHaveText("Save puts the notes in the recording it writes.");
  await expect(page.locator("#sidecar-save")).toBeHidden();
  // Cursor A at the middle of the view, which a new note needs; its fields then take ticks.
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  const note = async (label: string, start: string, end: string, channel: string | null) => {
    await page.getByRole("button", { name: "New annotation" }).click();
    await page.locator("#note-label").fill(label);
    await page.locator("#note-start").fill(start);
    await page.locator("#note-end").fill(end);
    if (channel) await pickFrom(page.locator("body"), "note-channels", channel, `libsigrok.${channel}`);
    await page.locator("#note-apply").click();
    // Taken before the next New annotation, as noteAtA waits: one taken after it would show in the
    // new one's place.
    await expect(page.locator("#note-apply")).toHaveAccessibleName("Apply");
    await expect(page.locator("#note-problem")).toBeHidden();
  };
  await note("On D1", "5000", "6000", "D1");
  await note("On none", "5000", "", null);
  await note("Before D2's kept", "1000", "", "D2");
  await expect(page.locator("#notes li")).toHaveCount(3);
  const pick = (id: string) => page.locator("#notes .pick").filter({ hasText: id });
  await pick("on-d1").click();
  await expect(page.locator("#note-start")).toHaveValue("5000");

  // A clock on D1, and one on D7, which Save leaves out.
  for (const channel of ["libsigrok.D1", "libsigrok.D7"]) {
    const d = await addFrom(view, "clock", /^Clock$/);
    await d.locator("select").first().selectOption(channel);
    await d.getByRole("button", { name: "Save", exact: true }).click();
    await expect(d).toBeHidden();
  }
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(2);
  await channelsBeside(page);
  await page.getByLabel("Take libsigrok.D7", { exact: true }).uncheck();

  // D1 moved 1 µs earlier, which starts the recording there; D2 kept from 200 µs. Both renamed
  // from the VCD scope's names.
  for (const [label, value] of [
    ["Move libsigrok.D1 by", "-10"],
    ["Keep libsigrok.D2 from", "2000"],
    ["Name for libsigrok.D1", "D1"],
    ["Name for libsigrok.D2", "D2"],
  ]) {
    for (const c of ["libsigrok.D1", "libsigrok.D2"]) if (label.endsWith(`${c} by`) || label.endsWith(`${c} from`)) await openTimes(page, c);
    await page.getByLabel(label, { exact: true }).fill(value);
    await page.getByLabel(label, { exact: true }).press("Tab");
  }
  // The note on D1 moves with it, in the editor's form, its list and the view; the file holds it
  // where it was.
  await expect(page.locator("#note-start")).toHaveValue(t(4990));
  await expect(page.locator("#note-end")).toHaveValue(t(5990));
  // With only its label changed, its times stay as they were typed.
  const file = () => view.evaluate((v) => (v as unknown as { annotationsText: string }).annotationsText);
  await notesBeside(page);
  await page.locator("#note-label").fill("On D1 alone");
  await page.locator("#note-apply").click();
  await expect.poll(file).toContain('id = "on-d1"\nstart = 5000\nend = 6000\nchannels = ["libsigrok.D1"]\nlabel = "On D1 alone"\n');
  // On D3 as well it has no move, so it stays where it was drawn, and on D1 alone again it's back.
  await pickFrom(page.locator("body"), "note-channels", "D3", "libsigrok.D3");
  await page.locator("#note-apply").click();
  await expect.poll(file).toContain(`id = "on-d1"\nstart = "${t(4990)}"\nend = "${t(5990)}"\nchannels = ["libsigrok.D1", "libsigrok.D3"]\n`);
  await pickFrom(page.locator("body"), "note-channels", "D3", "libsigrok.D3");
  await page.locator("#note-label").fill("On D1");
  await page.locator("#note-apply").click();
  await expect.poll(file).toContain(`id = "on-d1"\nstart = "${t(5000)}"\nend = "${t(6000)}"\nchannels = ["libsigrok.D1"]\nlabel = "On D1"\n`);
  await expect(pick("on-d1").locator(".when")).toHaveText(`${t(4990)} to ${t(5990)}`);
  await expect(pick("on-none").locator(".when")).toHaveText(t(5000));
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("on-d1"));
  const w = await view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  expect((w.start + w.end) / 2).toBe(5490);
  await pick("on-none").click();
  await pick("on-d1").click();
  await expect(page.locator("#note-start")).toHaveValue(t(4990));

  await save(page);
  await expect(page.locator("#found")).toContainText("The recording holds 3 notes and 1 decoder from the capture, 1 outside what was kept. Left out: 1 decoder on channels not kept.");
  await expect(view).not.toHaveAttribute("shaping");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id))).toEqual(["clock"]);
  await page.locator("#edit").click();
  await expect(page.locator("#notes li")).toHaveCount(3);
  await expect(page.locator("#edit-state")).toHaveText("");
  const contentId = await page.locator("#facts dd").last().textContent();
  const [d] = await Promise.all([page.waitForEvent("download"), fromPageMenu(page, "stage", "Download the sidecar")]);
  expect(d.suggestedFilename()).toBe("demo-logic.annotations.toml");
  // Everything 1 µs later where the recording now starts; D1's note moved back with D1; the clock
  // on D1 by its new name, in a file of the version that holds decoders. The view stood on D1's note.
  expect(readFileSync((await d.path())!, "utf8")).toBe(
    `format = "tickwave-annotations/1.1"\nrecording = "demo-logic.tickwave"\nrecording_id = "${contentId}"\n` +
      `\n[view]\nstart = "475.0 µs"\nend = "625.0 µs"\n` +
      `\n[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "D1" }\n` +
      `\n[[annotation]]\nid = "on-d1"\nstart = "${t(5000)}"\nend = "${t(6000)}"\nchannels = ["D1"]\nlabel = "On D1"\n` +
      `\n[[annotation]]\nid = "on-none"\nstart = "${t(5010)}"\nlabel = "On none"\n` +
      `\n[[annotation]]\nid = "before-d2-s-kept"\nstart = "${t(1010)}"\nchannels = ["D2"]\nlabel = "Before D2's kept"\n`,
  );

  // Shaped again, the capture has its notes back.
  await fromPageMenu(page, "stage", "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  await page.locator("#edit").click();
  await expect(page.locator("#notes li")).toHaveCount(3);
  await expect(pick("on-d1").locator(".when")).toHaveText(`${t(4990)} to ${t(5990)}`);
});

/** The CLI's bundle of `recording`, a file named `name`, with the sidecar `text` beside it, named
 * after it. */
function cliBundle(recording: Buffer, name: string, text: string): Buffer {
  const dir = scratch("escapement-tickwave-bundle-");
  const hand = join(dir, name.replace(/\.tickwave$/, ".annotations.toml"));
  writeFileSync(join(dir, name), recording);
  writeFileSync(hand, text);
  const out = join(dir, "out.tickwave");
  execFileSync(...tickwaveCommand("bundle", join(dir, name), "--sidecar", hand, "-o", out), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
  return readFileSync(out);
}

/** The sidecar alone, as the menu beside Save gives it. */
async function downloadedSidecar(page: Page): Promise<string> {
  const [d] = await Promise.all([page.waitForEvent("download"), fromPageMenu(page, "stage", "Download the sidecar")]);
  return readFileSync((await d.path())!, "utf8");
}

/** What the sidecar bundled in the recording `saved` downloads gives for `field`, each time it does. */
async function bundledIn(page: Page, saved: Promise<Download>, field: RegExp): Promise<string[]> {
  const bytes = readFileSync((await (await saved).path())!);
  const text = await page.evaluate(async (base64) => {
    const tw = (await import(new URL("tickwave.js", location.href).href)) as { registerFile(f: File, s: File[]): string; bundledSidecar(src: string): Promise<{ text: string } | null> };
    const file = new File([Uint8Array.from(atob(base64), (c) => c.charCodeAt(0))], "saved.tickwave");
    return (await tw.bundledSidecar(tw.registerFile(file, [])))?.text ?? "";
  }, bytes.toString("base64"));
  return [...text.matchAll(field)].map((m) => m[1]);
}
const DECODER = /^decoder = "(.*)"$/gm;
const LABEL = /^label = "(.*)"$/gm;

/** A note over cursor A, in the editor, labelled `label`. */
async function noteAtA(page: Page, label: string): Promise<void> {
  await page.locator("#stage tickwave-view .plot").focus();
  await page.keyboard.press("Enter");
  if ((await page.locator("#edit").getAttribute("aria-expanded")) !== "true") await page.locator("#edit").click();
  await page.getByRole("button", { name: "New annotation" }).click();
  await page.locator("#note-label").fill(label);
  await page.locator("#note-apply").click();
  // The editor takes the note after the click, then shows it, Add turned Apply, and focuses its
  // label: typing into another field before then lands in the label.
  await expect(page.locator("#note-apply")).toHaveAccessibleName("Apply");
  await expect(page.locator("#note-problem")).toBeHidden();
}

/** What each question the page asks says; `answer` is given to it. */
function asked(page: Page, answer: { yes: boolean }): string[] {
  const said: string[] = [];
  page.on("dialog", (d) => {
    said.push(d.message());
    void (answer.yes ? d.accept() : d.dismiss());
  });
  return said;
}

/** A Logic MSO export of ten edges on digital_0, 1 µs apart from 100 µs on, and of analog_0, which
 * begins 5 µs before it. */
function earlyAnalog(dir: string): string {
  mkdirSync(dir);
  const f64 = (...values: number[]) => Buffer.from(new Float64Array(values).buffer);
  const u64 = (...values: number[]) => Buffer.from(new BigInt64Array(values.map(BigInt)).buffer);
  const i32 = (...values: number[]) => Buffer.from(new Int32Array(values).buffer);
  const head = (kind: number) => Buffer.concat([Buffer.from("<SALEAE>"), i32(1, kind), u64(1)]);
  const edges = Array.from({ length: 10 }, (_, i) => (100_000 + 1_000 * i) / 1e9);
  writeFileSync(join(dir, "digital_0.bin"), Buffer.concat([head(0), i32(0), f64(1e9, 0, 1e-3), u64(10), f64(...edges)]));
  const samples = Buffer.from(Float32Array.from({ length: 1000 }, (_, i) => (i % 7) * 0.25).buffer);
  writeFileSync(join(dir, "analog_0.bin"), Buffer.concat([head(1), f64(-5e-6, 0, 1e6), u64(1, 1000), samples]));
  return dir;
}

test("Save without the channel that began first keeps the trim and the notes where the view showed them, though its recording starts later", async ({ page }) => {
  const mso = earlyAnalog(join(scratch("tickwave-mso-"), "mso"));
  await page.goto(PAGE);
  await page.locator("#folder").setInputFiles(mso);
  await converted(page);
  // The first edge lies at 105 µs of the view's axis, which starts with the analog channel.
  await openTimes(page, "digital_0");
  for (const [label, value] of [["Keep digital_0 from", "105 µs"], ["Keep digital_0 to", "115 µs"]]) {
    await page.getByLabel(label, { exact: true }).fill(value);
    await page.getByLabel(label, { exact: true }).press("Tab");
  }
  await page.locator("#edit").click();
  await page.locator("#stage tickwave-view .plot").focus();
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "New annotation" }).click();
  await page.locator("#note-label").fill("Burst");
  await page.locator("#note-start").fill("105 µs");
  await page.locator("#note-end").fill("114.001 µs");
  await page.locator("#note-apply").click();
  await expect(page.locator("#notes li")).toHaveCount(1);
  await channelsBeside(page);
  await page.getByLabel("Take analog_0", { exact: true }).uncheck();
  const saved = await save(page);
  const native = cli(["saleae", mso, "--channel", "digital_0=digital_0", "--keep", "digital_0=100us..110us"]);
  await expect(page.locator("#found")).toContainText("The recording holds 1 note from the capture.");
  await page.locator("#edit").click();
  await page.locator("#notes .pick").click();
  await expect(page.locator("#note-start")).toHaveValue(/^0(\.0+)? /);
  await expect(page.locator("#note-end")).toHaveValue("9.001 µs");
  const bundle = cliBundle(native, "mso.tickwave", await downloadedSidecar(page));
  expect(saved.equals(bundle), "the ten edges, which lie from 100 µs of the digital channel's own time").toBe(true);
});

test("the Open page's split controls: Choose files offers a folder in its menu, the stage's ⋯ Trim and Shape again, each by the arrows, Escape giving the focus back", async ({ page }) => {
  const body = page.locator("body");
  await page.goto(PAGE);
  // Choose files' ▾: a folder, which opens the folder chooser.
  await menuButton(body, "choose").focus();
  await page.keyboard.press("ArrowDown");
  await expect(menuItems(body, "choose")).toHaveText(["Choose a folder"]);
  await expect(menuItems(body, "choose").first()).toBeFocused();
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), menuItems(body, "choose").first().click()]);
  expect(await chooser.element().getAttribute("id")).toBe("folder");
  await menuButton(body, "choose").click();
  await page.keyboard.press("Escape");
  await expect(menuButton(body, "choose")).toBeFocused();
  await expect(body.locator('[part~="choose-menu"]')).toBeHidden();
  // A capture converted: Save, and the stage's ⋯.
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await menuButton(body, "stage").focus();
  await page.keyboard.press("ArrowDown");
  await expect(menuItems(body, "stage")).toHaveText(["Shape again", "Trim every channel to the selection", "Use the setup of a recording…", "Download the sidecar"]);
  // Shaping: Shape again doesn't apply, and the arrows skip it.
  await expect(menuItems(body, "stage").first()).toHaveAttribute("aria-disabled", "true");
  await expect(menuItems(body, "stage").nth(1)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(menuButton(body, "stage")).toBeFocused();
  // Save's line and the view under it keep their places on the page as a note comes.
  const where = () =>
    page.locator("#saving, #view").evaluateAll((es) =>
      es.map((e) => {
        const b = e.getBoundingClientRect();
        return { x: Math.round(b.x + scrollX), y: Math.round(b.y + scrollY), width: Math.round(b.width) };
      }),
    );
  const at = await where();
  await noteAtA(page, "A note");
  expect(await where()).toEqual(at);
});

test("a saved recording opens on the window its view showed, a capture's and the recording saved from it, and says so", async ({ page }) => {
  const view = page.locator("#stage tickwave-view");
  const shown = () => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  const zoom = (start: number, end: number) => view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start, end]);
  /** The `[view]` table of the hand-written file `recording` bundles, or null. */
  const stored = (recording: Buffer) => {
    const file = join(scratch("tickwave-window-"), "saved.tickwave");
    writeFileSync(file, recording);
    const names = JSON.parse(execFileSync(process.execPath, ["scripts/bundled.ts", file], { encoding: "utf8" })) as string[];
    if (names.length === 0) return null;
    const text = execFileSync(process.execPath, ["scripts/bundled.ts", file, names[0]], { encoding: "utf8" });
    return /\[view\]\n([^[]*)/.exec(text)?.[1].trim() ?? null;
  };
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const whole = await shown();
  await zoom(2000, 6000);
  const saved = await save(page);
  await expect(page.locator("#found")).toContainText("It opens on the window shown.");
  await expect(view).not.toHaveAttribute("shaping");
  await expect.poll(shown).toEqual({ start: 2000, end: 6000 });
  const t = (ticks: number) => timeText(ticks, { num: 10_000_000, den: 1 });
  const at = (start: number, end: number) => `start = "${t(start)}"\nend = "${t(end)}"`;
  expect(stored(saved)).toBe(at(2000, 6000));
  // Pressed again with nothing changed, the same file; elsewhere, that window in its place.
  expect((await save(page)).equals(saved)).toBe(true);
  await zoom(3000, 5000);
  expect(stored(await save(page))).toBe(at(3000, 5000));
  // The whole recording needs no window stored.
  await zoom(whole.start, whole.end);
  expect(stored(await save(page))).toBeNull();
});

test("the next capture takes the last one's setup: its names, order, hidden channel and decoder, which Save writes too", async ({ page }) => {
  const capture = join(DATA, "saleae/identify-swd");
  const list = () => page.locator("#channels tr[data-source] input.name").evaluateAll((es) => es.map((e) => (e as HTMLInputElement).value));
  const view = page.locator("#stage tickwave-view");
  const decoders = () => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id));
  // Kept from one chooser to the next: with nothing listening, Playwright lets Firefox open a real
  // chooser, and while that is up every later one is ignored.
  page.on("filechooser", () => {});
  const use = async (file: string) => {
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), fromPageMenu(page, "stage", "Use the setup of a recording…")]);
    await chooser.setFiles(file);
  };
  // The last capture's recording: SWDIO over SWCLK, SWCLK hidden, SWD on both, digital_3_2 left out.
  const dir = scratch("tickwave-setup-");
  const last = join(dir, "last.tickwave");
  writeFileSync(last, cli(["saleae", capture, "--channel", "digital_3_1=SWDIO", "--channel", "digital_3_0=SWCLK"]));
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(join(REPO, "target/release/tickwave"), ["info", last], { encoding: "utf8" }))![0];
  const hand = `format = "tickwave-annotations/1.1"\nrecording = "last.tickwave"\nrecording_id = "${id}"\n\n[view]\nchannels = ["SWDIO"]\n\n[[decode]]\nid = "swd"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n`;
  writeFileSync(last, cliBundle(readFileSync(last), "last.tickwave", hand));

  await page.goto(PAGE);
  await page.locator("#folder").setInputFiles(capture);
  await converted(page);
  expect(await list()).toEqual(["digital_3_0", "digital_3_1", "digital_3_2"]);
  // A file that's no recording says so, and changes nothing.
  const other = join(dir, "other.tickwave");
  writeFileSync(other, "nothing");
  await use(other);
  await expect(page.locator("#problem")).toContainText("other.tickwave isn't a tickwave recording.");
  expect(await list()).toEqual(["digital_3_0", "digital_3_1", "digital_3_2"]);

  await use(last);
  await expect(page.locator("#setup-said")).toHaveText("2 of 3 channels set up as in last.tickwave, with 1 decoder. The file Save writes hides 1 of them.");
  await expect(page.locator("#problem")).toBeHidden();
  expect(await list()).toEqual(["SWDIO", "SWCLK", "digital_3_2"]);
  await expect(view).toHaveAttribute("channels", "digital_3_1 digital_3_0 digital_3_2");
  expect(await view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names)).toEqual({ digital_3_1: "SWDIO", digital_3_0: "SWCLK" });
  await expect.poll(decoders, { timeout: 20_000 }).toEqual(["swd"]);

  const saved = join(dir, "next.tickwave");
  writeFileSync(saved, await save(page));
  await expect(page.locator("#found")).toContainText("The recording holds 1 decoder from the capture. It opens with 1 channel hidden.");
  const written = execFileSync(process.execPath, ["scripts/bundled.ts", saved, "identify-swd.annotations.toml"], { encoding: "utf8" });
  expect(written).toContain('[view]\nchannels = ["SWDIO", "digital_3_2"]\n');
  expect(written).toContain('inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }');
  // The recording saved is no capture being shaped, which takes none.
  await menuButton(page.locator("body"), "stage").click();
  await expect(menuItems(page.locator("body"), "stage").filter({ hasText: "Use the setup" })).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  // Merged with another recording, it takes no setup: Save's file hides nothing.
  await page.locator("#add-files").setInputFiles("fixtures/energy.tickwave");
  await expect(page.locator("#channels tr.input")).toHaveCount(2);
  await expect(page.locator("#setup-said")).toBeHidden();
  const merged = join(dir, "merged.tickwave");
  writeFileSync(merged, await save(page));
  await expect(page.locator("#found")).not.toContainText("hidden");
  expect(readFileSync(merged).includes("[view]")).toBe(false);
});

test("Save gives one file with the notes in it, as tickwave bundle writes it, on the capture and after a note on the recording it saved", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  // With no notes, the recording as converted.
  const recording = await saveConverted(page);
  const state = page.locator("#edit-state");
  await page.locator("#edit").click();
  await expect(page.locator("#editor")).toBeVisible();
  await expect(state).toHaveText("");
  await noteAtA(page, "Since");
  await expect(state).toHaveText("Changes not saved: Save puts them in the recording");
  // The sidecar downloaded alone isn't in the recording: Save still puts it there.
  const since = await downloadedSidecar(page);
  await expect(state).toHaveText("Downloaded demo-logic.annotations.toml");
  const again = await save(page);
  await expect(state).toHaveText("Saved in demo-logic.tickwave");
  expect(again.equals(cliBundle(recording, "demo-logic.tickwave", since)), "the page's bundle is the CLI's").toBe(true);

  // On the capture: one download, which opens with its note, nothing left to save.
  await fromPageMenu(page, "stage", "Shape again");
  await expect(page.locator("#stage tickwave-view")).toHaveAttribute("shaping", "");
  await noteAtA(page, "Kept");
  const downloads: string[] = [];
  page.on("download", (d) => downloads.push(d.suggestedFilename()));
  const kept = await save(page);
  await expect(page.locator("#stage tickwave-view")).not.toHaveAttribute("shaping");
  await expect(page.locator("#found")).toContainText("The recording holds 1 note from the capture.");
  await page.locator("#edit").click();
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
  await expect(state).toHaveText("");
  expect(downloads).toEqual(["demo-logic.tickwave"]);
  expect(kept.equals(cliBundle(recording, "demo-logic.tickwave", await downloadedSidecar(page))), "the page's bundle is the CLI's").toBe(true);
  // From this computer as anywhere.
  const dir = scratch("escapement-tickwave-bundled-");
  writeFileSync(join(dir, "demo-logic.tickwave"), kept);
  await page.locator("#opener > summary").click();
  await page.locator("#files").setInputFiles(join(dir, "demo-logic.tickwave"));
  await page.locator("#edit").click();
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
});

test("Save pressed straight after a decoder's change has it: one added to a capture, and one taken off the recording saved", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  const d = await addFrom(view, "clock", /^Clock$/);
  await d.locator("select").first().selectOption({ index: 1 });
  const added = page.waitForEvent("download", { timeout: 30_000 });
  await d.getByRole("button", { name: "Save", exact: true }).evaluate((b) => {
    (b as HTMLElement).click();
    document.getElementById("save")!.click();
  });
  expect(await bundledIn(page, added, DECODER)).toEqual(["clock"]);
  await expect(page.locator("#found")).toContainText("The recording holds 1 decoder from the capture.");

  await expect(view.locator(".track-name")).toHaveCount(1);
  await view.locator(".track-name").getByRole("button").first().focus();
  await view.locator(".track-name").getByRole("button", { name: /^More for/ }).click();
  const removed = page.waitForEvent("download", { timeout: 30_000 });
  await menuItems(view, "track").getByText("Remove", { exact: true }).evaluate((b) => {
    (b as HTMLElement).click();
    document.getElementById("save")!.click();
  });
  expect(await bundledIn(page, removed, DECODER)).toEqual([]);
});

test("a note taken while Save writes the file is in the next one", async ({ page }) => {
  // The recording is bundled only once the test lets it.
  await page.addInitScript(() => {
    const w = window as unknown as { hold: Promise<void> | null };
    w.hold = null;
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, ...args: unknown[]) {
      const post = () => (send as (...a: unknown[]) => void).apply(this, args);
      if (w.hold && (args[0] as { op?: string }).op === "bundle") void w.hold.then(post);
      else post();
    } as Worker["postMessage"];
  });
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await saveConverted(page);
  await noteAtA(page, "First");
  await page.evaluate(() => {
    const w = window as unknown as { hold: Promise<void> | null; release: () => void };
    w.hold = new Promise<void>((r) => (w.release = () => ((w.hold = null), r())));
  });
  const first = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  await noteAtA(page, "Second");
  await page.evaluate(() => (window as unknown as { release: () => void }).release());
  expect(await bundledIn(page, first, LABEL)).toEqual(["First"]);
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved: Save puts them in the recording");
  const second = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  expect(await bundledIn(page, second, LABEL)).toEqual(["First", "Second"]);
});

test("Shape again asks before it puts away a note on the recording saved", async ({ page }) => {
  const answer = { yes: false };
  const said = asked(page, answer);
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await saveConverted(page);
  const view = page.locator("#stage tickwave-view");
  await noteAtA(page, "Since");
  await fromPageMenu(page, "stage", "Shape again");
  await expect.poll(() => said).toEqual(["The annotations have changes that aren't saved. Shape again and lose them?"]);
  await expect(view).not.toHaveAttribute("shaping");
  await expect(page.locator("#notes .pick .what")).toHaveText([/Since$/]);
  answer.yes = true;
  await fromPageMenu(page, "stage", "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  // Nothing is left to lose: saved, it shapes again with no question.
  await save(page);
  await expect(view).not.toHaveAttribute("shaping");
  await fromPageMenu(page, "stage", "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  expect(said).toHaveLength(2);
});

test("a decoder alone on a capture is asked about before another is opened or added, and stays through Save and Shape again", async ({ page }) => {
  const said = asked(page, { yes: false });
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  const decoders = () => view.evaluate((v) => ((v as unknown as { decoders?: { decoder: string }[] }).decoders ?? []).map((d) => d.decoder));
  // The worker that writes the decoder into the notes loads for the first one, and comes only once
  // the page has asked and Save is pressed. The one that reads what is chosen meanwhile comes at once.
  let come = () => {};
  const held = new Promise<void>((resolve) => (come = resolve));
  let loads = 0;
  await page.route("**/tickwave-convert-worker.js", async (route) => {
    if (loads++ === 0) await held;
    await route.continue();
  });
  const d = await addFrom(view, "clock", /^Clock$/);
  await d.locator("select").first().selectOption({ index: 1 });
  await d.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(decoders).toEqual(["clock"]);
  await page.locator("#opener > summary").click();
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await expect.poll(() => said).toHaveLength(1);
  await page.locator("#add-files").setInputFiles(join(REPO, "web/fixtures/energy.tickwave"));
  await expect.poll(() => said).toEqual([
    "The annotations have changes that aren't saved. Open another recording and lose them?",
    "The annotations have changes that aren't saved. Add another recording and lose them?",
  ]);
  expect(await decoders()).toEqual(["clock"]);
  const saved = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  come();
  await saved;
  await expect(view).not.toHaveAttribute("shaping");
  await fromPageMenu(page, "stage", "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  await expect.poll(decoders).toEqual(["clock"]);
});

test("a recording from this computer with a sidecar beside it, as it came: Save puts the sidecar in the recording, and its ▾ downloads the sidecar alone", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  const recording = await saveConverted(page);
  await noteAtA(page, "Kept");
  const text = (await downloadedSidecar(page)).replace('recording = "demo-logic.tickwave"', 'recording = "plain.tickwave"');
  const dir = scratch("escapement-tickwave-bundled-");
  writeFileSync(join(dir, "plain.tickwave"), recording);
  writeFileSync(join(dir, "plain.annotations.toml"), text);
  await page.locator("#opener > summary").click();
  await page.locator("#files").setInputFiles([join(dir, "plain.tickwave"), join(dir, "plain.annotations.toml")]);
  await expect(page.locator("#saving")).toBeHidden();
  await page.locator("#edit").click();
  const [alone] = await Promise.all([page.waitForEvent("download"), fromPageMenu(page, "sidecar", "Download the sidecar")]);
  expect(alone.suggestedFilename()).toBe("plain.annotations.toml");
  expect(readFileSync((await alone.path())!, "utf8")).toBe(text);
  const [bundled] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), page.getByRole("button", { name: "Save plain.tickwave", exact: true }).click()]);
  expect(bundled.suggestedFilename()).toBe("plain.tickwave");
  const one = readFileSync((await bundled.path())!);
  expect(one.equals(cliBundle(recording, "plain.tickwave", text)), "the page's bundle is the CLI's").toBe(true);
  await expect(page.locator("#edit-state")).toHaveText("Saved in plain.tickwave");
});

test("Save, for a recorder's file, its annotation parts among its data, writes the copy again as tickwave bundle does", async ({ page }) => {
  // fixtures/energy.tickwave is written through the writer a live recorder uses (crates/format/examples/energy.rs):
  // its annotation part lies before its data's last index pages, so bundling can't keep its bytes and append.
  const recording = readFileSync(join(REPO, "web/fixtures/energy.tickwave"));
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(...tickwaveCommand("info", join(REPO, "web/fixtures/energy.tickwave")), { cwd: REPO, encoding: "utf8" }))![0];
  const text = `format = "tickwave-annotations/1.1"\nrecording = "energy.tickwave"\nrecording_id = "${id}"\n\n[[annotation]]\nid = "kept"\nstart = 100\nlabel = "Kept"\n`;
  const dir = scratch("escapement-tickwave-recorded-");
  writeFileSync(join(dir, "energy.tickwave"), recording);
  writeFileSync(join(dir, "energy.annotations.toml"), text);
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles([join(dir, "energy.tickwave"), join(dir, "energy.annotations.toml")]);
  await page.locator("#edit").click();
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
  const [bundled] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), page.getByRole("button", { name: "Save energy.tickwave", exact: true }).click()]);
  expect(bundled.suggestedFilename()).toBe("energy.tickwave");
  const bytes = readFileSync((await bundled.path())!);
  expect(bytes.equals(cliBundle(recording, "energy.tickwave", text)), "the page's bundle is the CLI's").toBe(true);
  // It opens with the note, its id the recording's.
  writeFileSync(join(dir, "bundled.tickwave"), bytes);
  await page.locator("#opener > summary").click();
  await page.locator("#files").setInputFiles(join(dir, "bundled.tickwave"));
  await page.locator("#edit").click();
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
});

test("a channel's exact times are behind its Time, which opens and closes them as wide either way, and they follow the view's grips while closed", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const time = page.getByRole("button", { name: "Time of libsigrok.D1", exact: true });
  const moved = page.getByLabel("Move libsigrok.D1 by", { exact: true });
  await expect(time).toHaveAttribute("aria-expanded", "false");
  await expect(moved).toBeHidden();
  // A grip's keys move the channel: the closed field follows.
  const view = page.locator("#stage tickwave-view");
  await view.locator('.grip[aria-label^="Move libsigrok.D1,"]').focus();
  await page.keyboard.press("ArrowRight");
  await expect(moved).not.toHaveValue("");
  // Pressed, it stays where it was, and so does the row's name: the times open under them.
  const at = () =>
    page.locator('#channels tr[data-source="libsigrok.D1"]').evaluate((tr) =>
      [tr.querySelector(".time")!, tr.querySelector("input.name")!].map((e) => {
        const b = e.getBoundingClientRect();
        return [Math.round(b.x + scrollX), Math.round(b.y + scrollY), Math.round(b.width)];
      }),
    );
  const before = await at();
  await time.click();
  await expect(time).toHaveAttribute("aria-expanded", "true");
  expect(await at()).toEqual(before);
  await expect(time.locator(".swap > span:not(.off)")).toHaveText("Time ▾");
  await expect(moved).toBeVisible();
  await time.click();
  await expect(moved).toBeHidden();
  await expect(time.locator(".swap > span:not(.off)")).toHaveText("Time ▸");
});
