// A capture that isn't saved, on the site's Open page: what is kept of it, cut at the strip's two
// ends, or for one channel in its own row; its fields at the rows; and the name it is saved under.
// What Save writes is held to the command line's.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { about, entry } from "./corner.ts";
import { openTimes } from "./menus.ts";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const EXPORT = join(REPO, "testdata/saleae/identify-swd");
/** Where each channel's data ends, in ticks of a nanosecond, the last of them, and the first edge of
 * any. */
const ENDS = [523_583_070, 523_583_100, 523_583_030];
const LENGTH = 523_583_100;
const FIRST_EDGE = 376_719_436;

interface Shaping {
  readonly shape: Record<string, { readonly keep: { readonly from: number; readonly to: number } | null }>;
}

/** The export converted, to be saved: its clock, its data and a wire that never changes. */
async function open(page: Page): Promise<Locator> {
  await page.goto("/dist/site/open.html");
  await page.locator("#folder").setInputFiles(EXPORT);
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  return page.locator("tickwave-view");
}

const end = (view: Locator, which: "Start" | "End") => view.getByRole("slider", { name: `${which} of what is kept`, exact: true });
const time = (view: Locator, which: "start" | "end") => view.getByLabel(`Time of the ${which} of what is kept`);
/** The part of each channel kept, null for all of it. */
const kept = (view: Locator) => view.evaluate((v) => Object.values((v as unknown as Shaping).shape).map((s) => s.keep && [s.keep.from, s.keep.to]));

/** Drags `of` so that it comes to the strip's place for `tick`, or `px` from it. */
async function dragTo(page: Page, view: Locator, of: Locator, tick: number, px = 0): Promise<void> {
  const [bar, strip] = [(await of.boundingBox())!, (await view.locator(".strip").boundingBox())!];
  const [x, y] = [bar.x + bar.width / 2, bar.y + bar.height / 2];
  const at = await of.evaluate((b) => (b as HTMLElement).offsetLeft + (b.classList.contains("first") ? b.clientWidth : 0));
  const to = x + (tick / LENGTH) * strip.width - at + px;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move((x + to) / 2, y, { steps: 3 });
  await page.mouse.move(to, y, { steps: 3 });
  await page.mouse.up();
}

/** Save, and the bytes and the name of the file it gives. */
async function save(page: Page, by: () => Promise<void> = () => page.locator("#save").click()): Promise<{ bytes: Buffer; name: string }> {
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), by()]);
  return { bytes: readFileSync(await download.path()), name: download.suggestedFilename() };
}

function cli(...flags: string[]): Buffer {
  const dir = mkdtempSync(join(tmpdir(), "tickwave-capture-"));
  try {
    execFileSync(...tickwaveCommand("convert", "saleae", EXPORT, ...flags, "-o", join(dir, "out.tickwave")), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
    return readFileSync(join(dir, "out.tickwave"));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("the strip's two ends cut every channel, dragged or by a time typed, and Save writes what is left as the CLI does", async ({ page }) => {
  const view = await open(page);
  await expect(time(view, "start")).toHaveValue("0\u00a0ns");
  await expect(time(view, "end")).toHaveValue("523.583100\u00a0ms");
  await dragTo(page, view, end(view, "Start"), 200_000_000);
  const [from] = (await kept(view))[0]!;
  // To a pixel of the strip.
  expect(Math.abs(from - 200_000_000)).toBeLessThan(1_000_000);
  expect(await kept(view)).toEqual(ENDS.map((end) => [from, end]));
  await time(view, "start").fill("376.9 ms");
  await time(view, "start").press("Enter");
  await time(view, "end").fill("377.5");
  await time(view, "end").press("Tab");
  expect(await kept(view)).toEqual([0, 1, 2].map(() => [376_900_000, 377_500_000]));
  await expect(page.locator("#took")).toHaveText("Save writes 600.000 µs of 523.583100 ms");
  const flags = [0, 1, 2].flatMap((n) => ["--channel", `digital_3_${n}=digital_3_${n}`, "--keep", `digital_3_${n}=376.9ms..377.5ms`]);
  expect((await save(page)).bytes.equals(cli(...flags)), `the recording is the CLI's with ${flags.join(" ")}`).toBe(true);
});

test("a wire named by its path through a simulator's scopes keeps the end of it where there is no room for all", async ({ page }) => {
  // A scope that all are in would not show.
  const names = ["nRST", "scl_io", "sda_io"].map((name) => ["testbench", "board", `${name}_synchronizer`, "first_stage", name]);
  const wires = names.flatMap((path, i) => {
    const scopes = [`${path[0]}_${i}`, ...path.slice(1, -1)];
    return [...scopes.map((s) => `$scope module ${s} $end`), `$var wire 1 ${"!#%"[i]} ${path.at(-1)} $end`, ...scopes.map(() => "$upscope $end")];
  });
  const vcd = ["$timescale 1ns $end", ...wires, "$enddefinitions $end", "#0", "0!", "0#", "0%", "#5000", "1!", "1#", "#9000", "0!", ""].join("\n");
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles({ name: "sim.vcd", mimeType: "text/plain", buffer: Buffer.from(vcd) });
  const own = page.locator(".take-row .own");
  await expect(own).toHaveText(names.map(([top, ...rest], i) => [`${top}_${i}`, ...rest].join(".")));
  const cut = await own.evaluateAll((all) => all.map((n) => {
    const [room, name] = [n.getBoundingClientRect(), n.firstElementChild!.getBoundingClientRect()];
    return { start: name.left < room.left, end: Math.abs(name.right - room.right) < 1 };
  }));
  expect(cut).toEqual([1, 2, 3].map(() => ({ start: true, end: true })));
});

test("the size under the rows is said to be with every channel, once one is left out", async ({ page }) => {
  await open(page);
  const size = /^[\d.]+\sKiB, converted in [\d.]+ s$/;
  await expect(page.locator("#took")).toHaveText(size);
  const take = page.getByRole("checkbox", { name: "Take digital_3_1" });
  await take.click();
  await expect(page.locator("#took")).toHaveText(/^[\d.]+\sKiB, converted in [\d.]+ s, with every channel$/);
  await take.click();
  await expect(page.locator("#took")).toHaveText(size);
});

test("an end lands on an edge near it, with Alt it doesn't, and a channel that isn't taken has none to land on", async ({ page }) => {
  const view = await open(page);
  await dragTo(page, view, end(view, "Start"), FIRST_EDGE, -4);
  expect((await kept(view))[0]![0]).toBe(FIRST_EDGE);
  await page.keyboard.down("Alt");
  await dragTo(page, view, end(view, "Start"), FIRST_EDGE, -4);
  await page.keyboard.up("Alt");
  const [loose] = (await kept(view))[0]!;
  expect(loose).toBeLessThan(FIRST_EDGE - 1_000_000);
  // The wire left has no edges.
  for (const n of [0, 1]) await page.getByLabel(`Take digital_3_${n}`).uncheck();
  await dragTo(page, view, end(view, "Start"), FIRST_EDGE, -3);
  const [still] = (await kept(view))[2]!;
  expect(still).not.toBe(FIRST_EDGE);
  expect(Math.abs(still - FIRST_EDGE)).toBeLessThan(3_000_000);
});

test("a channel cut shorter in its own row stays so as the capture's end goes by, and its own ends show only there", async ({ page }) => {
  const view = await open(page);
  await expect(view.locator(".trim:visible")).toHaveCount(0);
  await openTimes(page, "digital_3_1");
  await expect(view.locator(".trim:visible")).toHaveCount(2);
  await expect(view.locator(".trim:visible").first()).toHaveAccessibleName("Start of what is kept of digital_3_1");
  await page.getByLabel("Keep digital_3_1 from").fill("300 ms");
  await page.getByLabel("Keep digital_3_1 from").press("Tab");
  await dragTo(page, view, end(view, "Start"), 100_000_000);
  const [first] = (await kept(view))[0]!;
  expect(await kept(view)).toEqual([[first, ENDS[0]], [300_000_000, ENDS[1]], [first, ENDS[2]]]);
  // The sheet stays by the plot and the strip, and goes with its own ×.
  await expect(page.locator("#channel")).toBeVisible();
  await page.locator("#channel").getByRole("button", { name: "Shut" }).click();
  await expect(view.locator(".trim:visible")).toHaveCount(0);
  await end(view, "Start").focus();
  await page.keyboard.press("Home");
  expect(await kept(view)).toEqual([null, [300_000_000, ENDS[1]], null]);
});

test("Escape on an end takes the trim back, a run of its key at once, and one held goes back too", async ({ page }) => {
  const view = await open(page);
  await time(view, "start").fill("100 ms");
  await time(view, "start").press("Enter");
  await end(view, "Start").focus();
  for (let i = 0; i < 3; i++) await page.keyboard.press("Shift+ArrowRight");
  expect((await kept(view))[0]![0]).toBeGreaterThan(100_000_000);
  await page.keyboard.press("Escape");
  expect((await kept(view))[0]).toEqual([100_000_000, ENDS[0]]);
  const bar = (await end(view, "End").boundingBox())!;
  await page.mouse.move(bar.x + bar.width / 2, bar.y + bar.height / 2);
  await page.mouse.down();
  await page.mouse.move(bar.x - 200, bar.y, { steps: 3 });
  expect((await kept(view))[0]![1]).toBeLessThan(ENDS[0]);
  await page.keyboard.press("Escape");
  await page.mouse.move(bar.x - 260, bar.y, { steps: 2 });
  await page.mouse.up();
  expect((await kept(view))[0]).toEqual([100_000_000, ENDS[0]]);
});

test("a time typed at an end that can't be read is refused beside it and cuts nothing, and Escape puts the time back", async ({ page }) => {
  const view = await open(page);
  const field = time(view, "start");
  await field.fill("soon");
  await field.press("Enter");
  await expect(view.locator(".trim-ends [role=alert]")).toHaveText('Write a time as "12.4 ms"');
  await expect(field).toHaveAttribute("aria-invalid", "true");
  expect(await kept(view)).toEqual([null, null, null]);
  await field.press("Escape");
  await expect(field).toHaveValue("0\u00a0ns");
  await expect(view.locator(".trim-ends [role=alert]")).toBeHidden();
  await field.fill("100 ms");
  await field.press("Escape");
  await expect(field).toHaveValue("0\u00a0ns");
  expect(await kept(view)).toEqual([null, null, null]);
  // Past the other end, it stops a tick short of it.
  await time(view, "end").fill("300 ms");
  await time(view, "end").press("Enter");
  await field.fill("400 ms");
  await field.press("Enter");
  expect((await kept(view))[0]).toEqual([299_999_999, 300_000_000]);
});

test("with the keyboard alone, two channels are named, the capture is cut and saved", async ({ page }) => {
  const view = await open(page);
  const focused = () => page.evaluate(() => {
    let e = document.activeElement;
    while (e?.shadowRoot?.activeElement) e = e.shadowRoot.activeElement;
    return e?.getAttribute("aria-label") ?? e?.textContent?.trim();
  });
  const tabTo = async (what: string) => {
    for (let i = 0; i < 40 && (await focused()) !== what; i++) await page.keyboard.press("Tab");
    expect(await focused()).toBe(what);
  };
  await tabTo("Time of the start of what is kept");
  await page.keyboard.type("376.9 ms");
  await page.keyboard.press("Enter");
  await tabTo("Name for digital_3_0");
  await page.keyboard.type("SWCLK");
  // On to the next row's.
  await page.keyboard.press("Enter");
  expect(await focused()).toBe("Name for digital_3_1");
  await page.keyboard.type("SWDIO");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Space");
  await expect(page.getByLabel("Take digital_3_2")).not.toBeChecked();
  const flags = ["--channel", "digital_3_0=SWCLK", "--keep", "SWCLK=376.9ms..523.58307ms", "--channel", "digital_3_1=SWDIO", "--keep", "SWDIO=376.9ms..523.5831ms"];
  for (let i = 0; i < 40 && (await focused()) !== "Save it as"; i++) await page.keyboard.press("Shift+Tab");
  const { bytes, name } = await save(page, () => page.keyboard.press("Enter"));
  expect(name).toBe("identify-swd.tickwave");
  expect(bytes.equals(cli(...flags)), `the recording is the CLI's with ${flags.join(" ")}`).toBe(true);
  await expect(view).not.toHaveAttribute("shaping");
});

test("a name typed beside Save names the file, and one left empty is the capture's", async ({ page }) => {
  await open(page);
  const name = page.locator("#save-as");
  await expect(name).toHaveValue("identify-swd");
  await name.fill("first boot");
  expect((await save(page)).name).toBe("first boot.tickwave");
  await about(page);
  await entry(page, "Shape again").click();
  await expect(name).toHaveValue("first boot");
  await name.fill("");
  expect((await save(page)).name).toBe("identify-swd.tickwave");
});

test("a channel's sheet is put away by whatever else is pressed, with a key too, and the refusal of a field shut away stands over the sheet it opens", async ({ page }) => {
  const view = await open(page);
  const sheet = page.locator("#channel");
  await openTimes(page, "digital_3_0");
  await view.getByRole("button", { name: "The whole capture" }).press("Enter");
  await expect(sheet).toBeHidden();
  await openTimes(page, "digital_3_0");
  await page.locator('.take-row[data-source="digital_3_0"] .own').click();
  await expect(sheet).toBeHidden();
  // Block size, in what the name drops down.
  const block = page.locator("#block");
  await about(page);
  await page.locator("#storing summary").click();
  await block.fill("4096");
  await page.keyboard.press("Escape");
  await page.locator("#save").click();
  await expect(block).toBeFocused();
  const said = page.locator("#problem p");
  await expect(said).toHaveText("Block size is a whole number of KiB from 1 to 2048.");
  expect(await said.evaluate((p) => {
    const { x, y, height } = p.getBoundingClientRect();
    return document.elementFromPoint(x + 20, y + height / 2) === p;
  })).toBe(true);
  await page.locator("#problem").getByRole("button", { name: "Shut" }).click();
  await expect(block).toBeVisible();
});

for (const width of [390, 320]) {
  test(`at ${width} px a capture's rows, ends and names keep to the screen, and the name has what takes every channel or none`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const view = await open(page);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    for (const e of [...(await page.locator(".take-row").all()), end(view, "Start"), end(view, "End"), time(view, "start"), time(view, "end"), page.locator("#save-as"), page.locator("#save")]) {
      const box = (await e.boundingBox())!;
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(width);
    }
    await expect(view.locator(".capture-all")).toBeHidden();
    await about(page);
    await entry(page, "Take none of the channels").click();
    await expect(page.locator(".take-row input:checked")).toHaveCount(0);
    await about(page);
    await entry(page, "Take every channel").click();
    await expect(page.locator(".take-row input:checked")).toHaveCount(3);
  });
}
