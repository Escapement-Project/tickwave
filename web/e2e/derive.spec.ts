// A channel worked out from others, added to a capture on the Open page: it shows at once, and Save
// writes what `tickwave convert` does.

import { test, expect, type Page, type Route } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fromPageMenu } from "./menus.ts";
import { channelsBeside } from "./lists.ts";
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

const row = (page: Page, source: string) => page.locator(`#channels tr[data-source="${source}"]`);
const name = (page: Page, source: string, to: string) => row(page, source).locator("input.name").fill(to);
const adding = (page: Page) => page.getByRole("button", { name: "Add a channel worked out from these" });
const form = (page: Page) => page.locator("#derive");
const shown = (page: Page) => page.locator("tickwave-view").evaluate((v) => v.getAttribute("channels"));

/** The form filled for a sensor on VSENSE that gives 100 mV for each milliamp, and 3 mV for none. */
async function amps(page: Page, as = "I"): Promise<void> {
  await adding(page).click();
  await form(page).getByLabel("From").selectOption({ label: "VSENSE" });
  await form(page).getByLabel("Its output").fill("100 mV");
  await form(page).getByLabel("a reading of").fill("1 mA");
  await form(page).getByLabel("Output at 0").fill("3 mV");
  await form(page).getByLabel("Name").fill(as);
}

/** Add pressed, and the capture shown again with the channel in it. */
async function added(page: Page, as: string): Promise<void> {
  await form(page).getByRole("button", { name: "Add" }).click();
  await expect(row(page, as)).toBeVisible({ timeout: 30_000 });
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  await expect(form(page)).toBeHidden();
}

test("a sensor's reading shows as soon as it's added, and Save writes what the command line does", async ({ page }) => {
  test.setTimeout(240_000);
  await open(page);
  await amps(page);
  await added(page, "I");
  await expect(row(page, "I")).toContainText("I from VSENSE: 100 mV is 1 mA, 0 at 3 mV");
  await expect(row(page, "I").locator("td").nth(3)).toHaveText("A");
  // Its row is under the channel it's from, in the table and in the view.
  await expect.poll(() => shown(page)).toMatch(/analog_1 I\b/);
  // The names typed stay, and it says the new one of its channel's.
  await expect(row(page, "analog_1").locator("input.name")).toHaveValue("VSENSE");
  await name(page, "analog_1", "SHUNT");
  await expect(row(page, "I")).toContainText("from SHUNT:");
  const names = await page.locator("#channels tr[data-source]").evaluateAll((all) => all.map((tr) => [(tr as HTMLElement).dataset.source!, tr.querySelector<HTMLInputElement>("input.name")!.value]));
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
  await adding(page).click();
  await form(page).getByLabel("What").selectOption("power");
  await form(page).getByLabel("Voltage").selectOption({ label: "VDD" });
  await form(page).getByLabel("Current").selectOption({ label: "I" });
  await form(page).getByLabel("Name").fill("P");
  await added(page, "P");
  await expect(row(page, "P")).toContainText("from VDD × I");
  await expect(row(page, "P").locator("td").nth(3)).toHaveText("W");
  await row(page, "I").getByRole("button", { name: "Remove I" }).click();
  await expect(page.locator("#problem")).toContainText("P is worked out from I: remove it first.");
  await row(page, "P").getByRole("button", { name: "Remove P" }).click();
  await row(page, "I").getByRole("button", { name: "Remove I" }).click();
  await expect(row(page, "I")).toHaveCount(0);
  await expect.poll(() => shown(page)).not.toMatch(/\bI\b|\bP\b/);
});

test("figures that don't make a channel are refused beside them, and nothing converts", async ({ page }) => {
  await open(page);
  await amps(page);
  await form(page).getByLabel("Its output").fill("100 mA");
  await form(page).getByLabel("Name").press("Enter");
  await expect(form(page).getByRole("alert")).toHaveText(`I: "100 mA" isn't in V, as VSENSE is`);
  await expect(page.locator("#running")).toBeHidden();
  await expect(row(page, "I")).toHaveCount(0);
  // The button that opened it shuts it, and what was typed is still there.
  await adding(page).click();
  await expect(form(page)).toBeHidden();
  await adding(page).click();
  await expect(form(page).getByLabel("Its output")).toHaveValue("100 mA");
});

test("the window, a trim, a note and a decoder stay as a channel is added", async ({ page }) => {
  test.setTimeout(120_000);
  await open(page);
  const view = page.locator("tickwave-view");
  await row(page, "analog_1").getByRole("button", { name: "Time of analog_1" }).click();
  await page.getByLabel("Keep analog_1 from").fill("5 µs");
  await page.getByLabel("Keep analog_1 from").press("Tab");
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(1000, 9000));
  await expect.poll(() => view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start)).toBe(1000);
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Edit annotations" }).click();
  await page.getByRole("button", { name: "New annotation" }).click();
  await page.locator("#note-label").fill("here");
  await page.locator("#note-start").fill("20 µs");
  await page.locator("#note-apply").click();
  await expect(page.locator("#notes")).toContainText("here");
  await channelsBeside(page);
  await amps(page);
  await added(page, "I");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window)).toEqual({ start: 1000, end: 9000 });
  await expect(page.getByLabel("Keep analog_1 from")).toHaveValue(/^5\.0*\sµs$/);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { shape: Record<string, { keep: { from: number } | null }> }).shape.analog_1?.keep?.from ?? null)).not.toBeNull();
  await page.getByRole("button", { name: "Edit annotations" }).click();
  await expect(page.locator("#notes")).toContainText("here");
  await expect(page.locator("#problem")).toBeHidden();
});

/** Add pressed, with the conversion it starts held at its worker's script: `go` answers that. */
async function heldAdding(page: Page): Promise<(how: "continue" | "abort") => Promise<void>> {
  await amps(page);
  // The first worker works out the unit; the second converts.
  let asked = 0;
  let arrived!: (r: Route) => void;
  const held = new Promise<Route>((done) => (arrived = done));
  await page.route("**/tickwave-convert-worker.js", (r) => (++asked === 2 ? arrived(r) : r.continue()));
  await form(page).getByRole("button", { name: "Add" }).click();
  await expect(row(page, "I")).toBeVisible({ timeout: 30_000 });
  const r = await held;
  return (how) => r[how]();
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
  await expect(page.locator("#channels tr.input")).toHaveCount(2, { timeout: 30_000 });
  const view = page.locator("tickwave-view");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { names: Record<string, string> }).names.I)).toBe("AMPS");
  expect(await shown(page)).toMatch(/\bI\b/);
  expect(await shown(page)).not.toContain("SPARE");
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  const info = execFileSync(...tickwaveCommand("info", await download.path()), { cwd: REPO, encoding: "utf8" });
  expect(info).toMatch(/^ {2}AMPS +derived, .*VSENSE/m);
  expect(info).not.toMatch(/^ {2}(I|SPARE) /m);

  await fromPageMenu(page, "stage", "Shape again");
  await expect(page.locator("#channels tr.input")).toHaveCount(2);
  await page.getByRole("button", { name: "Remove identify-swd.tickwave" }).click();
  await expect(row(page, "I").locator("input.name")).toHaveValue("AMPS");
  await expect(page.getByLabel("Take SPARE")).not.toBeChecked();
  await expect.poll(() => shown(page)).not.toContain("SPARE");
});

test("a capture without voltages offers nothing to work out", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(REPO, "testdata/import/demo-logic.vcd"));
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  await expect(adding(page)).toBeHidden();
});
