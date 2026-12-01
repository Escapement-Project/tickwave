// The converter on the site's Open page, built into dist/site/. A capture converts at once with every
// channel, and Save converts it again with the table's settings when they change anything. Each conversion's saved file must be the CLI's, byte
// for byte, from the same capture and settings; the CLI runs through cargo.

import { test, expect, type Page } from "@playwright/test";
import { pick as pickFrom } from "./menus.ts";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { v0Copy } from "../test/saleae-v0.ts";
import { timeText } from "../../site/editor-fields.ts";

const PAGE = "/dist/site/open.html";
const REPO = new URL("../..", import.meta.url).pathname;
const DATA = join(REPO, "testdata");

function cli(args: string[]): Buffer {
  const dir = mkdtempSync(join(tmpdir(), "escapement-tickwave-cli-"));
  try {
    const out = join(dir, "out.tickwave");
    execFileSync("cargo", ["run", "-q", "--release", "-p", "escapement-tickwave-cli", "--", "convert", ...args, "-o", out], { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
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
  await page.getByRole("button", { name: "Shape again" }).click();
  await expect(page.locator("#source")).toHaveText("swd50-cut");
  await expect(page.locator("#channels tr")).toHaveText([/^analog_0 analog, 50,000 samples/, /^analog_1 analog, 50,000 samples/, /^digital_4_0 digital, 0 edges/]);
  await expect(page.getByLabel("Unit for analog_0")).toHaveValue("V");
  await page.getByLabel("Name for analog_0").fill("VTREF");
  await page.getByLabel("Name for analog_1").fill("I");
  await page.getByLabel("Unit for analog_1").fill("mA");
  await page.getByLabel("Name for digital_4_0").fill("SWCLK");
  const saved = await save(page);
  await expect(page.locator("#save")).toHaveText("Save swd50-cut.tickwave");
  await expect(page.locator("#found")).toHaveText("VTREF (12 bits) and I (10 bits) are stored exactly, as the capture's whole-number codes.");
  const native = cli(["saleae", join(DATA, "saleae/swd50-cut"), "--channel", "analog_0=VTREF", "--channel", "analog_1=I", "--channel", "digital_4_0=SWCLK", "--unit", "I=mA"]);
  expect(saved.equals(native), "the saved recording is the CLI's").toBe(true);
  // The recording saved opens, with its facts; Shape again brings the settings back as they were.
  await expect(page.locator("#facts")).toContainText("VTREF (analog, V), I (analog, mA), SWCLK");
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await expect(page.locator("#stage tickwave-view")).not.toHaveAttribute("shaping");
  await page.getByRole("button", { name: "Shape again" }).click();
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
  await page.getByRole("button", { name: "Shape again" }).click();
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
  await page.getByText("Open another recording").click();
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
  await page.getByText("Open another recording").click();
  await page.locator("#files").setInputFiles("fixtures/identify-swd.tickwave");
  await expect(page.locator("#stage tickwave-view")).toBeVisible();
  await expect(page.locator("#facts")).toContainText("SWCLK, SWDIO");
  await expect(page.locator("#settings")).toBeHidden();
  await expect(page.locator("#saving")).toBeHidden();
  // And a capture after a recording puts the recording away.
  await page.getByText("Open another recording").click();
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
  await page.getByLabel(/exact integer codes/).uncheck();
  await page.locator("#meta").fill("probe = verge\n\nsource=sigrok demo ");
  const saved = await save(page);
  const channels = ["D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "D11", "A0", "A1=I"].flatMap((c) => ["--channel", c.includes("=") ? c : `${c}=${c}`]);
  const native = cli(["sigrok", join(DATA, "import/demo-mixed.sr"), ...channels, "--title", "demo, mixed", "--level", "5", "--block-kib", "16", "--no-codes", "--meta", "probe=verge", "--meta", "source=sigrok demo"]);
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
  await page.locator("#files").setInputFiles([join(DATA, "import/marker.sr"), join(DATA, "import/marker.vcd")]);
  await expect(problem).toHaveText(/^Choose one capture at a time/);
  await page.locator("#files").setInputFiles([join(DATA, "saleae/identify-swd/digital_3_0.bin"), bad]);
  await converted(page);
  await expect(problem).toBeHidden();
  await expect(page.locator("#channels tr")).toHaveCount(1);
  await expect(page.locator("#skipped")).toHaveText("Left out: analog_9.bin: analog_9.bin: not a Saleae binary export.");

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

test("a capture whose analog channels have no unit says so over the table, pointing at Unit, and the readout says so; how each is stored is said in words", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await converted(page);
  await expect(page.locator("#source-facts")).toHaveText("a sigrok session, with 14 channels tickwave can take. A0 and A1 have no unit in the capture: type one under Unit to give their values one.");
  await expect(page.locator("#found")).toHaveText("A0 (1 bit) is stored exactly, as the capture's whole-number codes. A1 is stored as 32-bit floating point, to about 7 significant digits.");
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

test("a converted capture's Panel button opens the Decoders tab, which adds a decoder to it", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  await view.locator(".toolbar button.panel-open").click();
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Decoders");
  const body = view.locator(".panel .body");
  await expect(body).toContainText("Nothing decoded yet: add a decoder with + Add decoder.");
  // A clock on the capture's first channel.
  await pickFrom(view, "decoders", "clock", /^Clock$/);
  const port = body.locator(".form select").first();
  await port.selectOption({ index: 1 });
  await body.locator(".form").getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { decoder: string }[] }).decoders.map((d) => d.decoder))).toEqual(["clock"]);
});

test("a converted capture takes notes and decoders, and Save carries them into the saved recording's new sidecar: a note on one channel moves with it, the rest keep their time, a decoder stays on the channels kept", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await converted(page);
  const view = page.locator("#stage tickwave-view");
  // A tick is 100 ns, the VCD's timescale.
  const t = (ticks: number) => String(timeText(ticks, { num: 10_000_000, den: 1 }));
  await page.locator("#edit").click();
  await expect(page.locator("#editor")).toBeVisible();
  await expect(page.locator("#sidecar-name")).toHaveText("The notes go into the sidecar of the recording Save writes.");
  await expect(page.getByRole("button", { name: "Download the sidecar" })).toBeHidden();
  // Cursor A at the middle of the view, which a new note needs; its fields then take ticks.
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  const note = async (label: string, start: string, end: string, channel: string | null) => {
    await page.getByRole("button", { name: "New annotation" }).click();
    await page.locator("#note-label").fill(label);
    await page.locator("#note-start").fill(start);
    await page.locator("#note-end").fill(end);
    if (channel) await page.locator(`#note-channels input[value="libsigrok.${channel}"]`).check();
    await page.locator("#note-apply").click();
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
  await view.locator(".toolbar button.panel-open").click();
  const body = view.locator(".panel .body");
  for (const channel of ["libsigrok.D1", "libsigrok.D7"]) {
    await pickFrom(view, "decoders", "clock", /^Clock$/);
    await body.locator(".form select").first().selectOption(channel);
    await body.locator(".form").getByRole("button", { name: "Save", exact: true }).click();
    await expect(body.locator(".form")).toHaveCount(0);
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
    await page.getByLabel(label, { exact: true }).fill(value);
    await page.getByLabel(label, { exact: true }).press("Tab");
  }
  // The note on D1 moves with it, in the editor's form, its list and the view; the file holds it
  // where it was.
  await expect(page.locator("#note-start")).toHaveValue(t(4990));
  await expect(page.locator("#note-end")).toHaveValue(t(5990));
  await page.locator("#note-apply").click();
  await expect(pick("on-d1").locator(".when")).toHaveText(`${t(4990)} to ${t(5990)}`);
  await expect(pick("on-none").locator(".when")).toHaveText(t(5000));
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("on-d1"));
  const w = await view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  expect((w.start + w.end) / 2).toBe(5490);
  await pick("on-none").click();
  await pick("on-d1").click();
  await expect(page.locator("#note-start")).toHaveValue(t(4990));

  await save(page);
  await expect(page.locator("#found")).toContainText("The new sidecar holds 3 notes and 1 decoder from the capture, 1 outside what was kept. Left out: 1 decoder on channels not kept.");
  await expect(view).not.toHaveAttribute("shaping");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id))).toEqual(["clock"]);
  await expect(page.locator("#edit-state")).toHaveText("New sidecar, not saved yet");
  await page.locator("#edit").click();
  await expect(page.locator("#notes li")).toHaveCount(3);
  const contentId = await page.locator("#facts dd").last().textContent();
  const [d] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Download the sidecar" }).click()]);
  expect(d.suggestedFilename()).toBe("demo-logic.annotations.toml");
  // Everything 1 µs later where the recording now starts; D1's note moved back with D1; the clock
  // on D1 by its new name, in a file of the version that holds decoders.
  expect(readFileSync((await d.path())!, "utf8")).toBe(
    `format = "tickwave-annotations/1.1"\nrecording = "demo-logic.tickwave"\nrecording_id = "${contentId}"\n` +
      `\n[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "D1" }\n` +
      `\n[[annotation]]\nid = "on-d1"\nstart = "${t(5000)}"\nend = "${t(6000)}"\nchannels = ["D1"]\nlabel = "On D1"\n` +
      `\n[[annotation]]\nid = "on-none"\nstart = "${t(5010)}"\nlabel = "On none"\n` +
      `\n[[annotation]]\nid = "before-d2-s-kept"\nstart = "${t(1010)}"\nchannels = ["D2"]\nlabel = "Before D2's kept"\n`,
  );

  // Shaped again, the capture has its notes back.
  await page.getByRole("button", { name: "Shape again" }).click();
  await expect(view).toHaveAttribute("shaping", "");
  await page.locator("#edit").click();
  await expect(page.locator("#notes li")).toHaveCount(3);
  await expect(pick("on-d1").locator(".when")).toHaveText(`${t(4990)} to ${t(5990)}`);
});
