// Persistence views that a reader sets up on the Open page: the foot's entry, the sentence over the
// plot, the rows, the strip's window, the menus' entries, and the [[persistence]] tables that Save
// writes. The rules for each are testdata/view/persistence-setup.json's, which web/test runs through
// the page's module; how a table is folded and drawn is persistence.spec.ts's.

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { saveAlone } from "./corner.ts";
import { rowSheet } from "./menus.ts";
import { rowNames, traceMiddle, unfold } from "./rows.ts";
import { entry, openList, rows as listed } from "./shelf.ts";

const PAGE = "/dist/site/open.html";
/** SWCLK and SWDIO, which `DECODED` has a decoder read. */
const SWD = "fixtures/identify-swd.tickwave";
const DECODED = `format = "tickwave-annotations/1.3"
recording = "identify-swd.tickwave"
recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
`;
const REPO = resolve(import.meta.dirname, "../..");
const CLI = join(REPO, "target/release/tickwave");

let [dir, decoded] = ["", ""];
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "laying-"));
  decoded = join(dir, "identify-swd.annotations.toml");
  writeFileSync(decoded, DECODED);
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

type Window = { start: number; end: number };
type View = HTMLElement & {
  settled(): Promise<void>;
  setWindow(a: number, b: number): void;
  readonly window: Window;
  readonly persistence: string | null;
  selection: Window | null;
};

const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const shown = (view: Locator) => view.evaluate((v) => (v as View).window);
const foot = (view: Locator) => entry(view, "persistence");
const lays = (view: Locator) => view.locator(".lays");
const choice = (view: Locator, which: "which" | "edge" | "what") => view.locator(`[part~="persistence-${which}"]`);
const strip = (view: Locator) => view.locator('[part="strip"]');
const plot = (view: Locator) => view.locator('[part="plot"]');
const save = (page: Page) => page.locator("#save");
/** The sentence as it reads: "At every rise of SWCLK". */
const sentence = (view: Locator) =>
  lays(view).evaluate((e) =>
    [...e.children].flatMap((c) => ((c as HTMLElement).hidden || c instanceof HTMLButtonElement ? [] : [c instanceof HTMLSelectElement ? c.selectedOptions[0]?.textContent : c.textContent])).filter(Boolean).join(" "));
/** The rows of the view that shows, by their ×s: none for the last one. */
const crosses = (view: Locator) => view.getByRole("button", { name: /^Take the row of/ });
const cross = (view: Locator, name: string) => view.getByRole("button", { name: `Take the row of ${name} away`, exact: true });
const names = async (view: Locator) => /^.*?, /.exec((await plot(view).getAttribute("aria-label"))!)![0].slice(0, -2);
const count = async (view: Locator) => Number(((await foot(view).locator("b").first().textContent()) ?? "").replaceAll(",", ""));

/** The rises or falls that the command line lists of a channel, in all or from `start` to `end`. */
function edges(file: string, channel: string, within?: Window): number {
  const args = within ? ["--window", `${within.start}..${within.end}`] : [];
  const said = execFileSync(CLI, ["edges", join(REPO, "web", file), channel, "--limit", "1", ...args], { encoding: "utf8" });
  return Number(/([\d,]+) (?:rise|fall)s?\b/.exec(said)![1].replaceAll(",", ""));
}

async function open(page: Page, file = SWD, sidecar = file === SWD ? decoded : null): Promise<Locator> {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(sidecar === null ? file : [file, sidecar]);
  const view = viewOf(page);
  await settled(view);
  return view;
}

/** Opened, with the view on its clock shown. */
async function laid(page: Page, file = SWD): Promise<Locator> {
  const view = await open(page, file);
  await foot(view).click();
  await expect(lays(view)).toBeVisible();
  await settled(view);
  return view;
}

/** What the plot of the view that shows draws, a hash of its pixels. */
const picture = (view: Locator) =>
  view.locator(".persistence > canvas").evaluate((c) => {
    const { width, height } = c as HTMLCanvasElement;
    const { data } = (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, width, height);
    return [width, height, data.reduce((h, v) => (Math.imul(h, 31) + v) | 0, 0)];
  });

/** The file that `act` downloads, as text. */
async function sent(page: Page, act: () => Promise<unknown>): Promise<string> {
  const [d] = await Promise.all([page.waitForEvent("download"), act()]);
  return readFileSync(await d.path(), "utf8");
}

const tablesIn = (toml: string) => toml.split(/\n(?=\[)/).filter((t) => t.startsWith("[[persistence]]")).map((t) => t.trim());

async function drag(page: Page, from: [number, number], to: [number, number], keys: string[] = []): Promise<void> {
  await page.mouse.move(...from);
  for (const k of keys) await page.keyboard.down(k);
  await page.mouse.down();
  await page.mouse.move(...to, { steps: 6 });
  await page.mouse.up();
  for (const k of keys) await page.keyboard.up(k);
}

/** `x` of the width and `y` px down `what`, in the viewport. */
async function at(what: Locator, x: number, y: number): Promise<[number, number]> {
  const box = (await what.boundingBox())!;
  return [box.x + Math.min(x * box.width, box.width - 1), box.y + y];
}

/** What the foot says of the view that shows, each time it says something else. */
const footSays = (view: Locator) =>
  view.evaluateHandle((v) => {
    const said: string[] = [];
    const look = () => {
      const s = v.shadowRoot!.querySelector('[part~="foot-button"][aria-pressed="true"]')?.textContent ?? "";
      if (s !== said.at(-1)) said.push(s);
    };
    new MutationObserver(look).observe(v.shadowRoot!, { subtree: true, childList: true, characterData: true, attributes: true });
    return said;
  });

test("the foot's first press opens on the clock a decoder names, its wires the rows, and the next goes back to the timeline as it was", async ({ page }) => {
  const view = await open(page);
  await expect(foot(view)).toHaveText("persistence");
  await expect(foot(view)).toHaveAttribute("aria-pressed", "false");
  await view.evaluate((v) => (v as View).setWindow(377_000_000, 378_000_000));
  await settled(view);
  const [was, rows, says] = [await shown(view), await rowNames(view), await footSays(view)];
  await foot(view).click();
  await expect(foot(view)).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => sentence(view)).toBe("At every rise of SWCLK");
  await settled(view);
  // Its name comes with its count.
  expect((await says.jsonValue()).filter((s) => /^0/.test(s))).toEqual([]);
  expect(await count(view)).toBe(edges(SWD, "SWCLK:rise"));
  await expect(foot(view)).toHaveText(/SWCLK rises$/);
  expect(await names(view)).toBe("Persistence view of every rise of SWCLK");
  await expect(crosses(view)).toHaveCount(2);
  await foot(view).click();
  await expect(lays(view)).toBeHidden();
  expect([await shown(view), await rowNames(view)]).toEqual([was, rows]);
  // It is still there, counted, though opening it is nothing to save.
  await expect(foot(view)).toHaveText(/SWCLK rises$/);
  await expect(save(page)).toBeHidden();
  // Escape goes back too, from the foot as from the plot.
  await foot(view).click();
  await expect(lays(view)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(lays(view)).toBeHidden();
});

test("in a low view the foot's entry stays under the pointer that pressed it, and the timeline has its height back however many rows a view had", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 640 });
  let view = await open(page, SWD, null);
  await page.mouse.move(...(await at(foot(view), 0.5, 6)));
  await page.mouse.down();
  await page.mouse.up();
  await expect(lays(view)).toBeVisible();
  await settled(view);
  expect(await foot(view).evaluate((e) => e.matches(":hover"))).toBe(true);

  view = await open(page, "fixtures/identify-jtag.tickwave", null);
  const heights = async () => [(await plot(view).boundingBox())!.height, (await foot(view).boundingBox())!.y];
  const was = await heights();
  await foot(view).click();
  await expect(lays(view)).toBeVisible();
  await settled(view);
  // The sentence's line keeps its height, however many rows share the plot's.
  const line = await lays(view).evaluate((e) => (e as HTMLElement).offsetHeight);
  for (const n of [2, 3]) {
    await view.locator('[part~="lay-row"]').click();
    await page.locator(".lay-dialog .channels button").first().click();
    await expect(crosses(view)).toHaveCount(n);
  }
  await settled(view);
  expect(await lays(view).evaluate((e) => (e as HTMLElement).offsetHeight)).toBe(line);
  await foot(view).click();
  await expect(lays(view)).toBeHidden();
  await settled(view);
  expect(await heights()).toEqual(was);
});

test("a recording with no digital channel, nothing decoded and no note of a kind has nothing at the foot for them", async ({ page }) => {
  const samples = Buffer.from(Float32Array.from({ length: 1000 }, (_, i) => (i % 7) * 0.25).buffer);
  const csv = join(dir, "analog.csv");
  writeFileSync(csv, `Time [s],V\n${[...new Float32Array(samples.buffer, samples.byteOffset, 1000)].map((v, i) => `${(i * 1e-6).toFixed(6)},${v}`).join("\n")}\n`);
  const file = join(dir, "analog.tickwave");
  execFileSync(CLI, ["convert", "csv", csv, "-o", file], { stdio: "pipe" });
  const view = await open(page, file);
  await expect(entry(view, "notes")).toBeVisible();
  await expect(foot(view)).toHaveCount(0);
});

test("the sentence's lists change what the view is taken at: falls keep its rows and window, another wire or a kind takes both anew", async ({ page }) => {
  const view = await laid(page);
  await expect(choice(view, "edge").locator("option")).toHaveText(["every rise", "every fall", "every change"]);
  // They look like something to press with no pointer near them.
  expect(await choice(view, "edge").evaluate((s) => parseFloat(getComputedStyle(s).borderTopWidth))).toBeGreaterThan(0);
  await choice(view, "edge").selectOption("fall");
  await settled(view);
  expect(await sentence(view)).toBe("At every fall of SWCLK");
  await expect(foot(view)).toHaveText(/SWCLK falls$/);
  await expect(crosses(view)).toHaveCount(2);
  expect(await count(view)).toBe(edges(SWD, "SWCLK:fall"));
  await choice(view, "what").selectOption({ label: "every SWD transfer" });
  await settled(view);
  await expect(choice(view, "edge")).toBeHidden();
  expect(await sentence(view)).toBe("At every SWD transfer");
  await expect(foot(view)).toHaveText(/SWD transfers$/);
  expect(await count(view)).toBeGreaterThan(50);
  await choice(view, "what").selectOption({ label: "SWDIO" });
  await settled(view);
  expect(await sentence(view)).toBe("At every rise of SWDIO");
});

test("the notes of a kind are laid over each other as a decoder's items are, where there are two of them", async ({ page }) => {
  const note = (id: string, kind: string, start: string, end: string) => `\n[[annotation]]\nid = "${id}"\nkind = "${kind}"\nstart = "${start}"\nend = "${end}"\nchannels = ["SWDIO"]\n`;
  const sidecar = join(dir, "noted.annotations.toml");
  writeFileSync(sidecar, DECODED + note("r1", "reset", "376.8ms", "376.81ms") + note("r2", "reset", "377.1ms", "377.11ms") + note("one", "start", "376.7ms", "376.71ms"));
  const view = await open(page, SWD, sidecar);
  await foot(view).click();
  await expect(choice(view, "what").locator("option")).toContainText(["SWCLK", "SWDIO"]);
  const said = await choice(view, "what").locator("option").allTextContents();
  expect(said.filter((s) => s.endsWith("note"))).toEqual(["every “reset” note"]);
  await choice(view, "what").selectOption({ label: "every “reset” note" });
  await settled(view);
  expect(await sentence(view)).toBe("At every “reset” note");
  await expect(foot(view)).toHaveText(/^2/);
  // Its row is the channel the notes are on.
  await expect(crosses(view)).toHaveCount(0);
  const [table] = tablesIn(await sent(page, () => saveAlone(page)));
  expect(table).toContain('anchor = "#reset"');
  expect(table).toContain('traces = [{ channel = "SWDIO" }]');
});

test("rows come from + Row and go by their ×, never the last one, and what is changed is saved as a table that opens as the same view, here and drawn by tickwave render", async ({ page }) => {
  const view = await laid(page);
  await cross(view, "SWDIO").click({ force: true });
  await expect(crosses(view)).toHaveCount(0);
  await view.locator('[part~="lay-row"]').click();
  const sheet = view.locator('[part="lay-dialog"]');
  await expect(sheet.locator(".channels button")).toHaveText(["SWDIO"]);
  // A small picture of how it looks laid over itself.
  await expect.poll(() => sheet.locator("canvas").evaluate((c) => {
    const { data } = (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, (c as HTMLCanvasElement).width, (c as HTMLCanvasElement).height);
    return data.some((v, i) => i % 4 === 3 && v > 0);
  })).toBe(true);
  await sheet.getByRole("button", { name: "SWDIO" }).click();
  await expect(cross(view, "SWDIO")).toHaveCount(1);
  await cross(view, "SWDIO").click({ force: true });
  await choice(view, "edge").selectOption("fall");
  const box = strip(view);
  await drag(page, await at(box, 1, 20), await at(box, 0.73, 20));
  await settled(view);
  await expect(save(page)).toBeVisible();
  await expect(page.locator("#name")).toHaveClass(/unsaved/);
  const n = await count(view);
  const text = await sent(page, () => saveAlone(page));
  await expect(save(page)).toBeHidden();
  const [table] = tablesIn(text);
  expect(table).toMatch(/^\[\[persistence\]\]\nid = "SWCLK-rises"\nanchor = "SWCLK:fall"\naround = "-[\d.]+[µnm]?s\.\.[\d.]+[µnm]?s"\nspan = "[^"]+"\ntraces = \[\{ channel = "SWCLK" \}\]$/);
  const [start, end] = /span = "([^"]+)"/.exec(table)![1].split("..").map((t) => Math.round(parseFloat(t) * (t.endsWith("ms") ? 1e6 : 1)));
  expect(n).toBe(edges(SWD, "SWCLK:fall", { start, end }));
  expect(n).toBeLessThan(edges(SWD, "SWCLK:fall"));

  // Opened again, the same.
  const sidecar = join(dir, "saved.annotations.toml");
  writeFileSync(sidecar, text);
  const drawn = await picture(view);
  const again = await open(page, SWD, sidecar);
  await foot(again).click();
  await settled(again);
  expect([await sentence(again), await count(again)]).toEqual(["At every fall of SWCLK", n]);
  await expect(crosses(again)).toHaveCount(0);
  expect(await picture(again)).toEqual(drawn);
  const said = execFileSync(CLI, ["render", SWD, "--sidecar", sidecar, "--persistence", "SWCLK-rises", "-o", join(dir, "laid.svg")], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  expect(said + readFileSync(join(dir, "laid.svg"), "utf8")).toContain(n.toLocaleString("en-US"));
});

const ANALOG = `${PAGE}?src=../../fixtures/persistence-analog.bundle.tickwave&persistence=rails`;

test("each trace of a row that several share goes by its own ×", async ({ page }) => {
  await page.goto(ANALOG);
  const view = viewOf(page);
  for (const [name, left] of [["V3", ["V5", "EN", "V1"]], ["V5", ["EN", "V1"]]] as const) {
    await cross(view, name).click();
    await expect.poll(() => crosses(view).evaluateAll((a) => a.map((b) => b.getAttribute("title")))).toEqual(left.map((n) => `Take the row of ${n} away`));
  }
});

test("a trace taken out of a row that others share is gone from it at once, before the rest is folded anew", async ({ page }) => {
  await page.addInitScript(() => {
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string }, ...rest: unknown[]) {
      if (m.op === "persist" && "deaf" in window) return;
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as Worker["postMessage"];
  });
  await page.goto(ANALOG);
  const view = viewOf(page);
  await expect(crosses(view)).toHaveCount(4);
  await settled(view);
  // The lines across the last third of the plot, where nothing steps, a dashed trace's too: the rows of
  // pixels that have ink in a third of it.
  const lines = () =>
    view.locator(".persistence > canvas").evaluate((c) => {
      const { width, height } = c as HTMLCanvasElement;
      const { data } = (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, width, height);
      const inked = Array.from({ length: height }, (_, y) => {
        let n = 0;
        for (let x = Math.ceil((2 * width) / 3); x < width; x++) if (data[4 * (y * width + x) + 3] > 40) n++;
        return n > width / 9;
      });
      return inked.filter((on, y) => on && !inked[y - 1]).length;
    });
  const all = await lines();
  await page.evaluate(() => void Object.assign(window, { deaf: true }));
  await cross(view, "V3").click();
  await expect(crosses(view)).toHaveCount(3);
  await expect.poll(lines).toBe(all - 1);
});

test("a saved view is folded once as it opens, though what sets it up comes in after it shows", async ({ page }) => {
  const sidecar = join(dir, "once.annotations.toml");
  writeFileSync(sidecar, `${DECODED.split("[[")[0]}[[persistence]]
id = "SWCLK-falls"
anchor = "SWCLK:fall"
around = "-400ns..1600ns"
span = "0ns..400ms"
traces = [{ channel = "SWCLK" }, { channel = "SWDIO" }]
`);
  await page.addInitScript(() => {
    const folds: unknown[] = [];
    Object.assign(window, { folds });
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string }, ...rest: unknown[]) {
      if (m.op === "persist") folds.push(m);
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as Worker["postMessage"];
  });
  const view = await open(page, SWD, sidecar);
  await foot(view).click();
  // The dropdowns of its sentence are what sets it up.
  await expect(choice(view, "edge")).toHaveValue("fall");
  await expect(crosses(view)).toHaveCount(2);
  await settled(view);
  expect(await page.evaluate(() => (window as unknown as { folds: unknown[] }).folds.length)).toBe(1);
});

test("the strip moves the part of the recording that a view looks at, and its figures count that part; a view opened with A and B set looks from one to the other", async ({ page }) => {
  let view = await laid(page);
  const [whole, box] = [await count(view), strip(view)];
  await expect(box).toHaveAccessibleName("The part of the recording looked at");
  await drag(page, await at(box, 0, 20), await at(box, 0.735, 20));
  await settled(view);
  const part = await count(view);
  expect(part).toBeGreaterThan(0);
  expect(part).toBeLessThan(whole);
  await expect(save(page)).toBeVisible();
  // By its middle, as wide as it was, to where the clock stands still.
  await drag(page, await at(box, 0.9, 20), await at(box, 0.6, 20));
  await settled(view);
  await expect.poll(() => count(view)).toBe(0);
  // Out from there to all of it.
  await box.focus();
  for (let k = 0; k < 6; k++) await page.keyboard.press("-");
  await expect.poll(() => count(view)).toBe(whole);

  view = await open(page);
  const within = { start: 376_700_000, end: 377_200_000 };
  await view.evaluate((v, within) => void ((v as View).selection = within), within);
  await foot(view).click();
  await expect.poll(() => count(view)).toBe(edges(SWD, "SWCLK:rise", within));
  // The timeline has its own A and B again after it.
  await plot(view).press("Escape");
  expect(await view.evaluate((v) => (v as View).selection)).toEqual(within);
});

/** Where `tick` is in the row `name`, in the viewport. */
async function tickAt(view: Locator, tick: number, name: string): Promise<[number, number]> {
  const y = await traceMiddle(view, name);
  const [x, top] = await view.evaluate((v, tick) => {
    const { left, width } = v.shadowRoot!.querySelector('[part="strip"]')!.getBoundingClientRect();
    const { start, end } = (v as View).window;
    return [left + ((tick - start) / (end - start)) * width, v.shadowRoot!.querySelector('[part="plot"]')!.getBoundingClientRect().top];
  }, tick);
  return [x, top + y];
}

const offer = (view: Locator) => view.locator('[part~="context-menu"]').getByRole("menuitem", { name: /over the others$/ });

test("a right click lays every rise or fall over the others, by the edge nearest it, or every one of the item it is on; one there already is gone to", async ({ page }) => {
  const view = await open(page);
  await unfold(view, "SWD");
  // The clock's first pulse: a fall, and a rise 500 ns on.
  const [fall, rise] = execFileSync(CLI, ["edges", join(REPO, "web", SWD), "SWCLK", "--limit", "2"], { encoding: "utf8" }).split("\n").filter((l) => /^\d/.test(l)).map((l) => Number(l.split(/\s+/)[0]));
  await view.evaluate((v, [a, b]) => (v as View).setWindow(a - (b - a), b + (b - a)), [fall, rise]);
  await settled(view);
  await page.mouse.click(...(await tickAt(view, fall + (rise - fall) * 0.2, "SWCLK")), { button: "right" });
  await expect(offer(view)).toHaveText("Lay every fall of SWCLK\nover the others");
  await page.keyboard.press("Escape");
  await page.mouse.click(...(await tickAt(view, rise - (rise - fall) * 0.2, "SWCLK")), { button: "right" });
  await expect(offer(view)).toHaveText("Lay every rise of SWCLK\nover the others");
  // With a small picture of it.
  await expect.poll(() => offer(view).locator("canvas").evaluate((c) => (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, (c as HTMLCanvasElement).width, (c as HTMLCanvasElement).height).data.some((v) => v > 0))).toBe(true);
  await offer(view).click();
  await expect.poll(() => sentence(view)).toBe("At every rise of SWCLK");
  await plot(view).press("Escape");
  await expect(lays(view)).toBeHidden();
  await page.mouse.click(...(await tickAt(view, rise - (rise - fall) * 0.2, "SWCLK")), { button: "right" });
  await offer(view).click();
  await expect.poll(() => sentence(view)).toBe("At every rise of SWCLK");
  await expect(choice(view, "which")).toBeHidden();
  await plot(view).press("Escape");
  await openList(view, "swd");
  await listed(view).first().click({ button: "right" });
  await expect(offer(view)).toHaveText(/^Lay every SWD [a-z-]+\nover the others$/);
  await offer(view).click();
  await expect.poll(() => sentence(view)).toMatch(/^SWD [a-z-]+s At every SWD [a-z-]+$/);
  await expect(choice(view, "which").locator("option")).toHaveCount(2);
  await choice(view, "which").selectOption({ label: "SWCLK rises" });
  await expect.poll(() => sentence(view)).toBe("SWCLK rises At every rise of SWCLK");
});

test("a right click on an analog row, which has no edges, offers no view of them and looks for none", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`${PAGE}?src=../../fixtures/energy.tickwave`);
  const view = viewOf(page);
  await settled(view);
  const box = (await plot(view).boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.6, box.y + (await traceMiddle(view, "V")), { button: "right" });
  await expect(view.locator('[part~="context-menu"]').getByRole("menuitem").first()).toBeVisible();
  await expect(offer(view)).toHaveCount(0);
  await settled(view);
  expect(errors).toEqual([]);
});

test("a finger has the same from a channel's own menu", async ({ page }) => {
  const view = await open(page);
  await unfold(view, "SWD");
  await (await rowSheet(view, "SWDIO")).getByRole("button", { name: /^Lay every rise of SWDIO/ }).click();
  await expect.poll(() => sentence(view)).toBe("At every rise of SWDIO");
});

test("the page's link names a view that the file has, and none that it hasn't", async ({ page }) => {
  await page.goto(`${PAGE}?src=${encodeURIComponent("/fixtures/persistence.bundle.tickwave")}`);
  const view = viewOf(page);
  await settled(view);
  const named = () => new URL(page.url()).searchParams.get("persistence");
  await foot(view).click();
  await expect.poll(named).toBe("clock");
  await choice(view, "what").selectOption({ label: "SWDIO" });
  await expect.poll(() => sentence(view)).toContain("At every rise of SWDIO");
  // It keeps its name, which the file has: what it says there is still to be saved.
  expect(named()).toBe("clock");
  await plot(view).press("Escape");
  await expect.poll(named).toBeNull();
  await unfold(view, "SWD");
  await (await rowSheet(view, "SWCLK")).getByRole("button", { name: /^Lay every rise of SWCLK/ }).click();
  await expect(lays(view)).toBeVisible();
  await settled(view);
  await expect.poll(async () => [named(), await view.evaluate((v) => (v as View).persistence)]).toEqual([null, expect.any(String)]);
});

test("the bin takes a view away, which Undo brings back whole, and discarding brings back what the file has", async ({ page }) => {
  const view = await laid(page, "fixtures/persistence.bundle.tickwave");
  // The file's own first.
  await expect(choice(view, "which").locator("option")).toHaveText(["Both lines about each SWCLK rise", "SWDIO changes", "SWD transfers"]);
  await expect(save(page)).toBeHidden();
  await strip(view).focus();
  for (let k = 0; k < 3; k++) await page.keyboard.press("+");
  await settled(view);
  await expect(save(page)).toBeVisible();
  const was = [await sentence(view), await count(view), await crosses(view).count()];
  await lays(view).getByRole("button", { name: "Take this view away" }).click();
  await expect(lays(view)).toBeHidden();
  await view.getByRole("button", { name: "Undo" }).click();
  await settled(view);
  expect([await sentence(view), await count(view), await crosses(view).count()]).toEqual(was);
  page.once("dialog", (d) => void d.accept());
  await page.locator('[part~="stage-menu-button"]').click();
  await page.getByRole("menuitem", { name: "Discard the changes" }).click();
  await expect(save(page)).toBeHidden();
  await expect(page.locator("#name")).not.toHaveClass(/unsaved/);
  await expect.poll(() => count(view)).toBeGreaterThan(was[1] as number);
});

test("views changed, set up and taken away, with the timeline back, stay so as a recording is added and taken out again", async ({ page }) => {
  const zoomed = async (view: Locator) => {
    await strip(view).focus();
    for (let k = 0; k < 3; k++) await page.keyboard.press("+");
    await settled(view);
  };
  const saved = async (between: () => Promise<void>) => {
    const view = await laid(page, "fixtures/persistence.bundle.tickwave");
    await zoomed(view);
    await choice(view, "which").selectOption({ label: "SWDIO changes" });
    await settled(view);
    await view.getByRole("button", { name: "Take this view away" }).click();
    const box = (await plot(view).boundingBox())!;
    await page.mouse.click(box.x + box.width * 0.6, box.y + (await traceMiddle(view, "SWDIO")), { button: "right" });
    await offer(view).click();
    await settled(view);
    await zoomed(view);
    await foot(view).click();
    await settled(view);
    await between();
    await expect(save(page)).toBeVisible();
    return tablesIn(await sent(page, () => saveAlone(page)));
  };
  const kept = await saved(async () => {});
  expect(kept).toHaveLength(3);
  const again = await saved(async () => {
    await page.locator("#add-files").setInputFiles("fixtures/energy.tickwave");
    await expect(page.locator(".take-head")).toHaveCount(2);
    // What sets views up has those of the file before the page has read what is to go on over them.
    let come = () => {};
    const held = new Promise<void>((resolve) => (come = resolve));
    await page.route("**/tickwave-convert-worker.js", async (route) => {
      await held;
      await route.continue();
    });
    await page.getByRole("button", { name: "Remove energy.tickwave" }).click();
    await expect(page.locator(".take-head")).toHaveCount(0);
    await settled(viewOf(page));
    await foot(viewOf(page)).hover();
    await page.waitForTimeout(300);
    come();
  });
  expect(again).toEqual(kept);
});

test("what sets views up is fetched once the pointer is at the foot's entry, and a press that comes before it waits, the entry pressed", async ({ page }) => {
  let go = () => {};
  const held = new Promise<void>((r) => (go = r));
  const asked: string[] = [];
  const view = await open(page);
  await page.route("**/tickwave-convert.wasm", async (route) => {
    asked.push(route.request().url());
    await held;
    await route.continue();
  });
  await page.mouse.move(700, 400);
  await expect(foot(view)).toHaveText("persistence");
  expect(asked).toHaveLength(0);
  await foot(view).hover();
  await expect.poll(() => asked.length).toBe(1);
  await foot(view).click();
  await expect(foot(view)).toHaveAttribute("aria-pressed", "true");
  await expect(lays(view)).toBeHidden();
  // Pressed again it gives up.
  await foot(view).click();
  await expect(foot(view)).toHaveAttribute("aria-pressed", "false");
  await foot(view).click();
  go();
  await expect.poll(() => sentence(view)).toBe("At every rise of SWCLK");
  expect(asked).toHaveLength(1);
});

test("while the edges that a first view's window is found by are slow to come, its plot says that the recording is being read", async ({ page }) => {
  let go = () => {};
  const held = new Promise<void>((r) => (go = r));
  await page.goto(`${PAGE}?src=${encodeURIComponent("/fixtures/swd-long.tickwave")}`);
  const view = viewOf(page);
  await settled(view);
  await page.route("**/fixtures/swd-long.tickwave", async (r) => {
    await held;
    await r.continue();
  });
  await foot(view).click();
  const none = view.locator(".persistence .none");
  await expect(none).toHaveText("reading the recording");
  go();
  await expect(view.locator(".key .counted").first()).toBeVisible();
  await expect(none).toBeHidden();
});

test("a view of a decoded kind fills as the decoding goes on, and the picture it had stays while the strip is dragged", async ({ page }, info) => {
  // It has no decode record, and more transfers than one piece of the decode takes under the least
  // memory.
  const longer = "fixtures/swd-longer.record.tickwave";
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", longer], { encoding: "utf8" }))![0];
  const [toml, file] = [info.outputPath("longer.toml"), info.outputPath("longer.tickwave")];
  writeFileSync(toml, DECODED.replace("identify-swd", "swd-longer.record").replace(/blake3:\w+/, id)
    + '\n[[persistence]]\nid = "transfers"\nanchor = "swd/transfer"\naround = "-1us..12us"\ntraces = [{ channel = "SWDIO" }]\n');
  execFileSync(CLI, ["bundle", longer, "--sidecar", toml, "-o", file], { stdio: "ignore" });
  await page.addInitScript(() => localStorage.setItem("tickwave-settings", '{"memory":40}'));
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(file);
  const view = viewOf(page);
  await expect(foot(view)).toBeVisible();
  const says = await footSays(view);
  await foot(view).click();
  await expect(foot(view)).toHaveText("32,003SWD transfers", { timeout: 20_000 });
  const counts = (await says.jsonValue()).filter((s) => s.endsWith("SWD transfers")).map((s) => Number(s.replace(/\D/g, "")));
  expect(counts.filter((n) => n > 0 && n < 32_003).length, String(counts)).toBeGreaterThan(0);
  expect(counts).toEqual(counts.toSorted((a, b) => a - b));
  await settled(view);
  expect(await sentence(view)).toBe("At every SWD transfer");

  // Each frame of a drag has a picture, if of few transfers as they are first counted: more than the
  // lines it stands on, which are a three hundredth of the ink of all of them.
  const inked = page.evaluate(() => new Promise<number[]>((done) => {
    const canvas = document.querySelector("#stage tickwave-view")!.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence > canvas")!;
    const each: number[] = [];
    const look = () => {
      const { data } = canvas.getContext("2d")!.getImageData(Math.round(canvas.width / 2), 0, 80, Math.round(canvas.height * 0.8));
      each.push(data.reduce((n, v, i) => n + (i % 4 === 3 && v > 0 ? 1 : 0), 0));
      if (each.length < 60) requestAnimationFrame(look);
      else done(each);
    };
    look();
  }));
  await drag(page, await at(strip(view), 0, 20), await at(strip(view), 0.5, 20));
  await drag(page, await at(strip(view), 0.75, 20), await at(strip(view), 0.6, 20));
  const each = await inked;
  expect(Math.min(...each), String(each)).toBeGreaterThan(each[0] / 150);
});

test("a decoder set otherwise takes the count at the foot of what it decoded before with it, and the marks on the strip", async ({ page }) => {
  const toml = join(dir, "uart.annotations.toml");
  const recipe = (baud: number) => `[[decode]]\nid = "tx"\ndecoder = "uart"\nversion = 1\ninputs = { line = "TX" }\nsettings = { baud = ${baud} }\n`;
  const file = "fixtures/uart.tickwave";
  writeFileSync(toml, `format = "tickwave-annotations/1.1"\nrecording_id = "blake3:3c5eabd275573da6dcbef563a0bca6b27646466225b3f4127ee1a70193ae4c6c"\n\n${recipe(230_400)}`);
  /** What of the strip's top has a mark, as its pixels say. */
  const marks = () => strip(view).locator("canvas").first().evaluate((c) => {
    const { width } = c as HTMLCanvasElement;
    const { data } = (c as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, width, 6);
    return data.reduce((h, v) => (Math.imul(h, 31) + v) | 0, 0);
  });
  const set = async (baud: number) => {
    await view.evaluate((v, r) => Object.assign(v, { recipe: r }), recipe(baud));
    await expect.poll(() => view.evaluate((v) => (v as unknown as { recipe: string }).recipe)).toContain(`baud = ${baud}`);
    await settled(view);
  };
  const view = await open(page, file, toml);
  await foot(view).click();
  await choice(view, "what").selectOption({ label: "every UART byte" });
  await settled(view);
  await expect(foot(view)).toHaveText(/^\d+UART bytes$/);
  const [slow, all] = [await count(view), await marks()];
  await foot(view).click();
  await settled(view);
  await expect(foot(view)).toHaveText(`${slow}UART bytes`);
  await set(460_800);
  await expect(foot(view)).toHaveText("UART bytes");
  await foot(view).click();
  await settled(view);
  const fast = await count(view);
  expect(fast).not.toBe(slow);
  const [some, kept] = [await marks(), await foot(view).textContent()];
  expect(some).not.toBe(all);
  // Set as it was while the view shows, it is as it was.
  await set(230_400);
  await expect.poll(() => count(view)).toBe(slow);
  await expect.poll(marks).toBe(all);
  await set(460_800);
  await expect(foot(view)).toHaveText(kept!);
  await expect.poll(marks).toBe(some);
});

test("a view in a page's text has its label or its sentence and the key, with nothing to change it by", async ({ page }) => {
  const table = '\n[[persistence]]\nid = "one"\nanchor = "SWCLK:rise"\naround = "-1us..2us"\ntraces = [{ channel = "SWCLK" }, { channel = "SWDIO" }]\n';
  // One that a page gives its other tools, the strip among them, hasn't got these either.
  for (const [label, says, more] of [["", "Every rise of SWCLK", ""], ['label = "The clock"\n', "The clock", ""], ["", "Every rise of SWCLK", "&editor"]]) {
    await page.route("**/one.annotations.toml", (route) => route.fulfill({ body: DECODED + table + label }));
    await page.goto(`/e2e/pages/view.html?open&src=fixtures/identify-swd.tickwave&annotations=one.annotations.toml&persistence=one${more}`);
    const view = page.locator("#v");
    await expect(view.locator(".folds .key")).toBeVisible();
    await settled(view);
    await expect(view.locator(".folds .which")).toHaveText(says);
    await expect(view.locator(".lays, .lay-row, .cross, .folds select, .folds button").filter({ visible: true })).toHaveCount(0);
    expect(await view.locator("[part~=strip]").count() > 0).toBe(more !== "");
    await page.unroute("**/one.annotations.toml");
  }
});

test("a capture's views are on the recording Save writes, by the names it gives the wires, and Save says which it leaves out", async ({ page }) => {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(["digital_3_0.bin", "digital_3_1.bin", "digital_3_2.bin"].map((f) => join(REPO, "testdata/saleae/identify-swd", f)));
  const view = viewOf(page);
  await expect(save(page)).toBeVisible({ timeout: 30_000 });
  await settled(view);
  await page.getByRole("textbox", { name: "Name for digital_3_0" }).fill("SWCLK");
  for (const wire of ["digital_3_0", "digital_3_1"]) {
    const row = (await page.locator(`.take-row[data-source="${wire}"]`).boundingBox())!;
    await page.mouse.click(row.x + row.width + 200, row.y + row.height / 2, { button: "right" });
    await offer(view).click();
    // One only looked at isn't kept.
    await choice(view, "edge").selectOption("either");
    await settled(view);
    await plot(view).press("Escape");
  }
  await expect(foot(view)).toHaveText(/digital_3_1 changes$/);
  await page.getByLabel("Take digital_3_1", { exact: true }).uncheck();
  const [d] = await Promise.all([page.waitForEvent("download", { timeout: 30_000 }), save(page).click()]);
  await expect(page.locator("#found")).toContainText("It keeps your persistence views. Left out: 1 persistence view of what isn't kept.");
  const file = join(dir, "kept.tickwave");
  await d.saveAs(file);
  const [bundled] = JSON.parse(execFileSync(process.execPath, ["scripts/bundled.ts", file], { encoding: "utf8" })) as string[];
  const tables = tablesIn(execFileSync(process.execPath, ["scripts/bundled.ts", file, bundled], { encoding: "utf8" }));
  expect(tables).toHaveLength(1);
  expect(tables[0]).toContain('anchor = "SWCLK:edge"');
  await expect(foot(view)).toHaveText(/SWCLK changes$/);
});

/** A capture of three channels with SWD on two of them: `trims` sets what's kept of the third, and a
 * view is refused then, which `why` says. */
async function trimmable(page: Page) {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(["digital_3_0.bin", "digital_3_1.bin", "digital_3_2.bin"].map((f) => join(REPO, "testdata/saleae/identify-swd", f)));
  const view = viewOf(page);
  await expect(save(page)).toBeVisible({ timeout: 30_000 });
  const inputs = "{ SWCLK = \"digital_3_0\", SWDIO = \"digital_3_1\" }";
  await view.evaluate((v, inputs) => void ((v as View & { recipe: string }).recipe = `[[decode]]\nid = "swd"\ndecoder = "swd"\nversion = 1\ninputs = ${inputs}\n`), inputs);
  await expect(entry(view, "swd")).toBeVisible({ timeout: 20_000 });
  await settled(view);
  const trims = (keep: { from: number; to: number } | null) => view.evaluate((v, keep) => void ((v as View & { shape: object }).shape = { digital_3_2: { offset: 0, keep } }), keep);
  return { view, trims, why: view.locator(".notice").filter({ hasText: "it folds the capture as converted" }) };
}

test("a view refused once it's taken at something else says no count of what it was taken at before", async ({ page }) => {
  const { view, trims, why } = await trimmable(page);
  await foot(view).click();
  await settled(view);
  await expect(foot(view)).toHaveText(/^[\d,]+digital_3_0 rises$/);
  await trims({ from: 1000, to: 100_000_000 });
  await expect(why).toBeVisible();
  await choice(view, "what").selectOption({ label: "every SWD transfer" });
  await settled(view);
  await expect(why).toBeVisible();
  await expect(foot(view)).toHaveText("persistence");
});

test("a view refused as a channel is trimmed counts nothing at the foot and comes to rest, and what the notice says of it goes once it folds, or shows no more", async ({ page }) => {
  const { view, trims, why } = await trimmable(page);
  await trims({ from: 1000, to: 100_000_000 });
  for (let again = 0; again < 2; again++) {
    await foot(view).click();
    await expect(why).toBeVisible();
    await settled(view);
    await expect(foot(view)).toHaveText("persistence");
    await plot(view).press("Escape");
    await expect(why).toBeHidden();
  }
  await foot(view).click();
  await expect(why).toBeVisible();
  // Its window is found by the first items it lays, of which it has none.
  await choice(view, "what").selectOption({ label: "every SWD transfer" });
  await settled(view);
  await expect(why).toBeVisible();
  await trims(null);
  await expect(why).toBeHidden();
  await settled(view);
  await expect(foot(view)).toHaveText(/^[1-9]\d*SWD transfers$/);
});

test.describe("a phone", () => {
  test.use({ viewport: { width: 390, height: 760 }, hasTouch: true });

  test("the sentence, the ×s and + Row are all in reach of a finger, and nothing runs past the screen", async ({ page }) => {
    const view = await laid(page);
    const inside = async (what: Locator, least: number) => {
      for (const one of await what.all()) {
        const b = (await one.boundingBox())!;
        expect(b.x).toBeGreaterThanOrEqual(0);
        expect(b.x + b.width).toBeLessThanOrEqual(390);
        expect(b.height).toBeGreaterThanOrEqual(least);
      }
    };
    await inside(lays(view).locator("select:visible, button"), 28);
    expect(await crosses(view).evaluateAll((all) => all.map((c) => getComputedStyle(c).opacity))).toEqual(["1", "1"]);
    await cross(view, "SWDIO").click();
    await view.locator('[part~="lay-row"]').click();
    await inside(view.locator('[part="lay-dialog"] .channels button'), 44);
  });

  // Firefox has no phone to be, and a wide screen under a finger is one.
  test("a wide screen without a pointer has every × at rest too", async ({ browser, browserName }) => {
    test.skip(browserName === "firefox", "Playwright has no isMobile there");
    const context = await browser.newContext({ hasTouch: true, isMobile: true, viewport: { width: 1180, height: 820 } });
    const view = await laid(await context.newPage());
    await expect(view.locator(".narrow")).toHaveCount(0);
    expect(await crosses(view).evaluateAll((all) => all.map((c) => getComputedStyle(c).opacity))).toEqual(["1", "1"]);
    await context.close();
  });
});
