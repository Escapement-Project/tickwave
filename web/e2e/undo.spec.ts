// Undo and Redo on the site's Open page: what a step is, that each puts back all it changed and nothing
// of what came after, what the plot says of something taken away, and what counts as unsaved while it is
// on its way. The words are testdata/view/undo.json's, which web/test holds.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tickwaveCommand } from "../test/cli.ts";
import { about, entry as inName } from "./corner.ts";
import { holdable } from "./held.ts";
import { addFrom, fromPageMenu, openTimes, rowOrder, rowSheet } from "./menus.ts";
import { addNote, form, label, noteButton, press, put, spread } from "./note.ts";
import { rowMiddle, rowNames } from "./rows.ts";
import { details, entry, openList, rows } from "./shelf.ts";

const PAGE = "/dist/site/open.html";
const REPO = new URL("../..", import.meta.url).pathname;

/** One note, and a decoder that reads TX, for uart.tickwave. */
const SIDECAR = `# Kept as it is.
format = "tickwave-annotations/1.1"
recording_id = "blake3:3c5eabd275573da6dcbef563a0bca6b27646466225b3f4127ee1a70193ae4c6c"

[[annotation]]
id = "first"   # by hand
start = "10 us"
end = "60 us"
label = "The first"

[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { baud = 115200 }
`;

let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "tickwave-undo-"));
  const vcd = (name: string, edges: number[], end: number) => ["$timescale 1 ns $end", `$var wire 1 ! ${name} $end`, "$enddefinitions $end", "#0", "0!", ...edges.map((t, i) => `#${t}\n${i % 2 === 0 ? 1 : 0}!`), `#${end}`, ""].join("\n");
  writeFileSync(join(dir, "board.vcd"), vcd("TRIG", [10_000, 20_000, 300_000, 310_000], 400_000));
  writeFileSync(join(dir, "panel.vcd"), vcd("SYNC", [30_000, 40_000, 320_000, 330_000], 400_000));
  for (const f of ["board", "panel"]) execFileSync(...tickwaveCommand("convert", "vcd", join(dir, `${f}.vcd`), "-o", join(dir, `${f}.tickwave`)), { cwd: REPO, stdio: "ignore" });
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

type Viewer = {
  settled(): Promise<void>;
  setWindow(start: number, end: number): void;
  readonly window: { start: number; end: number };
  readonly annotationsText: string | null;
  readonly decoders: { id: string }[];
  readonly shape: Record<string, unknown>;
  readonly aligns: Record<string, number>;
  readonly clocks: Record<string, unknown>;
};
const of = <T>(view: Locator, what: (v: Viewer) => T | Promise<T>) => view.evaluate(what as unknown as (v: Element) => Promise<T>);
const settled = (view: Locator) => of(view, (v) => v.settled());
const file = (view: Locator) => of(view, (v) => v.annotationsText);
const said = (view: Locator) => view.locator(".hint.shown").filter({ has: view.page().getByRole("button", { name: "Undo" }) });
const undo = (page: Page) => page.keyboard.press("Control+z");
const redo = (page: Page) => page.keyboard.press("Control+Shift+Z");

/** uart.tickwave with that sidecar, once its file is read. */
async function open(page: Page, sidecar = SIDECAR): Promise<Locator> {
  await page.route("**/fixtures/uart.annotations.toml", (route) => route.fulfill({ body: sidecar, contentType: "application/toml" }));
  await page.goto(`${PAGE}?src=../../fixtures/uart.tickwave&annotations=fixtures/uart.annotations.toml`);
  return shown(page);
}

async function shown(page: Page): Promise<Locator> {
  const view = page.locator("#stage tickwave-view");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  return view;
}

async function given(page: Page, ...files: string[]): Promise<Locator> {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(files);
  return shown(page);
}

/** What Undo and Redo say under the recording's name, null where one is dimmed. */
async function offered(page: Page): Promise<(string | null)[]> {
  await about(page);
  const says: (string | null)[] = [];
  for (const which of [/^Undo/, /^Redo/]) {
    const e = inName(page, which);
    says.push((await e.isDisabled()) ? null : (await e.locator("span:not(.more)").first().textContent())!);
  }
  await page.keyboard.press("Escape");
  return says;
}

/** Makes each of `changes`, then takes all back and makes all again: `read` finds each time what it
 * found then, and Undo names what it takes back. */
async function thereAndBack(page: Page, read: () => Promise<unknown>, changes: readonly (readonly [says: string, change: () => Promise<unknown>])[]): Promise<void> {
  const stood = [await read()];
  for (const [says, change] of changes) {
    await change();
    await expect.poll(read, says).not.toEqual(stood.at(-1));
    await expect.poll(() => offered(page)).toEqual([`Undo: ${says}`, null]);
    stood.push(await read());
  }
  for (let k = changes.length; k-- > 0; ) {
    await undo(page);
    await expect.poll(read, `${changes[k][0]}, taken back`).toEqual(stood[k]);
    await expect.poll(() => offered(page)).toEqual([k > 0 ? `Undo: ${changes[k - 1][0]}` : null, `Redo: ${changes[k][0]}`]);
  }
  for (const [k, [says]] of changes.entries()) {
    await redo(page);
    await expect.poll(read, `${says}, made again`).toEqual(stood[k + 1]);
  }
}

async function takeOut(view: Locator): Promise<void> {
  await openList(view, "notes");
  await rows(view).first().click();
  await details(view).getByRole("button", { name: "Remove the note", exact: true }).click();
  await details(view).getByRole("button", { name: "Remove it", exact: true }).click();
}

test("a note added is taken back and made again, by the keys and under the recording's name, and the plot says nothing of it", async ({ page }) => {
  const view = await open(page);
  expect(await offered(page)).toEqual([null, null]);
  await addNote(view, "The second");
  const added = await file(view);
  await expect(said(view)).toHaveCount(0);
  await about(page);
  await inName(page, "Undo: note added").click();
  await expect(page.locator("#about")).toBeHidden();
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await expect(page.locator("#save")).toBeHidden();
  expect(await offered(page)).toEqual([null, "Redo: note added"]);
  await redo(page);
  await expect.poll(() => file(view)).toBe(added);
  await expect(page.locator("#save")).toBeVisible();
  // Another change leaves nothing to make again.
  await undo(page);
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await addNote(view, "Another");
  expect(await offered(page)).toEqual(["Undo: note added", null]);
});

test("a note taken out says so with an Undo beside it, which puts it back in its place with its comment and brings it into sight", async ({ page }) => {
  const view = await open(page);
  await takeOut(view);
  await expect(said(view)).toHaveText("Taken out: The firstUndo");
  expect(await file(view)).not.toContain("The first");
  await of(view, (v) => v.setWindow(200_000, 220_000));
  await settled(view);
  await said(view).getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await expect(said(view)).toHaveCount(0);
  await expect.poll(() => of(view, (v) => v.window.start)).toBeLessThan(60_000);
  // In sight, it leaves the window as it is.
  await redo(page);
  await expect.poll(() => file(view)).not.toContain("The first");
  await settled(view);
  const window = await of(view, (v) => ({ ...v.window }));
  await undo(page);
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await settled(view);
  expect(await of(view, (v) => ({ ...v.window }))).toEqual(window);
});

test("a decoder taken off comes back with its settings, and is run again", async ({ page }) => {
  const view = await open(page);
  const name = (await rowNames(view)).find((n) => n.startsWith("UART"))!.split(",")[0];
  await view.locator('[part~="row-name"]').getByRole("button", { name, exact: true }).click({ button: "right" });
  await view.getByRole("menuitem", { name: "Take it off" }).click();
  await expect(said(view)).toHaveText(`Taken off: ${name}Undo`);
  await expect.poll(() => file(view)).not.toContain("[[decode]]");
  await undo(page);
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await expect(entry(view, "tx")).toBeVisible();
  await expect.poll(() => of(view, (v) => v.decoders.map((d) => d.id))).toEqual(["tx"]);
});

test("rows hidden, kept at the top and moved go back one press at a time, a run of the arrow keys and a drag each being one", async ({ page }) => {
  const view = await given(page, "fixtures/overlaid.tickwave");
  const grip = (name: string) => view.getByRole("button", { name: `Move ${name}`, exact: true });
  const take = async (row: string, what: string) => (await rowSheet(view, row)).getByRole("button", { name: what, exact: true }).click();
  const read = async () => {
    // Rows that move glide to their places.
    await settled(view);
    return [await rowNames(view), await view.locator(".kept-rows button.name").count()];
  };
  await thereAndBack(page, read, [
    ["row hidden", async () => {
      await take("V3", "Hide it");
      await expect(said(view)).toHaveText("Hidden: V3Undo");
    }],
    ["row moved", async () => {
      await grip("V5").focus();
      for (let k = 0; k < 3; k++) await page.keyboard.press("ArrowDown");
      await expect(said(view)).toHaveCount(0);
    }],
    ["rows joined", async () => {
      await take("I", "Put it in one row with V1");
      await expect(said(view)).toHaveText("I is in one row with V1Undo");
    }],
    ["row moved", async () => {
      await grip("P").hover();
      const plot = (await view.locator(".plot").boundingBox())!;
      const size = Number(await view.getByRole("separator", { name: "Height of EN", exact: true }).getAttribute("aria-valuenow"));
      const y = plot.y + (await rowMiddle(view, "EN")) - 0.4 * size;
      await page.mouse.down();
      await page.mouse.move(plot.x + 11, y, { steps: 12 });
      await page.mouse.up();
    }],
    ["row kept at the top", () => take("EN", "Keep it at the top")],
  ]);
});

test("undone past a Save that wrote how the recording opens, the file is unsaved again, and as Save has it once that is made again", async ({ page }) => {
  const view = await open(page);
  await addNote(view, "Before it");
  await of(view, (v) => v.setWindow(200_000, 700_000));
  await settled(view);
  const [download] = await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
  const kept = readFileSync(await download.path(), "utf8");
  expect(kept).toContain("[view]");
  await expect(page.locator("#save")).toBeHidden();
  await undo(page);
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await expect(page.locator("#save")).toBeVisible();
  await redo(page);
  await expect.poll(() => file(view)).toBe(kept);
  await expect(page.locator("#save")).toBeHidden();
});

test("Discard is a step like any other, and what it let go comes back with it", async ({ page }) => {
  const view = await open(page);
  await takeOut(view);
  await expect.poll(() => file(view)).not.toContain("The first");
  await addNote(view, "The second");
  const both = await file(view);
  page.once("dialog", (d) => void d.accept());
  await fromPageMenu(page, "stage", "Discard the changes");
  await expect.poll(() => file(view)).toBe(SIDECAR);
  expect((await offered(page))[0]).toBe("Undo: changes discarded");
  await undo(page);
  await expect.poll(() => file(view)).toBe(both);
  expect((await offered(page))[0]).toBe("Undo: note added");
});

test("in a field the keys take back what is typed there, and a note half written is no step", async ({ page }) => {
  const view = await open(page);
  await addNote(view, "The second");
  const added = await file(view);
  await noteButton(view).click();
  await label(view).pressSequentially("Ha");
  // The view is laid out again as the note gets its place.
  await spread(view);
  await view.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await label(view).pressSequentially("lf");
  // Chromium takes back a letter at a time.
  for (const _ of "Half") await undo(page);
  await expect(label(view)).toHaveValue("");
  expect(await file(view)).toBe(added);
  await expect(form(view)).toBeVisible();
  expect((await offered(page))[0]).toBe("Undo: note added");
  await expect(form(view)).toBeVisible();
  // Taken back beside it, the note goes on being written.
  await label(view).fill("The third");
  await view.locator(".plot").focus();
  await undo(page);
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await expect(label(view)).toHaveValue("The third");
  await put(view);
  expect(await file(view)).toContain("The third");
});

test("a capture's names, ticks, moves, trims and how it's stored each go back, with the fields that say them", async ({ page }) => {
  const view = await given(page, join(REPO, "testdata/import/demo-logic.vcd"));
  const [one, two] = ["libsigrok.D1", "libsigrok.D2"];
  const read = async () => ({
    fields: await page.locator(".take-row input, #save-as, #storing input, #storing textarea").evaluateAll((all) => (all as HTMLInputElement[]).map((f) => (f.type === "checkbox" ? f.checked : f.value))),
    shape: await of(view, (v) => v.shape),
    rows: await rowOrder(page),
  });
  const typed = (label: string, what: string) => async () => {
    if (/^(Move|Keep)/.test(label)) await openTimes(page, one);
    const field = page.getByLabel(label, { exact: true });
    await field.fill(what);
    await field.press("Enter");
  };
  await thereAndBack(page, read, [
    ["channel renamed", typed(`Name for ${one}`, "SCL")],
    ["channel left out", () => page.getByLabel(`Take ${two}`, { exact: true }).uncheck()],
    ["channel moved", typed(`Move ${one} by`, "2 us")],
    ["channel trimmed", async () => {
      await typed(`Keep ${one} from`, "3 us")();
      await expect(said(view)).toHaveText("Trimmed: SCLUndo");
    }],
    ["title changed", async () => {
      await about(page);
      await typed("Title", "A title")();
      await page.keyboard.press("Escape");
    }],
  ]);
});

test("a unit typed in a channel's sheet is a step, which the sheet still open follows", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#folder").setInputFiles(join(REPO, "testdata/saleae/swd50-cut"));
  const view = await shown(page);
  const sheet = page.locator("#channel");
  const units = async () => [
    await page.locator(".take-row input.unit").evaluateAll((all) => (all as HTMLInputElement[]).map((f) => f.value)),
    await sheet.getByLabel("Unit").inputValue(),
  ];
  const plot = () => view.locator(".plot").click({ position: { x: 900, y: 100 } });
  await openTimes(page, "analog_1");
  await sheet.getByLabel("Unit").fill("mA");
  await plot();
  await undo(page);
  await expect.poll(units).toEqual([["V", "V"], "V"]);
  await redo(page);
  await expect.poll(units).toEqual([["V", "mA"], "mA"]);
  // Another's, and the first again, are steps of their own.
  await openTimes(page, "analog_0");
  await sheet.getByLabel("Unit").fill("A");
  await openTimes(page, "analog_1");
  await sheet.getByLabel("Unit").fill("uA");
  await plot();
  for (const has of [["A", "mA"], ["V", "mA"], ["V", "V"]]) {
    expect((await offered(page))[0]).toBe("Undo: unit changed");
    await undo(page);
    await expect.poll(async () => (await units())[0]).toEqual(has);
  }
  expect((await offered(page))[0]).toBeNull();
});

test("a wire's own name is short again once a name that was in its way is taken back", async ({ page }) => {
  const wire = (name: string, code: string) => `$scope module bus $end $var wire 1 ${code} ${name} $end $upscope $end`;
  const dump = ["$timescale 1 ns $end", wire("scl", "!"), wire("sda", "#"), "$enddefinitions $end", "#0 0! 0#", "#10 1! 1#", "#20", ""].join("\n");
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles({ name: "bus.vcd", mimeType: "text/plain", buffer: Buffer.from(dump) });
  await shown(page);
  const own = () => page.locator(".take-row .own").allTextContents();
  expect(await own()).toEqual(["scl", "sda"]);
  await thereAndBack(page, own, [["channel renamed", async () => {
    await page.getByLabel("Name for bus.sda", { exact: true }).fill("scl");
    await page.keyboard.press("Enter");
  }]]);
  expect(await own()).toEqual(["bus.scl", "sda"]);
});

test("a trim typed and left with Tab says so and lets the focus go on, and a note taken out gives it to the Undo that stands there", async ({ page }) => {
  let view = await given(page, join(REPO, "testdata/import/demo-logic.vcd"));
  await openTimes(page, "libsigrok.D1");
  await page.getByLabel("Keep libsigrok.D1 from", { exact: true }).fill("3 us");
  await page.keyboard.press("Tab");
  await expect(said(view)).toHaveText("Trimmed: D1Undo");
  await expect(page.getByLabel("Keep libsigrok.D1 to", { exact: true })).toBeFocused();
  view = await open(page);
  await takeOut(view);
  await expect(said(view).getByRole("button", { name: "Undo" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect.poll(() => file(view)).toBe(SIDECAR);
  await expect(view.locator(".plot")).toBeFocused();
});

test("a merge's alignment and hold go back, one drag at a time", async ({ page }) => {
  await given(page, join(dir, "board.tickwave"));
  await page.locator("#add-files").setInputFiles(join(dir, "panel.tickwave"));
  await expect(page.locator(".take-head")).toHaveCount(2);
  const view = await shown(page);
  const read = async () => ({
    ...(await of(view, (v) => ({ aligns: v.aligns, clocks: v.clocks }))),
    heads: await page.locator(".take-head").evaluateAll((all) => all.map((h) => [...h.querySelectorAll("input")].map((f) => f.value).join() + h.textContent)),
  });
  await thereAndBack(page, read, [
    ["recording moved", async () => {
      const b = (await view.locator('.grip.head[aria-label*="panel.tickwave"]').boundingBox())!;
      await page.mouse.move(b.x + b.width * 0.5, b.y + b.height / 2);
      await page.mouse.down();
      await page.mouse.move(b.x + b.width * 0.4, b.y + b.height / 2, { steps: 8 });
      await page.mouse.up();
    }],
    ["recording held", () => page.getByRole("button", { name: /^Hold panel\.tickwave where it is/ }).click()],
    ["recording let go", () => page.getByRole("button", { name: /^Hold panel\.tickwave/ }).click()],
  ]);
});

test("a persistence view changed and one taken away go back one at a time, and one only opened is no step", async ({ page }) => {
  const view = await given(page, "fixtures/persistence.bundle.tickwave");
  await entry(view, "persistence").click();
  await expect(view.locator(".lays")).toBeVisible();
  await settled(view);
  const which = view.locator('[part~="persistence-which"]');
  await which.selectOption({ label: "SWDIO changes" });
  await settled(view);
  expect(await offered(page)).toEqual([null, null]);
  const read = async () => (await view.locator(".lays").isVisible()) && [
    await which.locator("option").allTextContents(),
    await view.locator('[part~="persistence-what"]').evaluate((s) => (s as HTMLSelectElement).selectedOptions[0].label),
  ];
  await thereAndBack(page, read, [
    ["persistence view changed", async () => {
      await view.locator('[part~="persistence-what"]').selectOption({ label: "SWCLK" });
      await settled(view);
    }],
    ["persistence view taken away", async () => {
      await view.getByRole("button", { name: "Take this view away" }).click();
      await expect(said(view)).toHaveText(/: taken awayUndo$/);
    }],
  ]);
});

test("names and decoders taken from another recording go back and come again together, a decoder hidden before still hidden", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#folder").setInputFiles(join(REPO, "testdata/saleae/identify-swd"));
  const view = await shown(page);
  const rowOf = (name: string) => view.locator('[part~="row-name"]').getByRole("button", { name, exact: true });
  const read = async () => [
    await page.locator(".take-row").evaluateAll((all) => all.map((r) => [r.querySelector<HTMLInputElement>("input.name")!.value, r.querySelector<HTMLInputElement>("input.take")!.checked])),
    await of(view, (v) => v.decoders.map((d) => d.id)),
    await page.locator("#setup-said").textContent(),
    await rowOf("Clock").count(),
  ];
  await thereAndBack(page, read, [
    ["decoder added", async () => {
      const form = await addFrom(view, "clock", /^Clock$/);
      await form.locator("select").first().selectOption({ index: 1 });
      await form.getByRole("button", { name: "Put it on", exact: true }).click();
      await expect(rowOf("Clock")).toBeVisible();
    }],
    ["row hidden", async () => {
      await rowOf("Clock").click({ button: "right" });
      await view.getByRole("menuitem", { name: "Hide it" }).click();
    }],
    ["names and decoders taken", async () => {
      await page.locator("#setup-files").setInputFiles("fixtures/decoding.bundle.tickwave");
      await expect(rowOf("SWD")).toBeVisible();
      await expect(page.locator(".take-row input.name").first()).toHaveValue("SWCLK");
    }],
  ]);
  expect(await offered(page)).toEqual(["Undo: names and decoders taken", null]);
});

test("the recording that Save makes of a capture begins anew", async ({ page }) => {
  await given(page, join(REPO, "testdata/import/demo-logic.vcd"));
  const name = page.getByLabel("Name for libsigrok.D1", { exact: true });
  await name.fill("SCL");
  await name.press("Enter");
  expect((await offered(page))[0]).toBe("Undo: channel renamed");
  await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), page.locator("#save").click()]);
  await expect(page.locator(".take-row")).toHaveCount(0);
  await expect.poll(() => offered(page)).toEqual([null, null]);
});

/** Whether leaving the page would ask, as a browser asks it. */
const asksToLeave = (page: Page) => page.evaluate(() => !dispatchEvent(new Event("beforeunload", { cancelable: true })));

test("a change on its way into the file is unsaved until it is in or refused, and so is what Undo takes back", async ({ page }) => {
  const { hold, release } = await holdable(page);
  const view = await open(page);
  // The file is read and saved as it is, so that nothing but what is on its way is unsaved.
  await addNote(view, "The second");
  await undo(page);
  await expect.poll(() => file(view)).toBe(SIDECAR);
  // The text is back before the step is over, which waits for the view to have read it.
  await expect.poll(() => asksToLeave(page)).toBe(false);

  await hold();
  await takeOut(view);
  expect(await file(view)).toBe(SIDECAR);
  expect(await asksToLeave(page)).toBe(true);
  await release();
  await expect.poll(() => file(view)).not.toContain("The first");
  await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
  await expect.poll(() => asksToLeave(page)).toBe(false);

  await hold();
  await undo(page);
  expect(await file(view)).not.toContain("The first");
  expect(await asksToLeave(page)).toBe(true);
  await release();
  await expect.poll(() => file(view)).toBe(SIDECAR);
});

test("a change that is refused is unsaved no more, and is no step", async ({ page }) => {
  const { hold, release } = await holdable(page);
  const view = await open(page);
  await openList(view, "notes");
  await rows(view).first().click();
  await details(view).getByRole("button", { name: "Change the note" }).click();
  await press(view, "more").click();
  await form(view).getByLabel("id, for a link to it").fill("not an id");
  await hold();
  await press(view, "add").click();
  expect(await asksToLeave(page)).toBe(true);
  await release();
  await expect(details(view).locator(".of-form [role=alert]")).toBeVisible();
  await press(view, "cancel").click();
  await expect(form(view)).toBeHidden();
  expect(await file(view)).toBe(SIDECAR);
  expect(await asksToLeave(page)).toBe(false);
  expect(await offered(page)).toEqual([null, null]);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 } });
  test("the way is under the recording's name, with no keys beside it", async ({ page }) => {
    const view = await open(page);
    await about(page);
    await inName(page, "Write a note").tap();
    await spread(view);
    await label(view).fill("The second");
    await put(view);
    await page.locator("#name").tap();
    await expect(inName(page, /^Undo/)).toHaveText("Undo: note added");
    await expect(inName(page, /^Redo/)).toHaveText("Redo");
    await inName(page, /^Undo/).tap();
    await expect.poll(() => file(view)).toBe(SIDECAR);
  });
});
