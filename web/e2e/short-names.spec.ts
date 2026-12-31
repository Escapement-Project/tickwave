// The names of a simulator's wires: drawn without the scopes that all of the recording's channels
// share, with the whole path in their titles, in their sheets and for a screen reader. The dump is
// made here.

import { test, expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { tickwaveCommand } from "../test/cli.ts";
import { addFrom, addingRow } from "./menus.ts";
import { measure, openMeasure } from "./measures.ts";
import { form as noteForm, noteButton, press } from "./note.ts";
import { rowNames } from "./rows.ts";
import { find, list, openList, rows } from "./shelf.ts";

const PATHS = ["testbench.board.i2c.scl", "testbench.board.i2c.sda", "testbench.board.spi.scl"];
const SHORT = ["i2c.scl", "i2c.sda", "spi.scl"];

/** A dump of `paths`, each wire in its scopes and changing 20 times. */
function dump(paths: readonly string[]): string {
  const wires = paths.flatMap((path, i) => {
    const [scopes, name] = [path.split(".").slice(0, -1), path.split(".").at(-1)];
    return [...scopes.map((s) => `$scope module ${s} $end`), `$var wire 1 ${"!#%&"[i]} ${name} $end`, ...scopes.map(() => "$upscope $end")];
  });
  const levels = (level: number) => paths.map((_, i) => `${level}${"!#%&"[i]}`);
  const changes = Array.from({ length: 20 }, (_, k) => [`#${(k + 1) * 1000}`, ...levels((k + 1) % 2)]);
  return ["$timescale 1ns $end", ...wires, "$enddefinitions $end", "#0", ...levels(0), ...changes.flat(), "#21000", ""].join("\n");
}

const settled = (view: Locator) => view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());

/** A view of the recording converted from a dump of `paths`. */
async function recorded(page: Page, info: TestInfo, paths = PATHS): Promise<Locator> {
  const [vcd, file] = ["vcd", "tickwave"].map((ext) => info.outputPath(`bench.${ext}`));
  writeFileSync(vcd, dump(paths));
  execFileSync(...tickwaveCommand("convert", "vcd", vcd, "-o", file), { stdio: "ignore" });
  // The words the frames draw, the names among them.
  await page.addInitScript(() => {
    const drawn = ((window as unknown as { drawn: string[] }).drawn = []) as string[];
    const { fillText } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest) {
      drawn.push(text);
      fillText.call(this, text, ...rest);
    };
  });
  await page.route("**/fixtures/bench.tickwave", (r) => r.fulfill({ body: readFileSync(file) }));
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/bench.tickwave");
  const view = page.locator("#v");
  await settled(view);
  return view;
}

/** The Open page with the files `dumps` on it, the first opened and the others added to it. */
async function opened(page: Page, ...dumps: { name: string; paths: readonly string[] }[]): Promise<Locator> {
  const files = dumps.map(({ name, paths }) => ({ name, mimeType: "text/plain", buffer: Buffer.from(dump(paths)) }));
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(files[0]);
  await expect(own(page)).toHaveCount(dumps[0].paths.length);
  for (const f of files.slice(1)) await page.locator("#add-files").setInputFiles(f);
  await expect(own(page)).toHaveCount(dumps.flatMap((d) => d.paths).length);
  return page.locator("tickwave-view");
}

/** Which of `names` the view's frames have drawn. */
const drew = (page: Page, names: readonly string[]) =>
  page.evaluate((names) => names.filter((n) => (window as unknown as { drawn: string[] }).drawn.includes(n)), names);

/** The names of a capture's own at its rows. */
const own = (page: Page) => page.locator(".take-row .own");
/** The names in the names' column. */
const names = (view: Locator) => view.locator('[part~="row-name"] button.name');

test("a recording's rows go without the scopes that all share, and their titles and sheets have the path", async ({ page }, info) => {
  const view = await recorded(page, info);
  expect(await drew(page, [...SHORT, ...PATHS])).toEqual(SHORT);
  for (const [i, path] of PATHS.entries()) {
    await expect(names(view).nth(i)).toHaveAttribute("title", new RegExp(`^${path.replaceAll(".", "\\.")}\\b`));
    await expect(names(view).nth(i)).toHaveAccessibleName(path);
  }
  await names(view).nth(2).click();
  const sheet = view.locator(".channel-dialog");
  await expect(sheet.locator("h2")).toHaveText(SHORT[2]);
  await expect(sheet).toContainText(PATHS[2]);
  // One hidden is offered by its short name, and typing either finds it.
  await sheet.getByRole("button", { name: "Hide it", exact: true }).click();
  await expect(names(view)).toHaveCount(2);
  const add = await addingRow(view);
  const offered = add.locator("[role=option] .label");
  for (const typed of ["spi.scl", "testbench.board.spi"]) {
    await add.locator("input.find").fill(typed);
    await expect(offered.first()).toHaveText(SHORT[2]);
  }
});

test("a find takes a wire by its short name and by its path", async ({ page }, info) => {
  const view = await recorded(page, info);
  for (const typed of ["i2c.sda", PATHS[1]]) {
    await find(view, typed);
    await expect(rows(view)).toHaveCount(1);
    await expect(rows(view)).toContainText(SHORT[1]);
    await expect(rows(view)).not.toContainText(PATHS[1]);
    await expect(rows(view)).toHaveAccessibleName(PATHS[1]);
  }
});

test("a decoder's wires are chosen by their short names, each standing for its path", async ({ page }, info) => {
  const view = await recorded(page, info);
  const form = await addFrom(view, "clock", /^Clock$/);
  const wire = form.locator("select").first();
  expect(await wire.locator("option").allTextContents()).toEqual(expect.arrayContaining(SHORT.map((n) => expect.stringContaining(n))));
  await expect(wire.locator("option", { hasText: "testbench" })).toHaveCount(0);
  await wire.selectOption({ label: `${SHORT[1]} (20 edges)` });
  await expect(wire).toHaveValue(PATHS[1]);
  await expect(wire).toHaveAttribute("title", `${PATHS[1]} (20 edges)`);
  await form.getByRole("button", { name: "Put it on", exact: true }).click();
  await expect(form).toBeHidden();
  await expect.poll(() => rowNames(view)).toEqual([PATHS[0], `Clock, ${PATHS[1]}`, PATHS[2]]);
});

test("a list's chosen wire is cut at its start, and the others keep their names", async ({ page }, info) => {
  const short = ["clk", ...["scl_io", "sda_io"].map((n) => `i2c_master_core_of_the_second_bus.${n}`)];
  const view = await recorded(page, info, short.map((n) => `testbench.board.${n}`));
  const reads = (s: Locator) => s.evaluate((s) => [...(s as HTMLSelectElement).options].map((o) => o.text));
  const form = await addFrom(view, "i2c", /^I2C$/);
  const fields = form.locator(".wires select");
  for (const k of [0, 1]) await fields.nth(k).selectOption(`testbench.board.${short[k + 1]}`);
  await expect.poll(() => reads(fields.nth(0))).toEqual(["none", "clk (20 edges)", expect.stringMatching(/^….*\.scl_io$/), `${short[2]} (20 edges)`]);
  await expect.poll(() => reads(fields.nth(1))).toEqual(["none", "clk (20 edges)", `${short[1]} (20 edges)`, expect.stringMatching(/^….*\.sda_io$/)]);
  await expect(fields.nth(0)).toHaveAttribute("title", `testbench.board.${short[1]} (20 edges)`);
  await page.keyboard.press("Escape");
  await expect(form).toBeHidden();

  await openList(view, "pairs");
  const from = list(view).locator(".pairing select").first();
  await from.selectOption({ label: short[1] });
  await expect.poll(() => reads(from)).toEqual(["clk", expect.stringMatching(/^….*\.scl_io$/), short[2]]);
  await expect(from).toHaveAttribute("title", `testbench.board.${short[1]}`);
  await from.selectOption({ label: "clk" });
  await expect.poll(() => reads(from)).toEqual(short);
});

test("on a phone a note's wire keeps within its form, however long its name", async ({ page }) => {
  const names = ["scl_io", "sda_io"].map((n) => `testbench.i2c_master_core_of_the_second_bus_with_its_synchronizer.${n}`);
  const view = await opened(page, { name: "bench.vcd", paths: [...names, "testbench.clk"] });
  await settled(view);
  await view.evaluate((v) => void ((v as unknown as { selection: unknown }).selection = { start: 0, end: 21_000 }));
  await noteButton(view).click();
  await press(view, "more").click();
  await page.setViewportSize({ width: 390, height: 844 });
  const wire = noteForm(view).getByLabel("Of which wire");
  await expect(wire.locator("option:checked")).toHaveText(/^….*\.scl_io$/);
  const [field, form] = await Promise.all([wire, noteForm(view)].map((e) => e.boundingBox()));
  expect(field!.x + field!.width).toBeLessThanOrEqual(form!.x + form!.width);
});

test("the measures name a wire short, and say its path", async ({ page }, info) => {
  const view = await recorded(page, info);
  await view.evaluate((v) => void ((v as unknown as { selection: unknown }).selection = { start: 0, end: 21_000 }));
  await openMeasure(view);
  const heads = measure(view).locator("tr.of th");
  await expect(heads).toHaveCount(3);
  await expect(heads.locator("span:not(.note)")).toHaveText(SHORT);
  for (const [i, path] of PATHS.entries()) await expect(heads.nth(i)).toHaveAccessibleName(path);
});

test("a capture's wires are listed short, but the one whose short name is typed for another", async ({ page }) => {
  await opened(page, { name: "bench.vcd", paths: PATHS });
  await expect(own(page)).toHaveText(SHORT);
  await page.getByLabel(`Name for ${PATHS[2]}`, { exact: true }).fill(SHORT[0]);
  await expect(own(page)).toHaveText([PATHS[0], SHORT[1], SHORT[2]]);
  await page.getByLabel(`Name for ${PATHS[2]}`, { exact: true }).fill("");
  await expect(own(page)).toHaveText(SHORT);
  // Hiding a row leaves the others' names.
  await page.getByLabel(`Take ${PATHS[2]}`, { exact: true }).uncheck();
  await expect(own(page)).toHaveText(SHORT);
});

test("in a merge the names go without the scopes that the wires of every recording share", async ({ page }) => {
  await opened(page, { name: "bench.vcd", paths: PATHS }, { name: "other.vcd", paths: ["testbench.clk"] });
  await expect(own(page)).toHaveText([...SHORT.map((n) => `board.${n}`), "clk"]);
});
