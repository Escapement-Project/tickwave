// Two captures of the same events whose clocks don't run alike, merged on the Open page: the second is
// lined up at the first event, held there, and stretched from the last. SYNC sees TRIG's edges 5 ms late
// and 250 ppm fast, and ticks every 10 ns where TRIG's clock ticks every ns.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fromName } from "./corner.ts";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
/** TRIG's pulses, 100 µs each, in ns. */
const PULSES = [10_000_000, 340_000_000, 910_000_000, 1_450_000_000, 1_990_000_000];
const END = 2_000_000_000;

function vcd(name: string, timescale: string, edges: number[], end: number): string {
  const lines = edges.map((t, i) => `#${t}\n${i % 2 === 0 ? 1 : 0}!`);
  return [`$timescale ${timescale} $end`, `$var wire 1 ! ${name} $end`, "$enddefinitions $end", "#0", "0!", ...lines, `#${end}`, ""].join("\n");
}

let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "tickwave-clocks-"));
  const edges = PULSES.flatMap((t) => [t, t + 100_000]);
  const seen = (t: number) => Math.round((t - 5_000_000) / 1.00025 / 10);
  writeFileSync(join(dir, "board.vcd"), vcd("TRIG", "1 ns", edges, END));
  writeFileSync(join(dir, "panel.vcd"), vcd("SYNC", "10 ns", edges.map(seen), seen(END)));
  for (const f of ["board", "panel"]) execFileSync(...tickwaveCommand("convert", "vcd", join(dir, `${f}.vcd`), "-o", join(dir, `${f}.tickwave`)), { cwd: REPO, stdio: "ignore" });
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

/** Either edge of a pulse, as they are the same way off. */
const MET = /^SYNC ([↑↓]) on TRIG \1$/;

type Clocks = Record<string, { stretch: { num: number; den: number }; pins: number[] }>;
type Merging = { aligns: Record<string, number>; clocks: Clocks; setWindow(a: number, b: number): void; settled(): Promise<void> };
const at = (view: Locator) => view.evaluate((v) => ({ align: (v as unknown as Merging).aligns["panel.tickwave"], clock: (v as unknown as Merging).clocks["panel.tickwave"] ?? null }));
const show = (view: Locator, middle: number, wide = 1_000_000) =>
  view.evaluate(async (v, [a, b]) => {
    (v as unknown as Merging).setWindow(a, b);
    await (v as unknown as Merging).settled();
  }, [middle - wide / 2, middle + wide / 2]);

/** The two on one axis, SYNC's first edge on TRIG's, a little before the middle of the window. */
async function lined(page: Page): Promise<{ view: Locator; hold: Locator }> {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(dir, "board.tickwave"));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(join(dir, "panel.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2);
  const view = page.locator("tickwave-view");
  await expect(view).toHaveAttribute("shaping", "");
  await show(view, PULSES[0] + 30_000);
  const align = page.getByLabel("Align panel.tickwave by");
  await align.fill("5.001250 ms");
  await align.press("Tab");
  const hold = page.getByRole("button", { name: /^Hold panel\.tickwave where it is/ });
  return { view, hold };
}

/** Drags panel.tickwave's band `dx` px, from `from` of its width: where that is. */
async function drag(page: Page, view: Locator, dx: number, from = 0.25): Promise<{ x: number; y: number }> {
  const b = (await view.locator('.grip.head[aria-label*="panel.tickwave"]').boundingBox())!;
  const [x, y] = [b.x + b.width * from, b.y + b.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y, { steps: 6 });
  return { x, y };
}

/** The px that `ticks` take of the plot. */
const px = async (view: Locator, ticks: number, wide = 1_000_000) => (ticks / wide) * (await view.locator('.grip.head[aria-label*="panel.tickwave"]').boundingBox())!.width;

test("a recording held at one event and dragged at another is stretched between them, says by how much, and Save writes it so", async ({ page }) => {
  const { view, hold } = await lined(page);
  await expect(hold).toHaveAttribute("aria-pressed", "false");
  await expect(hold).toHaveText("Hold it here");
  await hold.click();
  await expect(hold).toHaveAttribute("aria-pressed", "true");
  await expect(hold).toHaveText("Held here");
  const { align, clock } = await at(view);
  expect(align).toBe(5_001_250);
  // On the edge the two share, by the panel's own ticks.
  expect(clock!.pins).toEqual([PULSES[0] - 5_001_250]);

  // The last event lies 495 µs early. Dragged nearly all of the way there it lands on TRIG's edge, and
  // let go a little further off it does too.
  await show(view, PULSES[4], 2_000_000);
  const says = view.locator(".align-says");
  const from = await drag(page, view, await px(view, 490_000, 2_000_000), 0.4);
  await expect(says).toHaveText(/^250\.0 ppm slow, SYNC ([↑↓]) on TRIG \1$/);
  await page.mouse.move(from.x + (await px(view, 475_000, 2_000_000)), from.y);
  await expect(says).toHaveText(/^2[34]\d\.\d ppm slow$/);
  await page.mouse.up();
  await expect(hold).toHaveText("250.0 ppm slow");
  await expect(hold).toHaveAccessibleName("Hold panel.tickwave where it is, its clock 250.0 ppm slow");
  const met = page.locator(".take-head").nth(1).locator(".met");
  await expect(met).toHaveText(MET);
  const { align: moved, clock: now } = await at(view);
  expect(now!.pins[0]).toBe(clock!.pins[0]);
  expect(now!.pins).toHaveLength(2);
  const factor = now!.stretch.num / now!.stretch.den;
  expect(Math.abs(factor - 1.00025)).toBeLessThan(1e-7);
  // The pin stays, and so its start came earlier.
  expect(Math.abs(moved + Math.floor(now!.pins[0] * factor) - (align + clock!.pins[0]))).toBeLessThanOrEqual(1);
  // A line at the pin in sight, and none for the one that isn't.
  await expect(view.locator(".held-at")).toHaveCount(1);

  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  const saved = join(dir, "saved.tickwave");
  writeFileSync(saved, readFileSync((await download.path())!));
  // Each of TRIG's edges has one of SYNC's within 20 ns, where the first had one 5 ms early and the last
  // half a ms more.
  const edges = (channel: string): number[] =>
    execFileSync(...tickwaveCommand("edges", saved, channel, "--json"), { cwd: REPO, encoding: "utf8" })
      .split("\n")
      .filter(Boolean)
      .map((l) => JSON.parse(l) as { tick?: number })
      .flatMap((e) => (e.tick === undefined ? [] : [e.tick]));
  const [trig, sync] = [edges("TRIG"), edges("SYNC")];
  expect(trig).toHaveLength(10);
  for (const t of trig) expect(Math.min(...sync.map((s) => Math.abs(s - t))), `the edge at ${t}`).toBeLessThanOrEqual(20);

  // Shape again has it held and stretched as it was, and says which edges met.
  await fromName(page, "Shape again");
  await expect(page.locator(".take-head")).toHaveCount(2);
  await expect(hold).toHaveText("250.0 ppm slow");
  expect(await at(page.locator("tickwave-view"))).toEqual({ align: moved, clock: now });
  await expect(met).toHaveText(MET);
});

test("let go, its clock runs alike again from where it was held, and the arrow keys stretch it while it's held", async ({ page }) => {
  const { view, hold } = await lined(page);
  await hold.click();
  const { align } = await at(view);
  await show(view, PULSES[4], 2_000_000);
  const grip = view.locator(".grip.head").nth(1);
  await expect(grip).toHaveAccessibleName(/^Stretch panel\.tickwave, held where it's pinned\. /);
  await grip.focus();
  for (let i = 0; i < 3; i++) await page.keyboard.press("Shift+ArrowRight");
  await expect(grip).toHaveAccessibleName(/its clock \d+\.\d ppm slow\. /);
  await expect(hold).toHaveText(/ppm slow$/);
  await page.keyboard.press("Shift+ArrowLeft");
  const { clock: stretched } = await at(view);
  expect(stretched!.stretch.num).toBeGreaterThan(stretched!.stretch.den);
  await hold.click();
  await expect(hold).toHaveText("Hold it here");
  await expect(view.locator(".held-at")).toHaveCount(0);
  expect(await at(view)).toEqual({ align, clock: null });
});

test("dragged with the pin in sight, it stretches as far as the pointer goes: the edge it's held at doesn't count as one to land on", async ({ page }) => {
  const { view, hold } = await lined(page);
  await hold.click();
  await drag(page, view, 10, 0.9);
  await expect(view.locator(".align-says")).toHaveText(/^2\.\d\d % slow$/);
  await page.mouse.up();
  await expect(hold).toHaveText(/^2\.\d\d % slow$/);
});

test("a recording of a merge keeps its stretch as another is added", async ({ page }) => {
  const { view, hold } = await lined(page);
  await hold.click();
  await show(view, PULSES[4], 2_000_000);
  await drag(page, view, await px(view, 490_000, 2_000_000), 0.4);
  await page.mouse.up();
  const met = page.locator(".take-head").nth(1).locator(".met");
  await expect(met).toHaveText(MET);
  const { align, clock } = await at(view);
  const says = (await hold.textContent())!;
  await page.locator("#add-files").setInputFiles(join(REPO, "web/fixtures/energy.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(3);
  // The three's axis ticks 12 times as fast as the two's.
  await expect.poll(() => at(page.locator("tickwave-view"))).toEqual({ align: 12 * align, clock: { stretch: clock!.stretch, pins: clock!.pins.map((t) => 12 * t) } });
  await expect(hold).toHaveText(says);
  await expect(met).toHaveText(MET);
  // The two edges go apart as it's stretched further.
  await view.locator(".grip.head").nth(1).focus();
  await page.keyboard.press("Shift+ArrowRight");
  await expect(met).toHaveText("");
});

test("a view of one recording refuses to stretch a group", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&editor");
  const view = page.locator("tickwave-view");
  await view.evaluate(async (v) => {
    Object.assign(v, { shaping: true, groups: [{ name: "one", channels: ["SWCLK"] }] });
    await (v as unknown as Merging).settled();
  });
  const refused = view.evaluate((v) => (v as unknown as { hold(name: string): void }).hold("one"));
  await expect(refused).rejects.toThrow("only a merge's preview can be stretched");
});
