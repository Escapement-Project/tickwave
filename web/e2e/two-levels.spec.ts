// The form that makes a digital channel from an analog one, on the Open page: two levels on the trace,
// what they give under it, and the channel added, changed and taken out.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { drag, finger, middle } from "./finger.ts";
import { addFrom, fromRow, openTimes, rowOrder, rowSheet } from "./menus.ts";
import { rowNames, traceMiddle } from "./rows.ts";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const ADDING = "A channel worked out from others…";
/** How many periods the capture has, and in each a pulse from 0 V to 3.3 V and one that only gets to 1.65 V. */
const PERIODS = 20;

let dir = "";
const at = (name: string) => join(dir, name);
/** `V` as `PERIODS` says, a sample each µs, by 0.33 V a sample; `REF` beside it, and `FLAT` at one value. */
function table(): string {
  const up = (to: number) => Array.from({ length: to }, (_, k) => (k + 1) * 0.33);
  const pulse = (to: number, holds: number) => [...up(to), ...Array<number>(holds).fill(to * 0.33), ...up(to - 1).reverse(), 0];
  const period = [...Array<number>(60).fill(0), ...pulse(10, 40), ...Array<number>(50).fill(0), ...pulse(5, 20)];
  const v = Array.from({ length: PERIODS }, () => period).flat();
  return ["Time [us],V (V),REF (V),FLAT (V)", ...v.map((x, i) => `${i},${x.toFixed(2)},${i % 2 ? "1.5" : "1.6"},0.8`)].join("\n");
}

test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "two-levels-"));
  writeFileSync(at("scope.csv"), table());
  for (const [name, channels] of [["made", ["V", "REF", "FLAT"]], ["alone", ["V"]]] as const) command("convert", "csv", at("scope.csv"), "-o", at(`${name}.tickwave`), ...headers(channels));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

const headers = (channels: readonly string[]) => channels.flatMap((c) => ["--channel", `${c}=${c}`]);
const command = (...args: string[]) => execFileSync(...tickwaveCommand(...args), { cwd: REPO, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const form = (view: Locator) => view.getByRole("group", { name: /^Digital from/ });
const level = (view: Locator, name: "high" | "low" | "both") => view.getByRole("slider", { name, exact: true });
const field = (view: Locator, name: "High from" | "and low from") => form(view).getByLabel(name);
const add = (view: Locator, says = "Add the row") => form(view).getByRole("button", { name: says });
const count = (view: Locator) => form(view).getByRole("status");
/** That `n` edges are counted, by what is seen of it. */
const counts = (view: Locator, n: number | string) => expect(count(view)).toHaveText(new RegExp(`^${n}\\s*edges$`), { useInnerText: true });
const plain = (says: string | null) => says!.replaceAll("\u00a0", " ");
const reads = async (view: Locator, name: "high" | "low" | "both") => plain(await level(view, name).getAttribute("aria-valuetext"));

async function open(page: Page, name = "made.tickwave"): Promise<Locator> {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(at(name));
  await expect(viewOf(page)).toBeVisible({ timeout: 30_000 });
  await settled(viewOf(page));
  return viewOf(page);
}

/** What a right click on the trace of `channel` drops down. */
async function menuOn(page: Page, view: Locator, channel: string): Promise<Locator> {
  const plot = (await view.locator(".drawing").boundingBox())!;
  await page.mouse.click(plot.x + plot.width * 0.6, plot.y + (await traceMiddle(view, channel)), { button: "right" });
  return view.locator('[part~="context-menu"]');
}

/** The form on `channel` by a right click on its trace, its levels there and its edges counted. */
async function onto(page: Page, view: Locator, channel = "V"): Promise<void> {
  await (await menuOn(page, view, channel)).getByRole("menuitem", { name: `Digital from ${channel}…` }).click();
  await expect(count(view)).toHaveText(/^\d/);
}

/** How high on the page `value` is, by where the two levels are and what they read. */
async function heightOf(view: Locator, value: number): Promise<number> {
  const ends = await Promise.all((["high", "low"] as const).map(async (name) => [Number(await level(view, name).getAttribute("aria-valuenow")), (await middle(level(view, name)))[1]] as const));
  const [[v0, y0], [v1, y1]] = ends;
  return y0 + ((value - v0) / (v1 - v0)) * (y1 - y0);
}

/** Takes hold of the level `name` and brings it to `value`, still held. */
async function pull(page: Page, view: Locator, name: "high" | "low" | "both", y: number): Promise<void> {
  const [x, from] = await middle(level(view, name));
  await page.mouse.move(x, from);
  await page.mouse.down();
  await page.mouse.move(x, y, { steps: 5 });
}

/** How often what the form draws goes from high to low or back, along the middle of the new row. */
const drawn = (view: Locator) =>
  view.locator(".levels-trace canvas").evaluate((c) => {
    const canvas = c as HTMLCanvasElement;
    const { data } = canvas.getContext("2d")!.getImageData(0, canvas.height >> 1, canvas.width, 1);
    let crossings = 0;
    for (let x = 1; x < canvas.width; x++) if (data[4 * x + 3] > 128 && data[4 * x - 1] <= 128) crossings++;
    return crossings;
  });

/** Where the parts that a drag of a level must not move are. */
const places = (view: Locator) => view.evaluate((v) => [...v.shadowRoot!.querySelectorAll(".levels-row input, .levels-row button, .levels-row .count > *, .level-flag")].map((e) => [e.getBoundingClientRect().x, e.getBoundingClientRect().width]));

test("two levels start between the two that a trace rests at, and a drag of one shows at once what they give", async ({ page }) => {
  const view = await open(page);
  await onto(page, view);
  expect([await reads(view, "high"), await reads(view, "low")]).toEqual(["2.20 V", "1.10 V"]);
  await expect(field(view, "High from")).toHaveValue(/^2\.20\s?V$/);
  await counts(view, 2 * PERIODS);
  await expect(form(view).getByLabel("Name")).toHaveValue("V digital");
  // It stands under its trace, before the next.
  const [top, foot] = await form(view).evaluate((e) => [e.getBoundingClientRect().top, e.getBoundingClientRect().bottom]);
  const plot = (await view.locator(".drawing").boundingBox())!;
  expect(plot.y + (await traceMiddle(view, "V"))).toBeLessThan(top);
  expect(plot.y + (await traceMiddle(view, "REF"))).toBeGreaterThan(foot);
  await settled(view);
  await expect.poll(() => drawn(view)).toBe(2 * PERIODS);

  const before = await places(view);
  await pull(page, view, "high", await heightOf(view, 1.5));
  expect(await reads(view, "high")).toBe("1.50 V");
  // While it is held what it gives is drawn, and not yet counted.
  await expect.poll(() => drawn(view)).toBe(4 * PERIODS);
  expect(await places(view)).toEqual(before);
  await page.mouse.up();
  await counts(view, 4 * PERIODS);
  await expect(field(view, "High from")).toHaveValue(/^1\.50\s?V$/);
});

test("the count is of the levels as they are, and unsaid while they move", async ({ page }) => {
  const view = await open(page);
  await onto(page, view);
  await counts(view, 2 * PERIODS);
  await level(view, "high").focus();
  const said = await view.evaluate(async (v) => {
    const [line, status] = [v.shadowRoot!.querySelector(".level-line.high")!, v.shadowRoot!.querySelector(".levels-row [role=status]")!];
    line.dispatchEvent(new KeyboardEvent("keydown", { key: "PageDown", bubbles: true }));
    return status.textContent;
  });
  expect(said).toMatch(/^…/);
  await counts(view, 2 * PERIODS);
});

test("the levels stop at each other, and where they meet the way a drag sets off says which goes", async ({ page }) => {
  const view = await open(page);
  await onto(page, view);
  const low = await reads(view, "low");
  await pull(page, view, "high", await heightOf(view, 0.3));
  await page.mouse.up();
  await expect(level(view, "both")).toBeVisible();
  expect(await reads(view, "both")).toBe(low);
  await expect(level(view, "low")).toBeHidden();
  const [, y] = await middle(level(view, "both"));
  await pull(page, view, "both", y + 40);
  await page.mouse.up();
  await expect(level(view, "high")).toBeVisible();
  expect(await reads(view, "high")).toBe(low);
  expect(parseFloat(await reads(view, "low"))).toBeLessThan(parseFloat(low));
});

test("the keys take a level by steps, Escape puts the form away, and nothing has changed", async ({ page }) => {
  const view = await open(page);
  const rows = await rowNames(view);
  await onto(page, view);
  await expect(level(view, "high")).toBeFocused();
  const step = async (key: string) => {
    const was = parseFloat(await reads(view, "high"));
    await page.keyboard.press(key);
    return parseFloat(await reads(view, "high")) - was;
  };
  const one = await step("ArrowUp");
  expect(one).toBeGreaterThan(0);
  expect(await step("PageUp")).toBeCloseTo(10 * one, 6);
  expect(await step("ArrowDown")).toBeCloseTo(-one, 6);
  await page.keyboard.press("Tab");
  await expect(level(view, "low")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(form(view)).toHaveCount(0);
  await expect(view.getByRole("slider", { name: /^(high|low|both)$/ })).toHaveCount(0);
  expect(await rowNames(view)).toEqual(rows);
  await expect(page.locator("#save")).toBeHidden();
});

test("a level typed moves its line as it reads as one, and the field then says it as the scale does", async ({ page }) => {
  const view = await open(page);
  await onto(page, view);
  await field(view, "High from").fill("1500mV");
  await expect.poll(() => reads(view, "high")).toBe("1.50 V");
  await expect(field(view, "High from")).toHaveValue("1500mV");
  await field(view, "High from").fill("1500mW");
  await expect(field(view, "High from")).toHaveAttribute("aria-invalid", "true");
  await page.keyboard.press("Tab");
  await expect(field(view, "High from")).toHaveValue(/^1\.50\s?V$/);
  await expect(field(view, "High from")).not.toHaveAttribute("aria-invalid");
  // Finer than the scale's steps it reads as typed.
  await field(view, "High from").fill("1.4567");
  await expect.poll(() => reads(view, "high")).toBe("1.4567 V");
});

test("pointing at an edge shows the sample that made it", async ({ page }) => {
  const view = await open(page);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(40, 160));
  await settled(view);
  await onto(page, view);
  await settled(view);
  const plot = (await view.locator(".levels-trace").boundingBox())!;
  const says = view.locator(".edge-says");
  // The first rise is on the 67th sample, 7 steps of 0.33 V up; the window is 120 µs.
  const x = plot.x + (plot.width * (66 - 40)) / 120;
  await page.mouse.move(x + 5, plot.y + plot.height / 2);
  await expect(says).toHaveText(/^66\s?µs, 2\.3\d*\s?V$/);
  const dot = await middle(view.locator(".edge-dot"));
  expect(Math.abs(dot[0] - x)).toBeLessThan(2);
  expect(Math.abs(dot[1] - (await heightOf(view, 2.31)))).toBeLessThan(2);
  const drop = (await view.locator(".edge-drop").boundingBox())!;
  expect(drop.y).toBeCloseTo(dot[1], 0);
  expect(drop.y + drop.height).toBeGreaterThan(plot.y);
  // The fall, from the trace itself.
  const fall = plot.x + (plot.width * (116 - 40)) / 120;
  await page.mouse.move(fall - 5, (await heightOf(view, 1.65)));
  await expect(says).toHaveText(/^116\s?µs, 1\.0\d*\s?V$/);
  await page.mouse.move(plot.x + (plot.width * (90 - 40)) / 120, plot.y + plot.height / 2);
  await expect(says).toHaveCount(0);
});

test("a trace at one value alone has both levels in the middle of its row, and no edges", async ({ page }) => {
  const view = await open(page);
  await onto(page, view, "FLAT");
  await expect(level(view, "both")).toBeVisible();
  await counts(view, 0);
  const [, y] = await middle(level(view, "both"));
  const plot = (await view.locator(".drawing").boundingBox())!;
  expect(Math.abs(y - (plot.y + (await traceMiddle(view, "FLAT"))))).toBeLessThan(4);
});

test("one added stands under its trace, says how it's made, is changed in its place, and taken out", async ({ page, browserName }) => {
  const view = await open(page);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(100, 900));
  await settled(view);
  await onto(page, view);
  await form(view).getByLabel("Name").fill("REF");
  await add(view).click();
  // Refused, it stays as it is, and says why.
  await expect(form(view).getByRole("alert")).toHaveText("REF: there are two channels by this name", { timeout: 20_000 });
  await expect(add(view)).toBeFocused();
  await form(view).getByLabel("Name").fill("RX");
  await field(view, "High from").fill("2");
  await add(view).click();
  await expect.poll(() => rowNames(view), { timeout: 20_000 }).toEqual(["V", "RX", "REF", "FLAT"]);
  await expect(form(view)).toHaveCount(0);
  await settled(view);
  expect(await view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window)).toMatchObject({ start: 100, end: 900 });
  await expect((await rowSheet(view, "RX")).locator("p").first()).toHaveText(/^from V: high from 2\s?V, low from 1\.1\s?V$/);

  // Its form and what comes of it stand where the reader has its row, and not under its trace.
  await view.getByRole("button", { name: "Move down" }).click();
  await expect.poll(() => rowNames(view)).toEqual(["V", "REF", "RX", "FLAT"]);
  await view.getByRole("button", { name: "Change its levels…" }).click();
  await expect(form(view).getByLabel("Name")).toHaveValue("RX");
  await expect.poll(() => reads(view, "high")).toBe("2.00 V");
  await expect.poll(() => rowNames(view)).toEqual(["V", "REF", "", "FLAT"]);
  await field(view, "High from").fill("1.5");
  await counts(view, 4 * PERIODS);
  await add(view, "Change the row").click();
  await expect.poll(() => rowNames(view), { timeout: 20_000 }).toEqual(["V", "REF", "RX", "FLAT"]);
  await settled(view);
  await expect((await rowSheet(view, "RX")).locator("p").first()).toHaveText(/^from V: high from 1\.5\s?V, low from 1\.1\s?V$/);
  await page.keyboard.press("Escape");

  const [d] = await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
  const path = at(`changed-${browserName}.tickwave`);
  await d.saveAs(path);
  expect(command("info", path)).toMatch(/^ {2}RX +digital.*V/m);
  await (await rowSheet(view, "RX")).getByRole("button", { name: "Take it out" }).click();
  await expect.poll(() => rowNames(view), { timeout: 20_000 }).toEqual(["V", "REF", "FLAT"]);
});

test("a capture is saved with one as the command line makes it, and a change keeps what is on it", async ({ page, browserName }) => {
  test.setTimeout(120_000);
  const view = await open(page, "scope.csv");
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  await fromRow(view, ADDING);
  const sheet = page.locator("#derive");
  await sheet.getByRole("button", { name: "Digital" }).click();
  // Only which channel is asked for here.
  await expect(sheet.getByLabel("Name")).toBeHidden();
  await expect(sheet.getByRole("combobox", { name: "From" }).locator("option")).toHaveText(["V", "REF", "FLAT"]);
  await sheet.getByRole("combobox", { name: "From" }).selectOption({ label: "V" });
  await sheet.getByRole("button", { name: "Set its levels" }).click();
  await expect(sheet).toBeHidden();
  await counts(view, 2 * PERIODS);
  await form(view).getByLabel("Name").fill("RX");
  await add(view).click();
  await expect(page.locator('.take-row[data-source="RX"] .says')).toHaveText(`${2 * PERIODS} edges`, { timeout: 30_000 });
  expect(await rowOrder(page)).toEqual(["V", "RX", "REF", "FLAT"]);

  const uart = await addFrom(view, "UART", /^UART$/);
  await uart.getByRole("combobox", { name: "line" }).selectOption({ label: "RX" });
  await uart.getByRole("button", { name: "Put it on" }).click();
  await expect.poll(() => view.evaluate((v) => JSON.stringify((v as unknown as { recipe: unknown }).recipe))).toContain("RX");
  await settled(view);
  await openTimes(page, "RX");
  await expect(page.locator("#channel")).toContainText(/from V: high from 2\.2\s?V, low from 1\.1\s?V/);
  await page.locator("#channel").getByRole("button", { name: "Change the levels of RX" }).click();
  await field(view, "High from").fill("1.5");
  await counts(view, 4 * PERIODS);
  await add(view, "Change the row").click();
  await expect(page.locator('.take-row[data-source="RX"] .says')).toHaveText(`${4 * PERIODS} edges`, { timeout: 30_000 });
  await expect.poll(() => view.evaluate((v) => JSON.stringify((v as unknown as { recipe: unknown }).recipe))).toContain("RX");
  await openTimes(page, "RX");
  await expect(page.locator("#channel")).toContainText(/high from 1\.5\s?V, low from 1\.1\s?V/);
  await page.keyboard.press("Escape");

  const [d] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  const [saved, cli] = [at(`capture-${browserName}.tickwave`), at(`cli-${browserName}.tickwave`)];
  await d.saveAs(saved);
  command("convert", "csv", at("scope.csv"), "-o", cli, "--digital", "RX=V:1.1V..1.5V");
  const edges = (path: string) => command("info", path).split("\n").filter((l) => /^ {2}RX /.test(l));
  expect(edges(saved)).toEqual(edges(cli));
  expect(edges(cli)[0]).toContain(`${4 * PERIODS} edges, from V: high from 1.5 V, low from 1.1 V`);
});

test("one in a capture has no grip of its own: it moves and is trimmed with its trace, as Save writes it", async ({ page, browserName }) => {
  test.setTimeout(120_000);
  const view = await open(page, "scope.csv");
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  const grips = () => view.locator(".grip").evaluateAll((all) => all.map((g) => /^Move (\w+)/.exec(g.getAttribute("aria-label")!)![1]));
  await fromRow(view, ADDING);
  await page.locator("#derive").getByRole("button", { name: "Digital" }).click();
  await page.locator("#derive").getByRole("button", { name: "Set its levels" }).click();
  await counts(view, 2 * PERIODS);
  await form(view).getByLabel("Name").fill("RX");
  await add(view).click();
  await expect.poll(() => rowOrder(page), { timeout: 30_000 }).toEqual(["V", "RX", "REF", "FLAT"]);
  await expect.poll(grips).toEqual(["V", "REF", "FLAT"]);
  await openTimes(page, "V");
  await page.getByLabel("Move V by", { exact: true }).fill("100 us");
  await page.getByLabel("Keep V from", { exact: true }).fill("1 ms");
  await page.keyboard.press("Tab");
  const lies = () => view.evaluate((v) => (v as unknown as { shape: Record<string, { offset: number; keep: { from: number } | null }> }).shape);
  await expect.poll(async () => (await lies()).V).toMatchObject({ offset: 100, keep: { from: 1000 } });
  expect((await lies()).RX).toEqual((await lies()).V);
  await expect(view.locator(".hint.shown")).toContainText("Trimmed: V");
  await page.keyboard.press("Escape");

  const [d] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  const [saved, cli] = [at(`moved-${browserName}.tickwave`), at(`moved-cli-${browserName}.tickwave`)];
  await d.saveAs(saved);
  command("convert", "csv", at("scope.csv"), "-o", cli, "--digital", "RX=V:1.1V..2.2V", "--offset", "V=100us", "--keep", "V=1ms..", "--keep", "RX=1ms..");
  const rx = (path: string) => command("info", path).split("\n").filter((l) => /^ {2}RX /.test(l));
  expect(rx(cli)[0]).toContain(`${2 * (PERIODS - 5)} edges`);
  expect(rx(saved)).toEqual(rx(cli));
});

test("with one analog channel the sheet goes straight to its levels", async ({ page }) => {
  const view = await open(page, "alone.tickwave");
  await fromRow(view, ADDING);
  await page.locator("#derive").getByRole("button", { name: "Digital" }).click();
  await expect(page.locator("#derive")).toBeHidden();
  await expect(form(view)).toHaveAccessibleName("Digital from V");
  await expect(level(view, "high")).toBeFocused();
});

test("one form stands at a time, goes to the trace asked for next, and away with its trace's row", async ({ page }) => {
  const view = await open(page);
  await onto(page, view);
  await onto(page, view, "REF");
  await expect(form(view)).toHaveCount(1);
  await expect(form(view)).toHaveAccessibleName("Digital from REF");
  await (await menuOn(page, view, "REF")).getByRole("menuitem", { name: /^Hide it/ }).click();
  await expect(form(view)).toHaveCount(0);
  await expect.poll(() => rowNames(view)).toEqual(["V", "FLAT"]);
});

test("a view outside the Open page has no way to one", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/overlaid.tickwave");
  const view = page.locator("#v");
  await expect.poll(() => rowNames(view)).toContain("V5");
  const menu = await menuOn(page, view, "V5");
  await expect(menu.getByRole("menuitem").first()).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: /^Digital from/ })).toHaveCount(0);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });
  test.skip(({ browserName }) => browserName !== "chromium", "a finger is only made in Chromium");

  test("a finger drags a level by its flag, and has 44 px for each part", async ({ page }) => {
    const view = await open(page, "alone.tickwave");
    await fromRow(view, ADDING);
    await page.locator("#derive").getByRole("button", { name: "Digital" }).click();
    await counts(view, 2 * PERIODS);
    for (const part of await form(view).locator("input, button").all()) expect((await part.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    const flag = await middle(level(view, "high").locator(".level-flag"));
    // It is reached a finger's width about its middle.
    for (const dy of [-21, 21]) expect(await view.evaluate((v, [x, y]) => v.shadowRoot!.elementFromPoint(x, y)?.closest(".level-line")?.getAttribute("aria-label"), [flag[0], flag[1] + dy] as const)).toBe("high");
    const f = await finger(page);
    await drag(f, flag, 0, (await heightOf(view, 1.5)) - (await heightOf(view, 2.2)));
    await expect.poll(async () => parseFloat(await reads(view, "high"))).toBeCloseTo(1.5, 1);
    await counts(view, 4 * PERIODS);
    // Beside the flags it moves along the capture.
    const before = await reads(view, "high");
    const window = () => view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start);
    await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(1000, 2000));
    await settled(view);
    const was = await window();
    await drag(f, [flag[0] - 150, (await middle(level(view, "high")))[1]], -80, 0);
    await expect.poll(window).toBeGreaterThan(was);
    expect(await reads(view, "high")).toBe(before);
  });
});
