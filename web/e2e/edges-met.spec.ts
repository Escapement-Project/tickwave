// Which edges met as a recording of a merge was dragged on the Open page: said beside the pointer, and
// beside its alignment once it's let go, for as long as the two lie on each other. PGOOD comes on 1.9 ms
// before nRESET goes, and the two TRIGs are 1.8 ms apart, so a drag can catch on the wrong one.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const US = 1_000;

function vcd(channels: Record<string, number[]>): string {
  const ids = Object.keys(channels).map((name, i) => [name, String.fromCharCode(33 + i)] as const);
  const changes = ids.flatMap(([name, id]) => channels[name].map((t, i) => [t, `${1 - (i % 2)}${id}`] as const)).sort((a, b) => a[0] - b[0]);
  const vars = ids.map(([name, id]) => `$var wire 1 ${id} ${name} $end`);
  return ["$timescale 1 ns $end", ...vars, "$enddefinitions $end", "#0", ...ids.map(([, id]) => `0${id}`), ...changes.map(([t, to]) => `#${t}\n${to}`), `#${20_000 * US}`, ""].join("\n");
}

let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "tickwave-met-"));
  writeFileSync(join(dir, "board.vcd"), vcd({ nRESET: [2_000 * US, 8_000 * US], TRIG: [4_800 * US, 5_300 * US] }));
  writeFileSync(join(dir, "supply.vcd"), vcd({ PGOOD: [6_100 * US], TRIG: [3_000 * US, 3_500 * US] }));
  for (const f of ["board", "supply"]) execFileSync(...tickwaveCommand("convert", "vcd", join(dir, `${f}.vcd`), "-o", join(dir, `${f}.tickwave`)), { cwd: REPO, stdio: "ignore" });
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

type Merging = { aligns: Record<string, number>; setWindow(a: number, b: number): void; settled(): Promise<void> };
const aligned = (view: Locator) => view.evaluate((v) => (v as unknown as Merging).aligns["supply.tickwave"]);

/** The two on one axis, with their first 10 ms in sight. */
async function merged(page: Page): Promise<{ view: Locator; met: Locator; says: Locator }> {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(dir, "board.tickwave"));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(join(dir, "supply.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2);
  const view = page.locator("tickwave-view");
  await expect(view).toHaveAttribute("shaping", "");
  await view.evaluate(async (v, end) => {
    (v as unknown as Merging).setWindow(0, end);
    await (v as unknown as Merging).settled();
  }, 10_000 * US);
  return { view, met: page.locator(".take-head").nth(1).locator(".met"), says: view.locator(".align-says") };
}

/** Takes hold of `grip` at its foot, where a phone has nothing else on the band, a quarter of the plot in or
 * on a row's own, and goes `us` µs to the right. */
async function drag(page: Page, view: Locator, grip: Locator, us: number): Promise<void> {
  const [b, band] = [(await grip.boundingBox())!, (await view.locator(".grip.head").first().boundingBox())!];
  const [x, y] = [b.x + Math.min(b.width / 2, band.width / 4), b.y + b.height - 6];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + (us / 10_000) * band.width, y, { steps: 6 });
}

const supply = (view: Locator) => view.locator('.grip.head[data-group="supply.tickwave"]');

test("a recording let go says beside its alignment which edge of it lies on whose, until one of the two moves", async ({ page }) => {
  const { view, met, says } = await merged(page);
  await expect(met).toHaveText("");
  await drag(page, view, supply(view), 1_895);
  await expect(says).toHaveText("Aligned by 1.900000 ms, PGOOD ↑ on nRESET ↓");
  await page.mouse.up();
  await expect(says).toHaveCount(0);
  await expect(met).toHaveText("PGOOD ↑ on nRESET ↓");
  await expect(page.locator(".take-head").first().locator(".met")).toHaveText("");

  // By the names the rows have.
  await page.locator('.take-row[data-source="PGOOD"] .name').fill("3V3_OK");
  await expect(met).toHaveText("3V3_OK ↑ on nRESET ↓");
  // Held where it is, it hasn't moved.
  const hold = page.getByRole("button", { name: /^Hold supply\.tickwave where it is/ });
  await hold.click();
  await expect(hold).toHaveText("Held here");
  await expect(met).toHaveText("3V3_OK ↑ on nRESET ↓");
  await hold.click();
  await expect(met).toHaveText("3V3_OK ↑ on nRESET ↓");

  // 100 µs back, the TRIGs meet.
  await drag(page, view, supply(view), -105);
  await expect(says).toHaveText("Aligned by 1.800000 ms, supply/TRIG ↑ on TRIG ↑");
  await page.mouse.up();
  await expect(met).toHaveText("supply/TRIG ↑ on TRIG ↑");
  // Another channel's own move leaves the two where they are, theirs doesn't.
  const move = async (key: string, by: string) => {
    await page.getByRole("button", { name: key, exact: true }).last().click();
    const field = page.getByLabel(`Move ${key} by`);
    await field.fill(by);
    await field.press("Enter");
  };
  await move("PGOOD", "1 us");
  await expect(met).toHaveText("supply/TRIG ↑ on TRIG ↑");
  await move("nRESET", "1 us");
  await expect(met).toHaveText("supply/TRIG ↑ on TRIG ↑");
  await page.getByLabel("Align board.tickwave by").fill("1 us");
  await page.getByLabel("Align board.tickwave by").press("Tab");
  await expect(met).toHaveText("");
});

test("a time typed says nothing of edges, nor does a drag that catches on none", async ({ page }) => {
  const { view, met, says } = await merged(page);
  const align = page.getByLabel("Align supply.tickwave by");
  await align.fill("1.9 ms");
  await align.press("Tab");
  expect(await aligned(view)).toBe(1_900 * US);
  await expect(met).toHaveText("");
  await page.keyboard.down("Alt");
  await drag(page, view, supply(view), 400);
  await expect(says).toHaveText(/^Aligned by 2\.\d+\sms$/);
  await page.mouse.up();
  await page.keyboard.up("Alt");
  await expect(met).toHaveText("");
});

test("a channel's own grip says which edges met beside the pointer alone", async ({ page }) => {
  const { view, met, says } = await merged(page);
  const grip = view.locator('.grip[aria-label^="Move PGOOD,"]');
  await drag(page, view, grip, 1_895);
  await expect(says).toHaveText("Moved by 1.900000 ms, PGOOD ↑ on nRESET ↓");
  await page.mouse.up();
  await expect(met).toHaveText("");
});

for (const [width, height] of [[1440, 900], [1000, 800], [390, 844]] as const) {
  test(`at ${width} px, the edges that met come beside the alignment with nothing moved for them`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const { view, met } = await merged(page);
    const boxes = async () => {
      const head = page.locator(".take-head").nth(1);
      return Promise.all([head.locator(".pill"), head.locator(".fold"), page.locator('.take-row[data-source="PGOOD"]'), page.locator('.take-row[data-source="supply/TRIG"]')].map((e) => e.boundingBox()));
    };
    const before = await boxes();
    await drag(page, view, supply(view), 1_895);
    await page.mouse.up();
    await expect(met).toHaveText("PGOOD ↑ on nRESET ↓");
    expect(await boxes()).toEqual(before);
    // All of it stands on the band, clear of the pill.
    const [words, pill, band] = [(await met.boundingBox())!, before[0]!, (await supply(view).boundingBox())!];
    expect(words.x).toBeGreaterThanOrEqual(band.x);
    expect(words.x + words.width).toBeLessThanOrEqual(band.x + band.width);
    expect(words.y).toBeGreaterThanOrEqual(band.y);
    expect(words.y + words.height).toBeLessThanOrEqual(band.y + band.height);
    expect(words.x >= pill.x + pill.width || words.y >= pill.y + pill.height).toBe(true);
    // The full words, none cut short.
    expect(await met.locator("b").evaluateAll((names) => names.every((b) => b.scrollWidth <= b.clientWidth))).toBe(true);
  });
}
