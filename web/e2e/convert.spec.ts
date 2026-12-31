// The converter on the site's Open page, built into dist/site/. A capture converts at once with every
// channel, and Save converts it again with the table's settings when they change anything. Each conversion's saved file must be the CLI's, byte
// for byte, from the same capture and settings (../test/cli.ts).

import { test, expect, type Download, type Page } from "@playwright/test";
import { about, another, entry, facts, factsSay, fromName, refused, saveAlone, sendFile, storing } from "./corner.ts";
import { addFrom, menuButton, menuItems, openTimes } from "./menus.ts";
import { notesBeside } from "./lists.ts";
import { addNote, channel, editNote, ends, figureIs, figureName, figures, label, newRole, noteButton, press, put, spread, typeEnd, UNPLACED } from "./note.ts";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";
import { v0Copy } from "../test/saleae-v0.ts";
import { timeText } from "../../site/editor-fields.ts";
import { SIDECAR_ALONE } from "../../site/files.ts";
import { englishOf } from "../src/tr.ts";
import { openMeasure, saidOf } from "./measures.ts";
import { details } from "./shelf.ts";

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
  await expect(page.locator(".take-row")).toHaveCount(0);
  await fromName(page, "Shape again");
  await expect(page.locator("#save-as")).toHaveValue("swd50-cut");
  await expect(page.locator(".take-row[data-source]")).toHaveText(["analog_0", "analog_1", /^digital_4_0\s*still$/]);
  await expect(page.getByLabel("Unit for analog_0")).toHaveValue("V");
  await page.getByLabel("Name for analog_0").fill("VTREF");
  await page.getByLabel("Name for analog_1").fill("I");
  await page.getByLabel("Unit for analog_1").fill("mA");
  await page.getByLabel("Name for digital_4_0").fill("SWCLK");
  const saved = await save(page);
  await expect(page.locator("#save")).toBeHidden();
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Downloaded swd50-cut.tickwave");
  await factsSay(page, "Stored", "VTREF (12 bits) and I (10 bits) are stored exactly, as whole-number codes.");
  const native = cli(["saleae", join(DATA, "saleae/swd50-cut"), "--channel", "analog_0=VTREF", "--channel", "analog_1=I", "--channel", "digital_4_0=SWCLK", "--unit", "I=mA"]);
  expect(saved.equals(native), "the saved recording is the CLI's").toBe(true);
  // The recording saved opens, with its facts; Shape again brings the settings back as they were.
  await factsSay(page, "Channels", "VTREF (analog, V), I (analog, mA), SWCLK");
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await expect(page.locator("#stage tickwave-view")).not.toHaveAttribute("shaping");
  await fromName(page, "Shape again");
  await expect(page.getByLabel("Name for analog_0")).toHaveValue("VTREF");
  await expect(page.locator("#stage tickwave-view")).toHaveAttribute("shaping", "");
});

test("a version 0 Saleae export: the page asks for the rate it doesn't record, infers it when left empty, and takes one given", async ({ page }) => {
  const v0 = v0Copy(join(DATA, "saleae/identify-swd"), join(scratch("tickwave-v0-"), "identify-swd-v0"));
  await page.goto(PAGE);
  await page.locator("#folder").setInputFiles(v0);
  // The first conversion infers the rate; the line under the rows then says so, and leads to it.
  const inferred = await saveConverted(page);
  const channels = ["--channel", "digital_3_0=digital_3_0", "--channel", "digital_3_1=digital_3_1", "--channel", "digital_3_2=digital_3_2"];
  await fromName(page, "Shape again");
  await expect(page.locator("#save-as")).toHaveValue("identify-swd-v0");
  const rate = page.getByLabel("Sample rate");
  const missing = page.locator("#rate-missing");
  await expect(missing).toContainText("doesn't record its digital channels' sample rate");
  await missing.getByRole("button", { name: "Give it…" }).click();
  await expect(rate).toBeFocused();
  await expect(rate).toHaveValue("");
  await expect(rate).toHaveAccessibleDescription(/doesn't record its digital channels' sample rate/);
  expect(inferred.equals(cli(["saleae", v0, ...channels])), "the inferred rate's recording is the CLI's").toBe(true);
  await factsSay(page, "Sample rate", "inferred from the edges");
  await missing.getByRole("button").click();
  await rate.fill("500M");
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toContainText("off the sample grid");
  await missing.getByRole("button").click();
  await rate.fill("1G");
  const given = await save(page);
  expect(given.equals(cli(["saleae", v0, ...channels, "--rate", "1G"])), "the given rate's recording is the CLI's").toBe(true);
  await factsSay(page, "Sample rate", "given when it was converted");
  // An export that records its rate asks for none.
  await another(page);
  await page.locator("#folder").setInputFiles(join(DATA, "saleae/swd50-cut"));
  await converted(page);
  await expect(page.locator("#save-as")).toHaveValue("swd50-cut");
  await expect(missing).toBeHidden();
  await about(page);
  await expect(rate).toBeHidden();
});

test("one chooser: a capture converts and shows the converter's settings, and a recording chosen after it opens in their place", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await expect(page.locator("#save-as")).toHaveValue("demo-logic");
  await expect(page.locator(".take-row").first()).toBeVisible();
  await another(page);
  await page.locator("#files").setInputFiles("fixtures/identify-swd.tickwave");
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await factsSay(page, "Channels", "SWCLK, SWDIO");
  await expect(page.locator(".take-row")).toHaveCount(0);
  await expect(page.locator("#save")).toBeHidden();
  // And a capture after a recording puts the recording away.
  await another(page);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await expect(page.locator(".take-row").first()).toBeVisible();
  await factsSay(page, "From", "vcd, demo-logic.vcd");
});

test("a sigrok file with a channel left out, one renamed, a title, metadata and other encoding", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await converted(page);
  await expect(page.locator("#save-as")).toHaveValue("demo-mixed");
  await page.getByLabel("Take D0").uncheck();
  await page.getByLabel("Name for A1").fill("I");
  await storing(page);
  await page.locator("#title").fill("demo, mixed");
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
  await expect(page.locator("#save-as")).toHaveValue("demo-logic");
  expect(saved.equals(cli(["vcd", join(DATA, "import/demo-logic.vcd")])), "the saved recording is the CLI's").toBe(true);
});

test("a CSV file converts, and the line under its rows names a column whose times are uneven; one that can't be read is refused with the row and column", async ({ page }) => {
  const dir = scratch("tickwave-csv-");
  const table = (name: string, text: string) => {
    writeFileSync(join(dir, name), text);
    return join(dir, name);
  };
  await page.goto(PAGE);
  const scope = table("scope.csv", "Time [ms],Trigger,VBUS (V),Temp (V)\n0,0,4.9,1.5\n0.5,1,5.1,\n1,1,5.0,1.6\n1.5,0,5.0,1.7\n");
  await page.locator("#files").setInputFiles(scope);
  await converted(page);
  await expect(page.locator("#save-as")).toHaveValue("scope");
  await expect(page.locator("#source-facts")).toHaveText("a CSV table, with 2 channels tickwave can take.");
  await expect(page.locator("#skipped")).toHaveText("Left out: Temp: its samples do not lie evenly in time, and an analog channel's have to.");
  const saved = await save(page);
  expect(saved.equals(cli(["csv", scope])), "the saved recording is the CLI's").toBe(true);

  const problem = page.locator("#refused");
  await page.locator("#files").setInputFiles(table("log.csv", "Time [s],D\n0,1\nend,0\n"));
  await expect(problem).toContainText('log.csv couldn\'t be read: row 3, column 1: "end" is no time, which is a number, such as 0.0015');
  await page.locator("#files").setInputFiles(table("clock.csv", "When,D\n2026-12-25 10:00,1\n"));
  await expect(problem).toContainText(/clock\.csv couldn't be read: row 2, column 1: "2026-12-25 10:00" is no time/);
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
  await expect(refused(page)).toHaveText(/^There's nothing here to open or convert/);
  const sal = join(dir, "session.sal");
  writeFileSync(sal, "PK");
  await page.locator("#files").setInputFiles(sal);
  await expect(refused(page)).toHaveText(/^tickwave doesn't read Logic 2's own .sal files\..*Export Raw Data/);
  const dsl = join(dir, "bench.dsl");
  writeFileSync(dsl, "PK");
  await page.locator("#files").setInputFiles(dsl);
  await expect(refused(page)).toHaveText(/^tickwave doesn't read DSView's own .dsl files\. In DSView, open bench\.dsl, choose File, then Export/);
  await page.locator("#files").setInputFiles([join(DATA, "import/marker.sr"), join(DATA, "import/marker.vcd")]);
  await expect(refused(page)).toHaveText(/^Choose one capture at a time/);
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
  await expect(page.locator(".take-row[data-source]")).toHaveCount(1);
  await expect(page.locator("#skipped")).toHaveText(/^Left out: analog_9\.bin: .*not a Saleae binary export/);

  await page.getByLabel("Take digital_3_0").uncheck();
  await page.locator("#save").click();
  await expect(problem).toHaveText("Take at least one channel.");
  await page.getByLabel("Take digital_3_0").check();
  await page.getByLabel("Name for digital_3_0").fill("SWCLK");
  await storing(page);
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
  await expect(refused(page)).toHaveText(englishOf(SIDECAR_ALONE));
  await page.keyboard.press("Escape");
  expect(asked).toEqual([]);
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await expect(page.locator("#notes li")).toHaveCount(1);
  await openTimes(page, "libsigrok.D1");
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
  await expect(page.locator("#problem")).toHaveText("D1: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms.");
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
  await storing(page);
  const block = page.locator("#block");
  const downloads: unknown[] = [];
  page.on("download", (d) => downloads.push(d));
  await block.fill("2049");
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toHaveText("Block size is a whole number of KiB from 1 to 2048.");
  await expect(block).toBeFocused();
  await expect(block).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#running")).toBeHidden();
  expect(downloads).toHaveLength(0);
  // Put right while another check answers first, the field's mark goes all the same.
  await block.fill("2048");
  const name = page.getByLabel(/^Name for /).first();
  await name.fill("libsigrok.D7");
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toHaveText("Two channels are named libsigrok.D7: each needs its own name.");
  await expect(block).toHaveAttribute("aria-invalid", "false");
  await name.fill("");
  const saved = await save(page);
  await expect(block).toHaveAttribute("aria-invalid", "false");
  await expect(page.locator("#problem")).toBeHidden();
  expect(saved.equals(cli(["vcd", vcd, "--block-kib", "2048"])), "the saved recording is the CLI's").toBe(true);
});

test("a capture whose analog channels have no unit says so over the table, pointing at Unit, and the list at A says so; how each is stored is said in words", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await converted(page);
  await expect(page.locator("#source-facts")).toHaveText("a sigrok session, with 14 channels tickwave can take. A0 and A1 have no unit in the capture: type one under Unit to give their values one.");
  await factsSay(page, "Stored", "A0 (1 bit) is stored exactly, as whole-number codes. A1 is stored as 32-bit floating point, to about 7 significant digits.");
  // Cursor A on the plot: each analog channel's row says it has no unit.
  const view = page.locator("#stage tickwave-view");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await openMeasure(view);
  for (const name of ["A0", "A1"]) await expect.poll(saidOf(view, name)).toMatch(/^−?[\d.]+( [a-zµ])? \(no unit\)$/);
});

test("a channel renamed at its row has its new name in the view as it is typed, with no new shape; one box over the rows takes every channel or none, and those not taken are drawn pale", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { shapes: number };
    w.shapes = 0;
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
  await expect.poll(() => view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names)).toEqual({ digital_3_0: "SWCLK" });
  // The summary's line names it so too.
  await expect(view.locator('[part~="fact-channels"]')).toHaveText("3 channels: SWCLK, digital_3_1, digital_3_2");
  expect(await shapes()).toBe(before);
  // One box over the rows puts every one out, then in again, and says how many are kept.
  const all = page.locator(".take-all");
  const takes = () => page.locator(".take-row input.take").evaluateAll((cs) => cs.map((c) => (c as HTMLInputElement).checked));
  await expect(all).toHaveText("3 of 3 kept");
  /** The darkest that the trace of the row `at` from the top is drawn on white, 0 for black. */
  const darkest = (at: number) =>
    view.evaluate((v, at) => {
      const [canvas, grips] = [v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!, [...v.shadowRoot!.querySelectorAll(".grip")]];
      const [c, g] = [canvas.getBoundingClientRect(), grips.map((e) => e.getBoundingClientRect()).sort((a, b) => a.y - b.y)[at]];
      const px = canvas.width / c.width;
      const { data } = canvas.getContext("2d")!.getImageData((c.width / 2) * px, (g.y - c.y) * px, (c.width / 3) * px, g.height * px);
      let least = 255;
      for (let i = 0; i < data.length; i += 4) least = Math.min(least, 255 - ((255 - data[i]) * data[i + 3]) / 255);
      return least;
    }, at);
  const ink = await darkest(1);
  await all.locator("input").click();
  expect(await takes()).toEqual([false, false, false]);
  await expect.poll(() => darkest(1)).toBeGreaterThan(ink + 60);
  await expect(all).toHaveText("0 of 3 kept");
  await page.locator(".take-row input.take").nth(1).check();
  await expect(all).toHaveText("1 of 3 kept");
  await expect(all.locator("input")).toHaveJSProperty("indeterminate", true);
  await expect.poll(() => darkest(1)).toBe(ink);
  await expect.poll(() => darkest(0)).toBeGreaterThan(ink + 60);
  await all.locator("input").click();
  expect(await takes()).toEqual([true, true, true]);
  await expect(all).toHaveText("3 of 3 kept");
});

test("a converted capture takes notes and decoders, and Save puts them in the recording it writes: a note moves with its channel, the rest keep their time, a decoder stays on the channels kept", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  // A tick is 100 ns, the VCD's timescale.
  const t = (ticks: number) => String(timeText(ticks, { num: 10_000_000, den: 1 }));
  const cursors = () => view.evaluate((v) => (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors);
  // One begun at A alone is a point.
  const note = async (says: string, start: number, end: number | null, on: string | null) => {
    await view.locator(".plot").focus();
    if ((await cursors()).a !== null) await page.keyboard.press("Escape");
    await expect.poll(async () => (await cursors()).a).toBeNull();
    if (end === null) await page.keyboard.press("Enter");
    await noteButton(page.locator("tickwave-view")).click();
    if (end !== null) await spread(view);
    await label(view).fill(says);
    await typeEnd(view, "A", t(start));
    if (end !== null) await typeEnd(view, "B", t(end));
    if (on) await channel(view, `libsigrok.${on}`).check();
    await put(view);
  };
  await note("On D1", 5000, 6000, "D1");
  await note("On none", 5000, null, null);
  await note("Before D2's kept", 1000, null, "D2");
  await notesBeside(page);
  await expect(page.locator("#notes li")).toHaveCount(3);
  // Still being made, it is saved whole, notes and all, and not sent.
  await expect(page.locator("#save")).toHaveAttribute("title", "Save demo-logic.tickwave");
  await expect(menuButton(page.locator("body"), "stage")).toBeHidden();
  await expect(page.locator("#send")).toBeHidden();
  const pick = (id: string) => page.locator("#notes .pick").filter({ hasText: id });
  await editNote(page, view, "on-d1");
  await expect(ends(view)).toHaveText(`${t(5000)} to ${t(6000)}`);

  // A clock on D1, and one on D7, which Save leaves out.
  for (const channel of ["libsigrok.D1", "libsigrok.D7"]) {
    const d = await addFrom(view, "clock", /^Clock$/);
    await d.locator("select").first().selectOption(channel);
    await d.getByRole("button", { name: "Put it on", exact: true }).click();
    await expect(d).toBeHidden();
  }
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(2);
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
  // The note on D1 moves with it, in the form, the page's list and the view; the file holds it
  // where it was.
  await expect(ends(view)).toHaveText(`${t(4990)} to ${t(5990)}`);
  const file = () => view.evaluate((v) => (v as unknown as { annotationsText: string }).annotationsText);
  await label(view).fill("On D1 alone");
  await put(view);
  await expect.poll(file).toContain(`id = "on-d1"\nstart = "${t(5000)}"\nend = "${t(6000)}"\nchannels = ["libsigrok.D1"]\nlabel = "On D1 alone"\n`);
  // On D3 as well, which lies apart from D1, it stays where it was drawn, and on D1 alone again it's back.
  await editNote(page, view, "on-d1");
  await channel(view, "libsigrok.D3").check();
  await put(view);
  await expect.poll(file).toContain(`id = "on-d1"\nstart = "${t(4990)}"\nend = "${t(5990)}"\nchannels = ["libsigrok.D1", "libsigrok.D3"]\n`);
  await editNote(page, view, "on-d1");
  await channel(view, "libsigrok.D3").uncheck();
  await label(view).fill("On D1");
  await put(view);
  await expect.poll(file).toContain(`id = "on-d1"\nstart = "${t(5000)}"\nend = "${t(6000)}"\nchannels = ["libsigrok.D1"]\nlabel = "On D1"\n`);
  await expect(pick("on-d1").locator(".when")).toHaveText(`${t(4990)} to ${t(5990)}`);
  await expect(pick("on-none").locator(".when")).toHaveText(t(5000));
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("on-d1"));
  const w = await view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  expect((w.start + w.end) / 2).toBe(5490);
  await pick("on-none").click();
  await pick("on-d1").click();
  await expect(details(view).locator(".spans .link")).toHaveText(t(4990));

  await save(page);
  await expect(page.locator("#found")).toContainText("The recording holds 3 notes and 1 decoder from the capture, 1 outside what was kept. Left out: 1 decoder on channels not kept.");
  await expect(view).not.toHaveAttribute("shaping");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id))).toEqual(["clock"]);
  await notesBeside(page);
  await expect(page.locator("#notes li")).toHaveCount(3);
  await expect(page.locator("#save")).toBeHidden();
  const contentId = (await facts(page))["Content id"];
  const [d] = await Promise.all([page.waitForEvent("download"), saveAlone(page)]);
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
  await fromName(page, "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  await notesBeside(page);
  await expect(page.locator("#notes li")).toHaveCount(3);
  await expect(pick("on-d1").locator(".when")).toHaveText(`${t(4990)} to ${t(5990)}`);
});

test("a note on several channels moves once they have all moved alike, in the list, on the plot and in the recording Save writes", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  const t = (ticks: number) => String(timeText(ticks, { num: 10_000_000, den: 1 }));
  const note = async (says: string, on: string[]) => {
    await view.locator(".plot").focus();
    await page.keyboard.press("Enter");
    await noteButton(page.locator("tickwave-view")).click();
    await label(view).fill(says);
    await typeEnd(view, "A", t(5000));
    for (const c of on) await channel(view, `libsigrok.${c}`).check();
    await put(view);
  };
  await note("Both", ["D1", "D2"]);
  await note("All", []);
  await notesBeside(page);
  const when = (id: string) => page.locator("#notes .pick").filter({ hasText: id }).locator(".when");
  /** Where the view goes to show the note, in ticks. */
  const shown = (id: string) =>
    view.evaluate(async (v, id) => {
      const it = v as unknown as { show(id: string): Promise<void>; window: { start: number; end: number } };
      await it.show(id);
      return (it.window.start + it.window.end) / 2;
    }, id);
  const move = async (c: string, ticks: string) => {
    await openTimes(page, `libsigrok.${c}`);
    const field = page.getByLabel(`Move libsigrok.${c} by`, { exact: true });
    await field.fill(ticks);
    await field.press("Tab");
  };
  await move("D1", "30");
  await expect(page.getByLabel("Move libsigrok.D1 by", { exact: true })).toHaveValue(/\S/);
  await expect(when("both")).toHaveText(t(5000));
  expect(await shown("both")).toBe(5000);
  const card = details(view).locator('[data-key="start"]');
  await expect(card).toHaveText("500.0 µs");
  await move("D2", "30");
  await expect(when("both")).toHaveText(t(5030));
  await expect(card).toHaveText("503.0 µs");
  expect(await shown("both")).toBe(5030);
  // The channels that stay hold the note on them all.
  await expect(when("all")).toHaveText(t(5000));

  await save(page);
  await expect(page.locator("#found")).toContainText("The recording holds 2 notes from the capture.");
  const [d] = await Promise.all([page.waitForEvent("download"), saveAlone(page)]);
  const text = readFileSync((await d.path())!, "utf8");
  expect(text).toContain(`id = "both"\nstart = "${t(5030)}"\nchannels = ["libsigrok.D1", "libsigrok.D2"]\n`);
  expect(text).toContain(`id = "all"\nstart = "${t(5000)}"\n`);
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

/** The sidecar alone. */
async function downloadedSidecar(page: Page): Promise<string> {
  const [d] = await Promise.all([page.waitForEvent("download"), saveAlone(page)]);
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

/** A note at cursor A labelled `says`. */
async function noteAtA(page: Page, says: string): Promise<void> {
  const view = page.locator("#stage tickwave-view");
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await addNote(view, says);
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
  const view = page.locator("#stage tickwave-view");
  await noteButton(page.locator("tickwave-view")).click();
  await spread(view);
  await label(view).fill("Burst");
  await typeEnd(view, "A", "105 µs");
  await typeEnd(view, "B", "114.001 µs");
  await put(view);
  await notesBeside(page);
  await expect(page.locator("#notes li")).toHaveCount(1);
  await page.getByLabel("Take analog_0", { exact: true }).uncheck();
  const saved = await save(page);
  const native = cli(["saleae", mso, "--channel", "digital_0=digital_0", "--keep", "digital_0=100us..110us"]);
  await expect(page.locator("#found")).toContainText("The recording holds 1 note from the capture.");
  await editNote(page, view, "burst");
  await expect(ends(view)).toHaveText(/^0(\.0+)?\s\S+ to 9\.001\sµs$/);
  await press(view, "cancel").click();
  const bundle = cliBundle(native, "mso.tickwave", await downloadedSidecar(page));
  expect(saved.equals(bundle), "the ten edges, which lie from 100 µs of the digital channel's own time").toBe(true);
});

test("the Open page's split controls: Choose files offers a folder in its menu, and Save, once a recording is changed, more ways to save, each by the arrows, Escape giving the focus back", async ({ page }) => {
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
  // A note on a recording from this computer: Save, and its ▾. The one that can't be sent is left out.
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  await noteAtA(page, "First");
  await menuButton(body, "stage").focus();
  await page.keyboard.press("ArrowDown");
  await expect(menuItems(body, "stage")).toHaveText(["Discard the changes", "Save the notes and decoders on their own…"]);
  await expect(menuItems(body, "stage").first()).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(menuButton(body, "stage")).toBeFocused();
});

test("the corner and the view keep their places as Save comes and goes: nothing moves as a note is written, nor as it is saved", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles("fixtures/energy.tickwave");
  await expect(page.locator("#name")).toBeVisible();
  await expect(page.locator(".corner button:visible", { hasText: "Note" })).toBeVisible();
  const where = () =>
    page.locator("#name, #send, #view, .corner button:visible").evaluateAll((es) =>
      es.map((e) => {
        const b = e.getBoundingClientRect();
        return { x: Math.round(b.x + scrollX), y: Math.round(b.y + scrollY), width: Math.round(b.width) };
      }),
    );
  const at = await where();
  await noteAtA(page, "A note");
  await expect(page.locator("#save")).toBeVisible();
  expect(await where()).toEqual(at);
  await save(page);
  await expect(page.locator("#edit-state")).toHaveText("Saved");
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
  // Sent with nothing changed, the same file; elsewhere, that window in its place.
  const sent = async () => {
    const [d] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), sendFile(page)]);
    return readFileSync(await d.path());
  };
  expect((await sent()).equals(saved)).toBe(true);
  await zoom(3000, 5000);
  expect(stored(await sent())).toBe(at(3000, 5000));
  // The whole recording needs no window stored.
  await zoom(whole.start, whole.end);
  expect(stored(await sent())).toBeNull();
});

test("the next capture takes the last one's setup: its names, order, hidden channel and decoder, which Save writes too, without the channel that one left out", async ({ page }) => {
  const capture = join(DATA, "saleae/identify-swd");
  /** The names its channels get, in the capture's order. */
  const list = () => page.locator(".take-row").evaluateAll((es) => es.map((e) => e.querySelector<HTMLInputElement>("input.name")!.value || (e as HTMLElement).dataset.source!));
  const view = page.locator("#stage tickwave-view");
  const decoders = () => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id));
  // Kept from one chooser to the next: with nothing listening, Playwright lets Firefox open a real
  // chooser, and while that is up every later one is ignored.
  page.on("filechooser", () => {});
  const use = async (file: string) => {
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), fromName(page, "Take names and decoders from a recording…")]);
    await chooser.setFiles(file);
  };
  // The last capture's recording: SWDIO over SWCLK, SWCLK hidden, SWD on both, digital_3_2 left out.
  const dir = scratch("tickwave-setup-");
  const last = join(dir, "last.tickwave");
  writeFileSync(last, cli(["saleae", capture, "--channel", "digital_3_1=SWDIO", "--channel", "digital_3_0=SWCLK"]));
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(join(REPO, "target/release/tickwave"), ["info", last], { encoding: "utf8" }))![0];
  const hand = `format = "tickwave-annotations/1.4"\nrecording = "last.tickwave"\nrecording_id = "${id}"\n\n[view]\nchannels = ["SWDIO"]\nhidden_decoders = ["swd"]\n\n[[decode]]\nid = "swd"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n`;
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

  // Those the reader left out and that recording has come back, and one it doesn't have is left out.
  const taken = () => page.locator(".take-row input.take:checked").evaluateAll((es) => es.map((e) => e.closest<HTMLElement>(".take-row")!.dataset.source!));
  for (const key of ["digital_3_0", "digital_3_1"]) await page.locator(`.take-row[data-source="${key}"] input.take`).uncheck();
  await expect(page.locator(".take-all")).toHaveText("1 of 3 kept");
  await use(last);
  await expect(page.locator("#setup-said")).toHaveText("2 of 3 channels set up as in last.tickwave, with 1 decoder, hidden, and the other channel left out. The file Save writes hides 1 of the 2.");
  await expect(page.locator("#problem")).toBeHidden();
  expect(await list()).toEqual(["SWCLK", "SWDIO", "digital_3_2"]);
  expect(await taken()).toEqual(["digital_3_0", "digital_3_1"]);
  await expect(page.locator(".take-all")).toHaveText("2 of 3 kept");
  await expect(view).toHaveAttribute("channels", "digital_3_1 digital_3_0 digital_3_2");
  expect(await view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names)).toEqual({ digital_3_1: "SWDIO", digital_3_0: "SWCLK" });
  await expect.poll(decoders, { timeout: 20_000 }).toEqual(["swd"]);
  await expect(view.locator('[part~="foot-button"][data-key="decoder swd"]')).toBeVisible();
  await expect(view.locator('[part~="row-name"]').getByRole("button", { name: "SWD", exact: true })).toHaveCount(0);

  const saved = join(dir, "next.tickwave");
  writeFileSync(saved, await save(page));
  await expect(page.locator("#found")).toContainText("The recording holds 1 decoder from the capture. It opens with 1 channel and 1 decoder hidden.");
  const written = execFileSync(process.execPath, ["scripts/bundled.ts", saved, "identify-swd.annotations.toml"], { encoding: "utf8" });
  expect(written).toContain('[view]\nchannels = ["SWDIO"]\nhidden_decoders = ["swd"]\n');
  expect(written).toContain('inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }');
  // The recording saved is no capture being shaped, which takes none.
  await about(page);
  await expect(entry(page, "Shape again")).toBeVisible();
  await expect(entry(page, "Take names and decoders from a recording…")).toHaveCount(0);
  await page.keyboard.press("Escape");
  // Merged with another recording, it takes no setup: Save's file hides no channel. The decoder hidden
  // on it goes along so.
  await page.locator("#add-files").setInputFiles("fixtures/energy.tickwave");
  await expect(page.locator(".take-head")).toHaveCount(2);
  await expect(page.locator("#setup-said")).toBeHidden();
  const merged = join(dir, "merged.tickwave");
  writeFileSync(merged, await save(page));
  await expect(page.locator("#found")).toContainText("What came along: 1 decoder on identify-swd.tickwave; 5 notes on energy.tickwave. It opens with 1 decoder hidden.");
  expect(execFileSync(process.execPath, ["scripts/bundled.ts", merged, "identify-swd+energy.annotations.toml"], { encoding: "utf8" })).toContain('[view]\nhidden_decoders = ["swd"]\n');
});

test("Save gives one file with the notes in it, as tickwave bundle writes it, on the capture and after a note on the recording it saved", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  // With no notes, the recording as converted.
  const recording = await saveConverted(page);
  const state = page.locator("#edit-state");
  const saver = page.locator("#save");
  await expect(saver).toBeHidden();
  await noteAtA(page, "Since");
  await expect(saver).toHaveAttribute("title", "Save the notes, the decoders, the persistence views and how it opens in demo-logic.tickwave");
  await expect(page.locator("#name")).toHaveClass(/unsaved/);
  // The sidecar saved on its own leaves nothing to save; the file sent has it in it.
  const since = await downloadedSidecar(page);
  await expect(state).toHaveText("Saved");
  await expect(state).toHaveAttribute("title", "Downloaded demo-logic.annotations.toml");
  await expect(saver).toBeHidden();
  const [d] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), sendFile(page)]);
  const again = readFileSync(await d.path());
  await expect(state).toHaveAttribute("title", "Saved in demo-logic.tickwave");
  await expect(saver).toBeHidden();
  await expect(page.locator("#name")).not.toHaveClass(/unsaved/);
  expect(again.equals(cliBundle(recording, "demo-logic.tickwave", since)), "the page's bundle is the CLI's").toBe(true);

  // On the capture: one download, which opens with its note, nothing left to save.
  page.once("dialog", (d) => void d.accept());
  await fromName(page, "Shape again");
  await expect(page.locator("#stage tickwave-view")).toHaveAttribute("shaping", "");
  await noteAtA(page, "Kept");
  const downloads: string[] = [];
  page.on("download", (d) => downloads.push(d.suggestedFilename()));
  const kept = await save(page);
  await expect(page.locator("#stage tickwave-view")).not.toHaveAttribute("shaping");
  await expect(page.locator("#found")).toContainText("The recording holds 1 note from the capture.");
  await notesBeside(page);
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
  await expect(saver).toBeHidden();
  expect(downloads).toEqual(["demo-logic.tickwave"]);
  expect(kept.equals(cliBundle(recording, "demo-logic.tickwave", await downloadedSidecar(page))), "the page's bundle is the CLI's").toBe(true);
  // From this computer as anywhere.
  const dir = scratch("escapement-tickwave-bundled-");
  writeFileSync(join(dir, "demo-logic.tickwave"), kept);
  await another(page);
  await page.locator("#files").setInputFiles(join(dir, "demo-logic.tickwave"));
  await expect(page.locator("#editor")).toBeHidden();
  await notesBeside(page);
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
});

test("Save pressed straight after a decoder's change has it: one added to a capture, and the file sent with one taken off the recording saved", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  const d = await addFrom(view, "clock", /^Clock$/);
  await d.locator("select").first().selectOption({ index: 1 });
  const added = page.waitForEvent("download", { timeout: 30_000 });
  await d.getByRole("button", { name: "Put it on", exact: true }).evaluate((b) => {
    (b as HTMLElement).click();
    document.getElementById("save")!.click();
  });
  expect(await bundledIn(page, added, DECODER)).toEqual(["clock"]);
  await expect(page.locator("#found")).toContainText("The recording holds 1 decoder from the capture.");

  await expect(view.locator(".track-name")).toHaveCount(1);
  await view.locator(".track-name > button.name").click();
  const removed = page.waitForEvent("download", { timeout: 30_000 });
  await view.getByRole("dialog").getByRole("button", { name: "Take it off", exact: true }).evaluate((b) => {
    (b as HTMLElement).click();
    document.getElementById("send-file")!.click();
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
  await expect(page.locator("#name")).toHaveClass(/unsaved/);
  await expect(page.locator("#edit-state")).toHaveText("");
  const second = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  expect(await bundledIn(page, second, LABEL)).toEqual(["First", "Second"]);
});

test("Save pressed just after Shape again, with the notes kept from the last Save still being read, has them", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  await noteAtA(page, "First");
  const first = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  expect(await bundledIn(page, first, LABEL)).toEqual(["First"]);
  // The worker that reads the notes comes only once Save is pressed.
  let come = () => {};
  const held = new Promise<void>((resolve) => (come = resolve));
  await page.route("**/tickwave-convert-worker.js", async (route) => {
    await held;
    await route.continue();
  });
  await fromName(page, "Shape again");
  await expect(page.locator("#stage tickwave-view")).toHaveAttribute("shaping", "");
  const second = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  come();
  expect(await bundledIn(page, second, LABEL)).toEqual(["First"]);
});

test("a note on a capture keeps the figure it states and the role it paints with through Save", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await noteButton(view).click();
  await label(view).fill("The clock");
  await press(view, "more").click();
  await figureName(figures(view).first()).fill("asked");
  await figureIs(figures(view).first()).fill("50 MHz");
  await press(view, "new-role").click();
  await newRole(view).fill("The bootloader");
  await put(view);
  const saved = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  expect(await bundledIn(page, saved, /^(\[\[role\]\]|name = .*|label = .*|paint = .*|values = .*)$/gm)).toEqual([
    "[[role]]",
    'name = "the_bootloader"',
    'label = "The bootloader"',
    'label = "The clock"',
    'paint = "the_bootloader"',
    'values = { asked = "50 MHz" }',
  ]);
});

test("Save on a capture waits for the note being written, and until the recording has taken its place, the view does", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await noteButton(view).click();
  await label(view).fill("Half written");
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toContainText("Add the note you're writing first, or drop it.");
  await expect(label(view)).toHaveValue("Half written");
  await put(view);
  // Under another name it's converted again, by a worker that comes once a note has been tried meanwhile.
  await page.locator(".take-row input.name").first().fill("Clock");
  let come = () => {};
  const held = new Promise<void>((resolve) => (come = resolve));
  await page.route("**/tickwave-convert-worker.js", async (route) => {
    await held;
    await route.continue();
  });
  const note = (await noteButton(view).boundingBox())!;
  const saved = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  await expect(page.locator("#running")).toBeVisible();
  await page.mouse.click(note.x + note.width / 2, note.y + note.height / 2);
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await expect(label(view)).toHaveCount(0);
  come();
  expect(await bundledIn(page, saved, LABEL)).toEqual(["Half written"]);
  // The recording saved takes notes as any does.
  await expect(view).not.toHaveAttribute("shaping");
  await noteAtA(page, "Since");
});

test("Save on a capture waits for a note that has no place yet as for any half written, and keeps its words", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  await noteButton(view).click();
  await label(view).fill("Half written");
  await expect(ends(view)).toHaveText(UNPLACED);
  await page.locator("#save").click();
  await expect(page.locator("#problem")).toContainText("Add the note you're writing first, or drop it.");
  await expect(label(view)).toHaveValue("Half written");
  await expect(ends(view)).toHaveText(UNPLACED);
});

test("Shape again asks before it puts away a note on the recording saved", async ({ page }) => {
  const answer = { yes: false };
  const said = asked(page, answer);
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await saveConverted(page);
  const view = page.locator("#stage tickwave-view");
  await noteAtA(page, "Since");
  await fromName(page, "Shape again");
  await expect.poll(() => said).toEqual(["The annotations have changes that aren't saved. Shape again and lose them?"]);
  await expect(view).not.toHaveAttribute("shaping");
  await notesBeside(page);
  await expect(page.locator("#notes .pick .what")).toHaveText([/Since$/]);
  answer.yes = true;
  await fromName(page, "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  // Nothing is left to lose: saved, it shapes again with no question.
  await save(page);
  await expect(view).not.toHaveAttribute("shaping");
  await fromName(page, "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  expect(said).toHaveLength(2);
  // What was saved on the recording since is in its file, and not on the capture.
  await save(page);
  await expect(view).not.toHaveAttribute("shaping");
  await noteAtA(page, "Later");
  await save(page);
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await fromName(page, "Shape again");
  await expect.poll(() => said.slice(2)).toEqual(["The annotations saved since aren't on the capture. Shape again without them?"]);
});

test("a decoder alone on a capture is asked about before another is opened, and stays through Save and Shape again", async ({ page }) => {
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
  await d.getByRole("button", { name: "Put it on", exact: true }).click();
  await expect.poll(decoders).toEqual(["clock"]);
  await another(page);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await expect.poll(() => said).toEqual(["The annotations have changes that aren't saved. Open another recording and lose them?"]);
  expect(await decoders()).toEqual(["clock"]);
  const saved = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator("#save").click();
  come();
  await saved;
  await expect(view).not.toHaveAttribute("shaping");
  await fromName(page, "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  await expect.poll(decoders).toEqual(["clock"]);
});

test("a recording from this computer with a sidecar beside it, as it came: nothing is unsaved, the file sent has the sidecar in it, and the name downloads the sidecar alone", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  const recording = await saveConverted(page);
  await noteAtA(page, "Kept");
  const text = (await downloadedSidecar(page)).replace('recording = "demo-logic.tickwave"', 'recording = "plain.tickwave"');
  const dir = scratch("escapement-tickwave-bundled-");
  writeFileSync(join(dir, "plain.tickwave"), recording);
  writeFileSync(join(dir, "plain.annotations.toml"), text);
  await another(page);
  await page.locator("#files").setInputFiles([join(dir, "plain.tickwave"), join(dir, "plain.annotations.toml")]);
  await expect(page.locator("#name")).toHaveText("plain");
  await expect(page.locator("#save")).toBeHidden();
  const [alone] = await Promise.all([page.waitForEvent("download"), saveAlone(page)]);
  expect(alone.suggestedFilename()).toBe("plain.annotations.toml");
  expect(readFileSync((await alone.path())!, "utf8")).toBe(text);
  const [bundled] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), sendFile(page)]);
  expect(bundled.suggestedFilename()).toBe("plain.tickwave");
  const one = readFileSync((await bundled.path())!);
  expect(one.equals(cliBundle(recording, "plain.tickwave", text)), "the page's bundle is the CLI's").toBe(true);
});

test("the file sent, for a recorder's file, its annotation parts among its data, writes the copy again as tickwave bundle does", async ({ page }) => {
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
  await notesBeside(page);
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
  const [bundled] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), sendFile(page)]);
  expect(bundled.suggestedFilename()).toBe("energy.tickwave");
  const bytes = readFileSync((await bundled.path())!);
  expect(bytes.equals(cliBundle(recording, "energy.tickwave", text)), "the page's bundle is the CLI's").toBe(true);
  // It opens with the note, its id the recording's.
  writeFileSync(join(dir, "bundled.tickwave"), bytes);
  await another(page);
  await page.locator("#files").setInputFiles(join(dir, "bundled.tickwave"));
  await expect(page.locator("#editor")).toBeHidden();
  await notesBeside(page);
  await expect(page.locator("#notes .pick .what")).toHaveText([/^kept · Kept$/]);
});

test("a channel's exact times are behind its name in its row, which opens and shuts them and says how far it is moved, and they follow the view's grips while shut", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const row = page.locator('.take-row[data-source="libsigrok.D1"]');
  const own = row.locator(".own");
  const moved = page.getByLabel("Move libsigrok.D1 by", { exact: true });
  await expect(own).toHaveAttribute("aria-expanded", "false");
  await expect(moved).toBeHidden();
  await expect(row.locator(".says")).toHaveText(/^[\d,]+ edges$/);
  // A grip's keys move the channel: the row says by how much, and the shut field follows.
  const view = page.locator("#stage tickwave-view");
  await view.locator('.grip[aria-label^="Move libsigrok.D1,"]').focus();
  await page.keyboard.press("ArrowRight");
  await expect(row.locator(".says")).toHaveText(/^↔ \+[\d.]+\s\S+$/);
  const by = (await row.locator(".says").textContent())!.slice(3);
  // Pressed, the row stays where it was.
  const at = () => row.evaluate((r) => [...r.children].map((e) => [Math.round(e.getBoundingClientRect().x), Math.round(e.getBoundingClientRect().y), Math.round(e.getBoundingClientRect().width)]));
  const before = await at();
  await own.click();
  await expect(own).toHaveAttribute("aria-expanded", "true");
  await expect(moved).toHaveValue(by.replace(/\s/, " "));
  expect(await at()).toEqual(before);
  await own.click();
  await expect(moved).toBeHidden();
  await expect(own).toHaveAttribute("aria-expanded", "false");
});
