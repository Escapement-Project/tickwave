// "Export…" in a view's ⋯ menu: the form writes what the view shows as `tickwave export` does, says
// what the file lacks, and gives the focus back to the menu's button.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test, expect, type Locator, type Page } from "@playwright/test";
import { commandWrites } from "../test/cli.ts";
import { fromName } from "./corner.ts";
import { fromMenu, menuButton, menuItems } from "./menus.ts";

const REPO = new URL("../..", import.meta.url).pathname;

type View = HTMLElement & { settled(): Promise<void>; selection: { start: number; end: number }; setWindow(start: number, end: number): void };

/** What the command writes of the fixture `recording` with `args`. */
const commands = (recording: string, format: string, ...args: string[]) => commandWrites(`out.${format}`, "export", `web/fixtures/${recording}`, ...args).bytes;

async function shown(page: Page, query: string): Promise<Locator> {
  await page.goto(`/e2e/pages/view.html?open&editor&${query}`);
  const view = page.locator("#v");
  await view.evaluate((v) => (v as View).settled());
  return view;
}

const form = (view: Locator) => view.locator('[part="export-dialog"]');
const button = (view: Locator, name: string) => form(view).getByRole("button", { name, exact: true });

async function openForm(view: Locator): Promise<Locator> {
  await fromMenu(view, "corner", "Export as VCD or sigrok…");
  await expect(form(view)).toBeVisible();
  return form(view);
}

/** Presses Export: the file saved. */
async function saved(page: Page, view: Locator): Promise<{ name: string; bytes: Buffer }> {
  const [d] = await Promise.all([page.waitForEvent("download"), button(view, "Export").click()]);
  return { name: d.suggestedFilename(), bytes: readFileSync((await d.path())!) };
}

test("each choice of format, time and rate saves what the command writes for it, and says what the file lacks", async ({ page }) => {
  const view = await shown(page, "download&src=fixtures/energy.tickwave");
  const f = await openForm(view);
  const [format, time, rate] = [f.getByLabel("Format"), f.getByLabel("Time"), f.getByLabel("Sample rate")];
  await expect(time.locator("option")).toHaveText(["The whole recording", "What's on screen"]);
  await expect(rate).toBeDisabled();
  let got = await saved(page, view);
  expect(got.name).toBe("energy.vcd");
  expect(got.bytes.equals(commands("energy.tickwave", "vcd"))).toBe(true);
  const lines = f.locator(".status .line");
  await expect(lines).toHaveText([
    "Saved energy.vcd, 100 KiB",
    "Left out P: it is worked out from I and V, not recorded",
    "Times are rounded to 1 fs, by 0.334 fs at most: no timescale of a VCD holds the recording's ticks",
  ]);
  await expect(button(view, "Close")).toBeVisible();

  await format.selectOption("sigrok session (.sr)");
  got = await saved(page, view);
  expect(got.name).toBe("energy.sr");
  expect(got.bytes.equals(commands("energy.tickwave", "sr"))).toBe(true);
  await button(view, "Close").click();

  // Opened again, it starts on A to B.
  await view.evaluate((v) => {
    (v as View).setWindow(500_000, 1_500_000);
    return (v as View).settled();
  });
  const box = (await view.locator(".plot").boundingBox())!;
  await page.keyboard.down("Shift");
  await page.mouse.move(box.x + box.width * 0.4, box.y + 60);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + 60, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  const { start, end } = await view.evaluate((v) => (v as View).selection);
  expect(end - start).toBeGreaterThan(100_000);
  await openForm(view);
  await expect(time.locator("option:checked")).toHaveText("A to B");
  await format.selectOption("sr");
  await rate.fill("12.5k");
  got = await saved(page, view);
  expect(got.bytes.equals(commands("energy.tickwave", "sr", "--window", `${start}..${end}`, "--rate", "12.5k"))).toBe(true);
  await time.selectOption("What's on screen");
  await format.selectOption("vcd");
  got = await saved(page, view);
  expect(got.bytes.equals(commands("energy.tickwave", "vcd", "--window", "500000..1500000"))).toBe(true);
});

test("the channels shown are written in their order, and those hidden counted", async ({ page }) => {
  let view = await shown(page, "download&src=fixtures/energy.tickwave&channels=DIO0+V");
  let f = await openForm(view);
  await expect(f).toContainText("4 hidden channels are left out");
  const { bytes } = await saved(page, view);
  expect(bytes.equals(commands("energy.tickwave", "vcd", "--channel", "DIO0", "--channel", "V"))).toBe(true);
  await expect(f).not.toContainText("Left out P");
  view = await shown(page, "download&src=fixtures/identify-swd.tickwave&channels=SWDIO");
  f = await openForm(view);
  await expect(f).toContainText("1 hidden channel is left out");
  view = await shown(page, "download&src=fixtures/identify-swd.tickwave");
  await expect(await openForm(view)).not.toContainText("hidden");
});

test("the corner's ⋯ has it only with download, and not for a capture that no file holds yet", async ({ page }) => {
  const entry = (view: Locator) => menuItems(view, "corner").filter({ hasText: "Export as VCD or sigrok…" });
  let view = await shown(page, "src=fixtures/identify-swd.tickwave");
  await menuButton(view, "corner").click();
  await expect(menuItems(view, "corner").filter({ hasText: "Save a picture" })).toBeVisible();
  await expect(entry(view)).toHaveCount(0);
  // An article's: what the page didn't put a name and a Send there for.
  const labels = (view: Locator) => menuItems(view, "corner").locator(".label").allTextContents();
  expect(await labels(view)).toEqual(["Save a picture of this window", "Use the recording's settings", "Keys"]);
  await expect(view.locator("slot[name^=corner]")).toHaveCount(0);
  view = await shown(page, "download&src=fixtures/identify-swd.tickwave");
  await menuButton(view, "corner").click();
  expect(await labels(view)).toEqual(["Save a picture of this window", "Export as VCD or sigrok…", "Use the recording's settings", "Keys"]);
  view = await shown(page, "download&shaping&src=fixtures/identify-swd.tickwave");
  await menuButton(view, "corner").click();
  await expect(entry(view)).toHaveAttribute("aria-disabled", "true");
  await expect(entry(view)).toContainText("save it as a recording first");
});

test("a recording at an address is read whole, and the converter started, once Export is pressed", async ({ page, baseURL }) => {
  const tag = `export-${test.info().project.name}-${Date.now()}`;
  const view = await shown(page, `download&tag=${tag}&firstRead=4096&src=fixtures/swd50-cut.tickwave&window=0+1000`);
  await openForm(view);
  const reads = async () => ((await (await fetch(`${baseURL}/__log?tag=${tag}`)).json()) as { url: string; range: string | null }[]).filter((e) => e.url.includes(".tickwave")).map((e) => e.range);
  const converters = () => page.workers().filter((w) => w.url().includes("convert"));
  const { length } = readFileSync(join(REPO, "web/fixtures/swd50-cut.tickwave"));
  expect(await reads()).not.toContain(`bytes=0-${length - 1}`);
  const started: string[] = [];
  page.on("worker", (w) => started.push(new URL(w.url()).pathname));
  expect(converters()).toHaveLength(0);
  const { bytes } = await saved(page, view);
  expect(bytes.equals(commands("swd50-cut.tickwave", "vcd"))).toBe(true);
  expect(started).toEqual(["/dist/tickwave-convert-worker.js"]);
  const whole = async () => (await reads()).filter((r) => r === `bytes=0-${length - 1}`).length;
  expect(await whole()).toBe(1);
  // Its file is kept while the form is open.
  await saved(page, view);
  expect(await whole()).toBe(1);
  await expect.poll(() => converters().length).toBe(0);
});

test("Cancel stops an export under way, which saves nothing and leaves the form as it was", async ({ page }) => {
  const view = await shown(page, "download&src=fixtures/burst.tickwave");
  const f = await openForm(view);
  let downloads = 0;
  page.on("download", () => downloads++);
  await f.getByLabel("Format").selectOption("sr");
  await f.getByLabel("Sample rate").fill("1M");
  const places = () => f.locator("button").evaluateAll((bs) => bs.map((b) => JSON.stringify(b.getBoundingClientRect())));
  const before = await places();
  await button(view, "Export").click();
  await expect(f.getByRole("progressbar", { name: "Writing" })).toBeVisible();
  // It goes on by itself.
  await expect.poll(() => f.locator("progress").evaluate((p) => (p as HTMLProgressElement).value), { timeout: 30_000 }).toBeGreaterThan(0);
  await expect(f.getByLabel("Format")).toBeDisabled();
  expect(await places()).toEqual(before);
  await button(view, "Cancel").click();
  await expect(f.locator("progress")).toBeHidden();
  await expect(f.getByLabel("Format")).toHaveValue("sr");
  await expect(f.getByLabel("Sample rate")).toHaveValue("1M");
  await expect(f.locator(".status")).toHaveText("");
  await expect.poll(() => page.workers().filter((w) => w.url().includes("convert")).length).toBe(0);
  // Escape stops one too, and closes.
  await button(view, "Export").click();
  await expect(f.locator("progress")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(f).toHaveCount(0);
  await expect.poll(() => page.workers().filter((w) => w.url().includes("convert")).length).toBe(0);
  expect(downloads).toBe(0);
});

test("a session file too large at the exact rate says so, puts a rate that would do in the field, and takes it", async ({ page }) => {
  const view = await shown(page, "download&src=fixtures/burst.tickwave&window=0+1000000");
  const f = await openForm(view);
  const rate = f.getByLabel("Sample rate");
  await f.getByLabel("Format").selectOption("sr");
  await expect(rate).toHaveAttribute("placeholder", "the lowest that keeps every edge");
  await button(view, "Export").click();
  await expect(f.locator(".status")).toHaveText(
    "Not done: it takes 1 GHz to have a sample at every edge, and that is 3600.0 GB of samples. Give a lower sample rate, such as 1M",
  );
  await expect(rate).toHaveValue("1M");
  await rate.fill("50x");
  await rate.press("Enter");
  await expect(f.locator(".status")).toHaveText('Not done: expected a rate in hertz, such as 50000000, 50M or 12.5M; got "50x"');
  await f.getByLabel("Time").selectOption("What's on screen");
  await rate.fill("1M");
  const { bytes } = await saved(page, view);
  expect(bytes.equals(commands("burst.tickwave", "sr", "--window", "0..1000000", "--rate", "1M"))).toBe(true);
});

test("Tab goes through the form in order, and the menu's button has the focus again once it closes", async ({ page }) => {
  const view = await shown(page, "download&src=fixtures/energy.tickwave");
  const f = await openForm(view);
  await f.getByLabel("Format").selectOption("sr");
  await f.getByLabel("Format").focus();
  for (const next of [f.getByLabel("Time"), f.getByLabel("Sample rate"), button(view, "Cancel"), button(view, "Export")]) {
    await page.keyboard.press("Tab");
    await expect(next).toBeFocused();
  }
  // Export keeps the focus through an export.
  const [d] = await Promise.all([page.waitForEvent("download"), page.keyboard.press("Enter")]);
  expect(d.suggestedFilename()).toBe("energy.sr");
  await expect(button(view, "Close")).toBeVisible();
  await expect(button(view, "Export")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(f).toHaveCount(0);
  await expect(menuButton(view, "corner")).toBeFocused();
  await openForm(view);
  await button(view, "Cancel").click();
  await expect(f).toHaveCount(0);
  await expect(menuButton(view, "corner")).toBeFocused();
});

test("at 320 px the whole form is in reach, before an export and after", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 568 });
  const view = await shown(page, "download&src=fixtures/energy.tickwave&channels=DIO0+P");
  const f = await openForm(view);
  await f.getByLabel("Format").selectOption("sr");
  const inside = () =>
    f.evaluate((d) => {
      const boxes = [d, ...d.querySelectorAll("select, input, button, .line")].map((e) => e.getBoundingClientRect());
      return boxes.every((b) => b.left >= 0 && b.right <= innerWidth && b.top >= 0 && b.bottom <= innerHeight) && d.scrollWidth <= d.clientWidth;
    });
  expect(await inside()).toBe(true);
  await saved(page, view);
  await expect(f.locator(".status .line")).toHaveCount(3);
  expect(await inside()).toBe(true);
});

test("the Open page's view exports a recording from this computer", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(REPO, "web/fixtures/energy.tickwave"));
  const view = page.locator("tickwave-view");
  await view.evaluate((v) => (v as View).settled());
  await fromName(page, "Export as VCD or sigrok…");
  await expect(form(view)).toBeVisible();
  const { name, bytes } = await saved(page, view);
  expect(name).toBe("energy.vcd");
  expect(bytes.equals(commands("energy.tickwave", "vcd"))).toBe(true);
});
