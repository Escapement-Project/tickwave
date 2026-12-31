// The Open page's merge: a recording opened from this computer, another added beside it, lined up
// by its head's field, a channel left out, and saved. Save writes what `tickwave merge` writes with
// the same settings, and `tickwave verify` checks it against the two. identify-swd ticks at 1 GHz
// and the energy fixture at 96 MHz, so they merge at 12 GHz: 1 ms is 12,000,000 ticks. identify-swd
// opens with its sidecar, which the CLI reads beside it: its decoder's annotations come along. What
// more of it does here is merge-along.spec.ts's.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { about, entry as inName, factsSay, fromName } from "./corner.ts";
import { addingRow, openTimes } from "./menus.ts";
import { entry, list, openList, says, tool } from "./shelf.ts";
import { addNote } from "./note.ts";
import { tickwaveCommand } from "../test/cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const FIXTURES = join(REPO, "web/fixtures");
const DATA = join(REPO, "testdata");

function tickwave(args: string[]): string {
  return execFileSync(...tickwaveCommand(...args), { cwd: REPO, stdio: ["ignore", "pipe", "pipe"], encoding: "utf8" });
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

type Grouped = { groups: { name: string; channels: string[] }[]; aligns: Record<string, number> };

async function drawn(view: Locator): Promise<void> {
  await view.evaluate((v) => new Promise<void>((r) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? r() : v.addEventListener("tickwave-ready", () => r(), { once: true }))));
}

/** identify-swd opened with its sidecar, and the energy fixture added to it. */
async function merging(page: Page, goes = true): Promise<Locator> {
  if (goes) await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(["identify-swd.tickwave", "identify-swd.annotations.toml", "identify-swd.swd.jsonl"].map((f) => join(FIXTURES, f)));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(join(FIXTURES, "energy.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2);
  const view = page.locator("tickwave-view");
  await expect(view).toHaveAttribute("shaping", "");
  await drawn(view);
  return view;
}

test("a recording added merges with the one shown, each under its head, lined up by its field, and Save writes what tickwave merge does", async ({ page }) => {
  const view = await merging(page);
  expect(await view.evaluate((v) => (v as unknown as Grouped).groups.map((g) => [g.name, g.channels]))).toEqual([
    ["identify-swd.tickwave", ["SWCLK", "SWDIO"]],
    ["energy.tickwave", ["V", "I", "range", "under_range", "DIO0", "P"]],
  ]);
  // P, derived from I and V, has no row of its own: it comes with them.
  await expect(page.locator(".take-row[data-source]")).toHaveCount(7);
  const align = page.getByLabel("Align energy.tickwave by");
  await align.fill("1 ms");
  await align.press("Tab");
  expect((await view.evaluate((v) => (v as unknown as Grouped).aligns))["energy.tickwave"]).toBe(12_000_000);
  await page.getByLabel("Take under_range").uncheck();
  await expect(view).toHaveAttribute("channels", "SWCLK SWDIO V I P range under_range DIO0");
  // A channel's move goes to the merge in its own instrument's ticks: 1 µs is 12,000 merged ticks,
  // and 96 of the energy fixture's 96 MHz ones.
  const move = page.getByLabel("Move DIO0 by");
  await openTimes(page, "DIO0");
  await move.fill("-1 µs");
  await move.press("Tab");
  expect((await view.evaluate((v) => (v as unknown as { shape: Record<string, { offset: number }> }).shape)).DIO0.offset).toBe(-12_000);
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  expect(download.suggestedFilename()).toBe("identify-swd+energy.tickwave");
  const saved = readFileSync((await download.path())!);
  // The CLI with the same settings, to a file of the same name, which names its bundled files.
  const dir = scratch("escapement-tickwave-merge-");
  const out = join(dir, "identify-swd+energy.tickwave");
  const flags = [...["SWCLK", "SWDIO"].flatMap((c) => ["--channel", `1:${c}=${c}`]), ...["V", "I", "range", "DIO0"].flatMap((c) => ["--channel", `2:${c}=${c}`]), "--align", "2=1ms", "--offset", "DIO0=-1us"];
  tickwave(["merge", join(FIXTURES, "identify-swd.tickwave"), join(FIXTURES, "energy.tickwave"), ...flags, "-o", out]);
  const copy = join(dir, "saved.tickwave");
  writeFileSync(copy, saved);
  const bundled = (path: string, ...name: string[]) => execFileSync(process.execPath, ["scripts/bundled.ts", path, ...name], { encoding: "utf8" });
  // Beside the notes that the page takes along, it is the CLI's: the content, by its id, and what the merge bundles.
  const hand = "identify-swd+energy.annotations.toml";
  const id = (path: string) => /^recording_id = "blake3:.*"$/m.exec(bundled(path, hand))![0];
  expect(id(copy), `the saved recording's content is tickwave merge's with ${flags.join(" ")}`).toBe(id(out));
  expect(() => tickwave(["verify", copy, "--against", join(FIXTURES, "identify-swd.tickwave"), "--against", join(FIXTURES, "energy.tickwave")])).not.toThrow();
  // identify-swd's decoder's annotations came with it, from its sidecar, and the energy fixture's
  // bundled ones with it, under the merged recording's id.
  const generated = ["identify-swd+energy.swd.jsonl", "identify-swd+energy.verge.jsonl"];
  expect(JSON.parse(bundled(copy))).toEqual([hand, ...generated]);
  for (const name of generated) expect(bundled(copy, name), name).toBe(bundled(out, name));
  // So did what is written by hand, with nothing of it said to be left out.
  await expect(page.locator("#found")).toHaveText(/^What came along: \d+ notes on identify-swd\.tickwave; 5 notes on energy\.tickwave\.$/);
  // The merged recording opens as saved, and Shape again goes back to the merge as it was.
  await expect(view).not.toHaveAttribute("shaping");
  await factsSay(page, "Written", "merged in");
  await fromName(page, "Shape again");
  await expect(page.locator(".take-head")).toHaveCount(2);
  await expect(page.getByLabel("Take under_range")).not.toBeChecked();
  await drawn(page.locator("tickwave-view"));
  expect((await page.locator("tickwave-view").evaluate((v) => (v as unknown as Grouped).aligns))["energy.tickwave"]).toBe(12_000_000);
});

test("a merge opens on the window its view showed, its first recording aligned, and keeps the notes it brought with it", async ({ page }) => {
  const view = await merging(page);
  const align = page.getByLabel("Align identify-swd.tickwave by");
  await align.fill("1 ms");
  await align.press("Tab");
  const [start, end] = [240_000_000, 252_000_000];
  await view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start, end]);
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  await expect(page.locator("#found")).toContainText("It opens on the window shown.");
  await expect(view).not.toHaveAttribute("shaping");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window)).toEqual({ start, end });
  const saved = (await download.path())!;
  const bundled = (...name: string[]) => execFileSync(process.execPath, ["scripts/bundled.ts", saved, ...name], { encoding: "utf8" });
  expect(JSON.parse(bundled())).toEqual(["identify-swd+energy.annotations.toml", "identify-swd+energy.swd.jsonl", "identify-swd+energy.verge.jsonl"]);
  const hand = bundled("identify-swd+energy.annotations.toml");
  expect(hand).toMatch(/^include = \[.*swd\.jsonl.*verge\.jsonl/m);
  expect(hand).toMatch(/\n\[view\]\nstart = "20\.0+ ms"\nend = "21\.0+ ms"\n/);
});

test("a merge says that it decodes and pairs its edges once saved, and the recording saved does both", async ({ page }) => {
  const view = await merging(page);
  const rows = await addingRow(view);
  await expect(rows.locator(".options")).toHaveText("Decoders: save the merge first");
  await expect(rows.getByRole("button", { name: "A decoder from a module…" })).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await openList(view, "pairs");
  await expect(list(view)).toContainText("Save the merge first, then pair its edges.");
  await expect(list(view).locator(".spread")).toBeHidden();
  await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), page.locator("#save").click()]);
  await expect(view).not.toHaveAttribute("shaping", "");
  await drawn(view);
  await openList(view, "pairs");
  await expect.poll(() => says(view)).toMatch(/^all [\d,]+$/);
  await expect((await addingRow(view)).getByRole("option").first()).toBeVisible();
  await expect(rows.locator(".options")).not.toContainText("save the merge first");
});

test("what stands after a merge's notes in the foot comes once they are counted, and stays where it came", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.evaluate(() => {
    const places = new Set<number>();
    Object.assign(globalThis, { places });
    requestAnimationFrame(function look() {
      const pairs = document.querySelector("tickwave-view[shaping]")?.shadowRoot!.querySelector('[data-key="pairs"]');
      if (pairs) places.add(pairs.getBoundingClientRect().left);
      requestAnimationFrame(look);
    });
  });
  const view = await merging(page, false);
  await expect(entry(view, "notes")).toHaveText(/700/);
  await expect(entry(view, "pairs")).toBeVisible();
  const places = () => page.evaluate(() => (globalThis as unknown as { places: Set<number> }).places.size);
  await expect.poll(places).toBeGreaterThan(0);
  expect(await places()).toBe(1);
});

test("an alignment that doesn't read marks its field aria-invalid=\"true\"; put right, \"false\"", async ({ page }) => {
  await merging(page);
  const align = page.getByLabel("Align energy.tickwave by");
  await align.fill("soon");
  await align.press("Tab");
  await expect(page.locator("#problem")).toHaveText("energy.tickwave: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms.");
  await expect(align).toHaveAttribute("aria-invalid", "true");
  await align.fill("1 ms");
  await align.press("Tab");
  await expect(align).toHaveAttribute("aria-invalid", "false");
});

test("Remove takes a recording out, and with one left the page shows it alone", async ({ page }) => {
  await merging(page);
  await page.getByRole("button", { name: "Remove energy.tickwave" }).click();
  await expect(page.locator(".take-head")).toHaveCount(0);
  const view = page.locator("tickwave-view");
  await drawn(view);
  await expect(view).not.toHaveAttribute("shaping");
  await factsSay(page, "Recording", "identify-swd.tickwave");
  await expect((await addingRow(view)).getByRole("button", { name: "Add a recording to this one…" })).toBeVisible();
});

test("a capture added converts whole first, and a capture being shaped takes a recording", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  await expect(page.locator("#save")).toBeVisible({ timeout: 30_000 });
  // The capture's table, as converted, carries over as its rows in the merge.
  const first = page.locator(".take-row[data-source]").first();
  const name = await first.getAttribute("data-source");
  await first.locator("input.name").fill("RENAMED");
  await page.locator("#add-files").setInputFiles(join(FIXTURES, "middle-gap.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2);
  await expect(page.locator(`.take-row[data-source="${name}"] input.name`)).toHaveValue("RENAMED");
  await expect(page.locator(".take-head").first()).toContainText("demo-logic.vcd");
  // Adding a capture to the merge converts it, and it joins as a third recording.
  await page.locator("#add-files").setInputFiles(join(DATA, "import/marker.vcd"));
  await expect(page.locator(".take-head")).toHaveCount(3, { timeout: 30_000 });
  await expect(page.locator(".take-head").nth(2)).toContainText("marker.vcd");
});

test("a capture left alone by Remove doesn't take the notes of the one removed", async ({ page }) => {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(DATA, "import/demo-logic.vcd"));
  const [save, view] = [page.locator("#save"), page.locator("#stage tickwave-view")];
  await expect(save).toBeFocused({ timeout: 30_000 });
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  await addNote(view, "Of the VCD");
  // Saved, so that the page keeps the note for when the capture is shaped again.
  await Promise.all([page.waitForEvent("download", { timeout: 60_000 }), save.click()]);
  await expect(view).not.toHaveAttribute("shaping");
  page.on("dialog", (d) => void d.accept());
  await fromName(page, "Shape again");
  await expect(view).toHaveAttribute("shaping", "");
  await page.locator("#add-files").setInputFiles(join(DATA, "import/demo-mixed.sr"));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  await page.getByRole("button", { name: "Remove demo-logic" }).click();
  await expect(page.locator("#save-as")).toHaveValue("demo-mixed");
  await expect(save).toBeFocused({ timeout: 30_000 });
  await about(page);
  await expect(inName(page, "Order the notes in the file")).toHaveCount(0);
  await expect(page.locator("#notes .pick")).toHaveCount(0);
  await expect(page.locator("#problem")).toBeHidden();
});

test("a capture added says what its reader left out, by the capture's name, and one with nothing to take says why", async ({ page }) => {
  const dir = scratch("tickwave-merge-csv-");
  const table = (name: string, rows: string) => {
    writeFileSync(join(dir, name), `Time [s],A,D\n${rows}`);
    return join(dir, name);
  };
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(FIXTURES, "middle-gap.tickwave"));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(table("uneven.csv", "0,1.5,\n1,2.5,\n5,1.5,\n9,2.5,\n"));
  const problem = page.locator("#problem");
  await expect(problem).toContainText("uneven.csv has no channels tickwave can take.");
  await expect(problem).toContainText("A: its samples do not lie evenly in time");
  await expect(page.locator(".take-head")).toHaveCount(0);
  await page.locator("#add-files").setInputFiles(table("scope.csv", "0,1.5,0\n1,2.5,1\n5,1.5,1\n9,2.5,0\n"));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  await expect(page.locator("#skipped")).toHaveText("Left out: A in scope.csv: its samples do not lie evenly in time, and an analog channel's have to.");
});

test("an export whose files start at different times says so, alone and added to another, and is the CLI's recording", async ({ page }) => {
  const export_ = join(DATA, "saleae/two-starts");
  const says = "the files start at different times: digital_4_0.bin 30.809 ms after digital_3_0.bin. A Logic MSO's two ports do that, but files of two captures don't belong in one folder.";
  const skipped = page.locator("#skipped");
  await page.goto("/dist/site/open.html");
  await page.locator("#folder").setInputFiles(export_);
  await expect(page.locator("#save")).toBeFocused({ timeout: 30_000 });
  await expect(skipped).toHaveText(`T${says.slice(1)}`);
  const [download] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), page.locator("#save").click()]);
  const out = join(scratch("tickwave-starts-"), "cli.tickwave");
  tickwave(["convert", "saleae", export_, "-o", out, "--channel", "digital_3_0=digital_3_0", "--channel", "digital_4_0=digital_4_0"]);
  expect(readFileSync(await download.path()).equals(readFileSync(out)), "the saved recording is the CLI's").toBe(true);

  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(FIXTURES, "middle-gap.tickwave"));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(["digital_3_0.bin", "digital_4_0.bin"].map((f) => join(export_, f)));
  await expect(page.locator(".take-head")).toHaveCount(2, { timeout: 30_000 });
  await expect(skipped).toHaveText(new RegExp(`^In .+, ${says.replaceAll(".", "\\.")}$`));
});

/** The pointer's reading over `grip`'s row at merged tick `t`, its lines joined by newlines. */
async function readingAt(page: Page, view: Locator, grip: Locator, t: number): Promise<string> {
  // In the window's middle: at its edge the row can lie under the header.
  await grip.evaluate((g) => g.scrollIntoView({ block: "center" }));
  const plot = (await view.locator(".plot").boundingBox())!;
  const [xa, xb] = [plot.x + plot.width * 0.3, plot.x + plot.width * 0.7];
  const [ta, tb] = await view.evaluate((v, xs) => xs.map((x) => (v as HTMLElement & { tickAt(x: number): number }).tickAt(x)), [xa, xb]);
  const reading = view.locator('[part="reading"]');
  // From off the row, so a pointer already where it is going moves; again where a frame drawn
  // meanwhile hid the reading, or where the page scrolled meanwhile and left the pointer on another
  // row, as it does while it still brings the first recording's view into sight.
  let text = "";
  await expect(async () => {
    const g = (await grip.boundingBox())!;
    await page.mouse.move(xa, g.y - g.height);
    await page.mouse.move(xa + ((t + 0.5 - ta) * (xb - xa)) / (tb - ta), g.y + g.height / 2);
    await expect(reading).toBeVisible({ timeout: 1000 });
    text = await reading.innerText();
    expect((await grip.boundingBox())!.y, "the row moved under the pointer").toBe(g.y);
  }).toPass();
  return text.replace(/\u00a0/g, " ").replace(/, /g, "\n");
}

// The energy fixture's DIO0 loses its edges from 10.0 to 10.5 ms. The analyser's copy of it, made
// as the walk's input was, has them 1.5 ms later: at 12 GHz, 138,000,000 to 144,000,000 ticks.
test("the scissors keep A to B of every channel of a merge, each recording's in its own time, and pressed again give it all back", async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  const view = await merging(page);
  const align = page.getByLabel("Align energy.tickwave by");
  await align.fill("1.5 ms");
  await align.press("Enter");
  await expect.poll(() => view.evaluate((v) => (v as unknown as Grouped).aligns["energy.tickwave"])).toBe(18_000_000);
  type Keeps = { shape: Record<string, { keep: { from: number; to: number } | null }>; groups: { name: string; channels: string[] }[] };
  const keeps = () => view.evaluate((v) => {
    const { shape, groups } = v as unknown as Keeps;
    return Object.fromEntries(groups.map((g) => [g.name, g.channels.map((c) => shape[c].keep)]));
  });
  const all = await keeps();
  const [start, end] = [120_000_000, 240_000_000];
  await view.evaluate((v, [start, end]) => {
    const w = v as unknown as { selection: { start: number; end: number }; setWindow(a: number, b: number): void };
    w.selection = { start, end };
    w.setWindow(start - 12_000_000, end + 12_000_000);
  }, [start, end]);
  await tool(view, "trim").click();
  await expect(tool(view, "trim")).toHaveAttribute("aria-pressed", "true");
  const kept = await keeps();
  expect(Object.keys(kept).sort()).toEqual(["energy.tickwave", "identify-swd.tickwave"]);
  for (const k of kept["identify-swd.tickwave"]) expect(k).toEqual({ from: start, to: end });
  for (const k of kept["energy.tickwave"]) expect(k).toEqual({ from: start - 18_000_000, to: end - 18_000_000 });
  await tool(view, "trim").click();
  await expect(tool(view, "trim")).toHaveAttribute("aria-pressed", "false");
  expect(await keeps()).toEqual(all);
});

test("a merged recording's lost span moves with it, by its alignment field and by its grip", async ({ page }) => {
  const dir = scratch("tickwave-lost-");
  const analyser = join(dir, "analyser.tickwave");
  tickwave(["merge", join(FIXTURES, "energy.tickwave"), join(FIXTURES, "identify-swd.tickwave"), "--channel", "1:DIO0", "--channel", "2:SWCLK", "--channel", "2:SWDIO", "--align", "1=1.5ms", "--title", "analyser", "-o", analyser]);
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(FIXTURES, "energy.tickwave"));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(analyser);
  await expect(page.locator(".take-head")).toHaveCount(2);
  const view = page.locator("tickwave-view");
  await drawn(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(108_000_000, 168_000_000));
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const row = view.locator('.grip[aria-label^="Move analyser/DIO0,"]');
  // In the gap, the reading is that alone; a pulse the gap bounds says so on a line of its own.
  const lost = async (t: number) => (await readingAt(page, view, row, t)) === "edges lost";
  expect([await lost(141_000_000), await lost(123_000_000)]).toEqual([true, false]);
  // Lined up by its field, 1.5 ms earlier: the loss is where the energy capture's own is.
  const align = page.getByLabel("Align analyser.tickwave by");
  await align.fill("-1.5 ms");
  await align.press("Enter");
  await expect.poll(() => view.evaluate((v) => (v as unknown as Grouped).aligns["analyser.tickwave"])).toBe(-18_000_000);
  expect([await lost(123_000_000), await lost(141_000_000)]).toEqual([true, false]);
  // Its head's grip dragged, freely with Alt: the loss moves by what the drag moved it.
  const head = view.locator('.grip.head[aria-label^="Move analyser.tickwave,"]');
  await head.scrollIntoViewIfNeeded();
  const b = (await head.boundingBox())!;
  await page.keyboard.down("Alt");
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2 + 60, b.y + b.height / 2, { steps: 8 });
  await page.mouse.up();
  await page.keyboard.up("Alt");
  const by = await view.evaluate((v) => (v as unknown as Grouped).aligns["analyser.tickwave"]);
  expect(by).toBeGreaterThan(-18_000_000 + 3_000_000);
  expect([await lost(141_000_000 + by), await lost(123_000_000)]).toEqual([true, false]);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("a merge's rows and heads keep their fields on the screen, and so does a channel's sheet", async ({ page }) => {
    const dir = scratch("tickwave-narrow-");
    const analyser = join(dir, "analyser.tickwave");
    tickwave(["merge", join(FIXTURES, "energy.tickwave"), join(FIXTURES, "identify-swd.tickwave"), "--channel", "1:DIO0", "--channel", "2:SWCLK", "--channel", "2:SWDIO", "--align", "1=1.5ms", "--title", "analyser", "-o", analyser]);
    await page.goto("/dist/site/open.html");
    await page.locator("#files").setInputFiles(join(FIXTURES, "energy.tickwave"));
    await expect(page.locator("#name")).toBeVisible();
    await page.locator("#add-files").setInputFiles(analyser);
    await expect(page.locator(".take-head")).toHaveCount(2);
    await drawn(page.locator("tickwave-view"));
    const widths = await page.evaluate(() => ({ scroll: document.documentElement.scrollWidth, page: innerWidth }));
    expect(widths.scroll).toBeLessThanOrEqual(widths.page);
    // Every field and button of the rows is on the page.
    const rights = await page.locator(".take-row input, .take-row button, .take-head input, .take-head button, #channel input").evaluateAll((els) => els.map((e) => e.getBoundingClientRect().right));
    expect(rights.length).toBeGreaterThan(0);
    expect(Math.max(...rights)).toBeLessThanOrEqual(widths.page);
    await openTimes(page, "analyser/DIO0");
    await expect(page.getByLabel("Move analyser/DIO0 by")).toBeVisible();
    const after = await page.locator(".take-row input, .take-row button, .take-head input, .take-head button, #channel input").evaluateAll((els) => els.map((e) => e.getBoundingClientRect().right));
    expect(Math.max(...after)).toBeLessThanOrEqual(widths.page);
    const said = await page.getByLabel("Move analyser/DIO0 by").evaluate((f) => f.parentElement!.firstChild!.textContent);
    expect(said).toBe("Moved by");
  });
});

// The energy fixture merged with a copy of itself, DIO0 alone from each: their edges lie on each
// other, and the window shows them a few tens of pixels apart at the least.
test("a recording's grip snaps it onto the other's edges when let go within 24 px, says its alignment beside the pointer as it moves, and held at the plot's edge, scrolls the window that way", async ({ page }) => {
  const dir = scratch("tickwave-aids-");
  writeFileSync(join(dir, "copy.tickwave"), readFileSync(join(FIXTURES, "energy.tickwave")));
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(join(FIXTURES, "energy.tickwave"));
  await expect(page.locator("#name")).toBeVisible();
  await page.locator("#add-files").setInputFiles(join(dir, "copy.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2);
  for (const tr of await page.locator(".take-row[data-source]").all()) if (!(await tr.getAttribute("data-source"))!.endsWith("DIO0")) await tr.locator("input.take").uncheck();
  const view = page.locator("tickwave-view");
  // Room to drag the grip to the left, and the plot's right edge in the window: Firefox tells of no
  // move past the window's edge.
  await page.addStyleTag({ content: "#view { position: relative; left: 80px; width: calc(100% - 90px); }" });
  await drawn(view);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(0, 800_000));
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const aligned = () => view.evaluate((v) => (v as unknown as Grouped).aligns["copy.tickwave"] ?? 0);
  const said = view.locator(".align-says");
  const head = view.locator('.grip.head[aria-label^="Move copy.tickwave,"]');
  await head.scrollIntoViewIfNeeded();
  const b = (await head.boundingBox())!;
  // Beside the alignment in the band's middle.
  const [x, y] = [b.x + b.width / 4, b.y + b.height / 2];
  /** Drags the band `dx` px sideways from `from`, with Alt held where `alt`, and lets go where
   * `release`. */
  const drag = async (dx: number, alt = false, release = true, from = x) => {
    if (alt) await page.keyboard.down("Alt");
    await page.mouse.move(from, y);
    await page.mouse.down();
    await page.mouse.move(from + dx, y, { steps: 6 });
    if (!release) return;
    await page.mouse.up();
    if (alt) await page.keyboard.up("Alt");
  };
  // 15 px on, short of the 6 px snap while it moves: said beside the pointer, on no edge.
  await drag(15, false, false);
  await expect(said).toBeVisible();
  await expect(said).toHaveText(/^Aligned by \d[\d.]*\u00a0.s$/);
  const moving = await aligned();
  expect(moving).toBeGreaterThan(0);
  // Let go there, within 24 px of the edges it left: back on them, and the label goes.
  await page.mouse.up();
  await expect.poll(aligned).toBe(0);
  await expect(said).toHaveCount(0);
  // With Alt, it stays where it is let go.
  await drag(15, true);
  expect(await aligned()).toBe(moving);
  // Within 6 px while it moves, it says so.
  await view.evaluate((v) => void ((v as unknown as Grouped).aligns = { "copy.tickwave": 0 }));
  await drag(5, false, false);
  await expect(said).toHaveText(/, copy\/DIO0 [↑↓] on DIO0 [↑↓]$/);
  await page.mouse.up();
  // A press on the time, to type another, is no drag of it, though the hand shakes: it stays 15 px off.
  await view.evaluate((v, by) => void ((v as unknown as Grouped).aligns = { "copy.tickwave": by }), moving);
  const time = page.getByLabel("Align copy.tickwave by");
  const t = (await time.boundingBox())!;
  await drag(2, false, true, t.x + t.width / 2);
  await expect(time).toBeFocused();
  expect(await aligned()).toBe(moving);
  await view.evaluate((v) => void ((v as unknown as Grouped).aligns = { "copy.tickwave": 0 }));
  // Let go 40 px on, more than 24 px from any edge: it stays where it was let go.
  await drag(40);
  const perPx = moving / 15;
  expect(Math.abs((await aligned()) - 40 * perPx)).toBeLessThan(2 * perPx);
  // Taken hold of at the plot's left edge and dragged past it, it moves the recording by the pixels
  // dragged and no further, and the window stays.
  const start = () => view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start);
  await view.evaluate((v) => void ((v as unknown as Grouped).aligns = { "copy.tickwave": 0 }));
  const held = await start();
  await drag(-46, true, false, b.x + 4);
  await page.waitForTimeout(500);
  expect(await start()).toBe(held);
  await page.mouse.up();
  await page.keyboard.up("Alt");
  expect(Math.abs((await aligned()) + 46 * perPx)).toBeLessThan(2 * perPx);
  // Held at the plot's right edge, the window scrolls that way, and the recording with it.
  const plot = (await view.locator(".plot").boundingBox())!;
  const before = await view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start);
  await page.keyboard.down("Alt");
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(plot.x + plot.width - 2, y, { steps: 6 });
  await expect.poll(() => view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start)).toBeGreaterThan(before + 100_000);
  await page.mouse.up();
  await page.keyboard.up("Alt");
  const after = await view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start);
  // The window stops when the grip is let go.
  await page.waitForTimeout(200);
  expect(await view.evaluate((v) => (v as unknown as { window: { start: number } }).window.start)).toBe(after);
});
