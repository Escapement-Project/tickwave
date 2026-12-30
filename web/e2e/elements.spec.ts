// The elements as a page changes them under the reader: a new recording or sidecar, a call made
// before the footer has arrived, a load that fails, and the focus as views open and close. On
// e2e/pages/view.html, one view of identify-swd.tickwave and a reference to it.

import { readFileSync } from "node:fs";

import { test, expect, type Locator, type Page } from "@playwright/test";
import { filled, flag, measure, openMeasure } from "./measures.ts";
import { list, openList, place, rows, says } from "./shelf.ts";

const VIEW = "/e2e/pages/view.html";
const SIDECAR = "../../fixtures/identify-swd.annotations.toml";

/** The view's canvas height once the plot has laid it out: a canvas is 150 px before then. */
async function drawn(view: Locator): Promise<number> {
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing, .frame > canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  return view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing, .frame > canvas")!.getBoundingClientRect().height);
}
const notice = (view: Locator) => view.locator('[part="notice"]');

/** How many reads a view of `src`, with the full tools or for reading, makes to draw its whole capture, counted on a load of its own:
 * its footer, then each channel's index pages and the overview blocks or blocks that draw it. */
async function readsToDraw(page: Page, src: string, tag: string, tools = ""): Promise<number> {
  await page.goto(`${VIEW}?open${tools}&src=${src}&tag=${tag}&firstRead=256`);
  const view = page.locator("#v");
  await drawn(view);
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const log = (await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as unknown[];
  return log.length;
}

/** A click in the plot, `x` CSS pixels from its left and `y` from its top. */
async function clickRow(page: Page, view: Locator, x: number, y = 60): Promise<void> {
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + x, box.y + y);
}

/** Notes, from the page's load on, each request the page sends a worker until the worker answers it
 * or the page drops it: `answered` waits until none is out, when the page has taken every answer. */
async function noteAsks(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const out = new Set<string>();
    (window as unknown as { asksOut: Set<string> }).asksOut = out;
    const names = new WeakMap<Worker, number>();
    let workers = 0;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      if (!names.has(this)) {
        names.set(this, workers++);
        this.addEventListener("message", (e: MessageEvent) => out.delete(`${names.get(this)} ${e.data?.id}`));
      }
      const msg = m as { op?: string; id?: number; requests?: { id: number }[] } | null;
      for (const { id } of msg?.op === "batch" ? msg.requests! : [msg ?? {}]) {
        if (id === undefined) continue;
        if (msg?.op === "abort") out.delete(`${names.get(this)} ${id}`);
        else out.add(`${names.get(this)} ${id}`);
      }
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as typeof Worker.prototype.postMessage;
  });
}
const answered = (page: Page) =>
  expect.poll(() => page.evaluate(() => (window as unknown as { asksOut: Set<string> }).asksOut.size), { timeout: 20_000 }).toBe(0);

test("another sidecar for the same recording draws its own lane", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor&annotations=fixtures/identify-swd.annotations.toml`);
  const view = page.locator("#v");
  // The view lays its plot out once the recording and its sidecar are both in: the lane is there.
  const withLane = await drawn(view);
  await view.evaluate((v) => v.removeAttribute("annotations"));
  // identify-swd.tickwave carries no sidecar of its own: the lane goes, and the plot with it.
  await expect.poll(() => drawn(view)).toBeLessThan(withLane - 40);
  await view.evaluate((v, s) => v.setAttribute("annotations", s), SIDECAR);
  await expect.poll(() => drawn(view)).toBe(withLane);
});

// identify-swd's 16 WAITs run from 379.065 to 389.292 ms, the first at 379.065159 ms, which a note
// written by hand names.
test("with the notes listed and none selected, N goes to the first that starts in the view or after it, and P to the last before it", async ({ page }) => {
  const at = async (window: string, key: string) => {
    await page.goto(`${VIEW}?open&editor&annotations=fixtures/identify-swd.annotations.toml&window=${encodeURIComponent(window)}`);
    const view = page.locator("#v");
    await drawn(view);
    await openList(view, "notes");
    await list(view).locator(".chips").getByRole("button", { name: /^wait/ }).click();
    await expect.poll(() => says(view)).toMatch(/\b17\b/);
    await view.locator(".plot").press(key);
    return place(view);
  };
  await expect(await at("370ms 380ms", "n")).toHaveText("1 of 17");
  await expect(await at("379.066ms 400ms", "n")).toHaveText("3 of 17");
  await expect(await at("379.066ms 400ms", "p")).toHaveText("2 of 17");
  await expect(await at("390ms 400ms", "p")).toHaveText("17 of 17");
});

test("a kind of note that is chosen when the last of it goes leaves them all listed, and is chosen again as it's back", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor`);
  const view = page.locator("#v");
  await drawn(view);
  const text = readFileSync("fixtures/identify-swd.annotations.toml", "utf8");
  const note = (id: string, kind: string) => `\n[[annotation]]\nid = "${id}"\nstart = "379 ms"\nlabel = "${id}"\n${kind && `kind = "${kind}"\n`}`;
  const own = text.slice(0, text.search(/^\[/m));
  const has = (last: string) => view.evaluate((v, text) => void ((v as unknown as { annotationsText: string }).annotationsText = text), `${own}${note("one", "slow")}${note("two", "")}${note("three", "fast")}${note("four", last)}`);
  await has("rare");
  await openList(view, "notes");
  const chip = list(view).locator(".chip", { hasText: "rare" });
  await chip.click();
  await expect(rows(view)).toHaveCount(1);
  await has("fast");
  await expect(chip).toHaveCount(0);
  await expect(rows(view)).toHaveCount(4);
  await expect(list(view).locator(".chip[aria-pressed=true]")).toHaveCount(0);
  await has("rare");
  await expect(chip).toHaveAttribute("aria-pressed", "true");
  await expect(rows(view)).toHaveCount(1);
});

test("a new recording starts without the last one's cursors or their list", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor`);
  const view = page.locator("#v");
  await drawn(view);
  await clickRow(page, view, 300);
  await openMeasure(view);
  await filled(view);
  const cursors = () => view.evaluate((v) => (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors);
  expect((await cursors()).a).not.toBeNull();
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-jtag.tickwave"));
  await expect(view.locator(".summary .title")).not.toHaveText(/swd/i, { timeout: 20_000 });
  // The title is the new recording's before it has loaded.
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await expect(measure(view)).toBeHidden();
  await expect(flag(view, "a")).toBeHidden();
  expect(await cursors()).toEqual({ a: null, b: null });
});

test("a click on a channel's name places no cursor", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const view = page.locator("#v");
  await drawn(view);
  // In the first row, clear of the handle at its lower edge, which takes a press itself.
  await clickRow(page, view, 8, 20);
  await page.waitForTimeout(200);
  await expect(flag(view, "a")).toBeHidden();
});

test("setWindow before the footer arrives shows that window once it has", async ({ page }) => {
  await page.goto(`${VIEW}?open`);
  const window = await page.evaluate(async () => {
    const v = document.createElement("tickwave-view") as HTMLElement & { setWindow(a: string, b: string): void; window: { start: number; end: number } };
    v.setAttribute("src", "../../fixtures/identify-swd.tickwave");
    v.setAttribute("open", "");
    document.body.append(v);
    v.setWindow("380 ms", "381 ms");
    await new Promise((r) => v.addEventListener("tickwave-ready", r, { once: true }));
    return v.window;
  });
  // 1 ns ticks.
  expect(window).toEqual({ start: 380_000_000, end: 381_000_000 });
});

test("a view showing some of a recording's channels goes only as far as they end", async ({ page }) => {
  await page.goto(`${VIEW}?open&src=fixtures/swd50-cut.tickwave`);
  const view = page.locator("#v");
  await drawn(view);
  const shown = () => view.evaluate((v) => (v as HTMLElement & { window: { start: number; end: number } }).window);
  // Every channel: the recording's length, which NRST sets, running on past the analog data.
  await expect.poll(shown).toEqual({ start: 0, end: 11_031_886 });
  // The two analog channels alone: 50,000 samples, 1 ns apart from tick 0.
  await view.evaluate((v) => v.setAttribute("channels", "SWCLK SWDIO"));
  await expect.poll(shown).toEqual({ start: 0, end: 50_000 });
  // Zooming out stops there, and Home comes back to it.
  const plot = view.locator(".plot");
  await plot.press("ArrowUp");
  await plot.press("ArrowDown");
  await plot.press("ArrowDown");
  await expect.poll(shown).toEqual({ start: 0, end: 50_000 });
  await plot.press("ArrowUp");
  await plot.press("Home");
  await expect.poll(shown).toEqual({ start: 0, end: 50_000 });
});

test("a sidecar of a later minor version draws as this one, and its notice says what was left out without an error", async ({ page }) => {
  const later = readFileSync("fixtures/identify-swd.annotations.toml", "utf8").replace('format = "tickwave-annotations/1"', 'format = "tickwave-annotations/1.9"');
  await page.route("**/fixtures/later.annotations.toml", (route) => route.fulfill({ contentType: "text/plain", body: `${later}\n[[chart]]\nid = "swd"\n` }));
  const said: string[] = [];
  page.on("console", (m) => {
    if (m.text().startsWith('<tickwave-view id="v">')) said.push(`${m.type()} ${m.text()}`);
  });
  await page.addInitScript(() => document.addEventListener("tickwave-error", (e) => ((window as unknown as { errors: string[] }).errors ??= []).push((e as CustomEvent<{ message: string }>).detail.message)));
  await page.goto(`${VIEW}?open&annotations=fixtures/identify-swd.annotations.toml`);
  const view = page.locator("#v");
  const withLane = await drawn(view);
  await expect(notice(view)).toBeHidden();
  await view.evaluate((v) => v.setAttribute("annotations", "../../fixtures/later.annotations.toml"));
  const note = 'the TOML file: "tickwave-annotations/1.9" is newer than this reader, which leaves out chart';
  await expect(notice(view)).toHaveText(note, { timeout: 20_000 });
  expect(await drawn(view)).toBe(withLane);
  // Its hand-written and generated annotations are there: showing one that isn't would be a problem.
  for (const id of ["dpidr-read", "swd/wait/379065159"]) await view.evaluate((v, id) => (v as unknown as { show(id: string): Promise<void> }).show(id), id);
  await expect(notice(view)).toHaveText(note);
  expect(said).toEqual([`info <tickwave-view id="v">: ${note}`]);
  expect(await page.evaluate(() => (window as unknown as { errors?: string[] }).errors ?? [])).toEqual([]);
  // Back to a sidecar of this version: the note goes with the one it was about.
  await view.evaluate((v, s) => v.setAttribute("annotations", s), SIDECAR);
  await expect(notice(view)).toBeHidden({ timeout: 20_000 });
});

test("a bundled sidecar of a later minor version draws as this one, and a view's and an inset's notice say what was left out", async ({ page }) => {
  const errors: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "warning") errors.push(m.text());
  });
  const note = 'the TOML file: "tickwave-annotations/1.9" is newer than this reader, which leaves out chart';
  await page.goto(`${VIEW}?open&src=fixtures/later.bundle.tickwave`);
  const view = page.locator("#v");
  await expect(notice(view)).toHaveText(note, { timeout: 20_000 });
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("dpidr-read"));
  await expect(notice(view)).toHaveText(note);
  await page.goto("/e2e/pages/inset.html?src=fixtures/later.bundle.tickwave&annotation=dpidr-read");
  const inset = page.locator("#i");
  await expect(inset.locator('[part="notice"]')).toHaveText(note, { timeout: 20_000 });
  // Another recording, its sidecar of this version: the note goes with the one it was about.
  await inset.evaluate((i) => i.setAttribute("src", "../../fixtures/identify-swd.bundle.tickwave"));
  await expect(inset.locator('[part="notice"]')).toBeHidden({ timeout: 20_000 });
  expect(errors).toEqual([]);
});

test("a failed load is tried again, and a new recording's view drops the old notice", async ({ page }, info) => {
  await noteAsks(page);
  const tag = `retry-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;
  // Every read after the first waits 2 s: the retry's 404 comes back after the new recording.
  await page.goto(`${VIEW}?open&src=fixtures/missing.tickwave&tag=${tag}&after=1&stall=2000`);
  const view = page.locator("#v");
  await expect(notice(view)).toContainText("404");
  const log = async () => (await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { status: number }[];
  // Closed, the view asks for the footer again, for its summary; opened again, once more.
  await view.locator(".toggle").click();
  await answered(page);
  const closed = (await log()).length;
  await view.locator(".toggle").click();
  await expect.poll(async () => (await log()).length).toBeGreaterThan(closed);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await drawn(view);
  // The late 404 is in, and the page has taken it.
  await expect.poll(async () => (await log()).every((e) => e.status !== 0), { timeout: 10_000 }).toBe(true);
  await answered(page);
  await expect(notice(view)).toBeHidden();
});

test("a read the old recording's rows had out, failing after a new recording, says nothing", async ({ page }, info) => {
  await noteAsks(page);
  const tag = `rows-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;
  // Past the reads of the whole capture, every read waits 2 s, then fails.
  const n = await readsToDraw(page, "fixtures/swd50-cut.tickwave", `whole-${tag}`);
  await page.goto(`${VIEW}?open&src=fixtures/swd50-cut.tickwave&tag=${tag}&firstRead=256&after=${n}&stall=2000&fail=500`);
  const view = page.locator("#v");
  await drawn(view);
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const title = (await view.locator(".summary .title").textContent())!;
  // Zoomed in to the analog samples, the first 50 µs, the rows read the channels' blocks.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(1000, 1100));
  const log = async () => (await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { status: number }[];
  await expect.poll(async () => (await log()).some((e) => e.status === 0)).toBe(true);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await expect(view.locator(".summary .title")).not.toHaveText(title, { timeout: 20_000 });
  await expect.poll(async () => (await log()).every((e) => e.status !== 0), { timeout: 10_000 }).toBe(true);
  // The server has sent the late failures: the page has taken them too.
  await answered(page);
  await expect(notice(view)).toBeHidden();
});

test("a read the old recording's readout had out, failing after a new recording, says nothing", async ({ page }, info) => {
  await noteAsks(page);
  const tag = `readout-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;
  // Past the reads of the whole capture, every read waits 2 s, then fails. Fitted, the rows read
  // nothing more once those are in.
  const n = await readsToDraw(page, "fixtures/swd50-cut.tickwave", `whole-${tag}`, "&editor");
  await page.goto(`${VIEW}?open&editor&src=fixtures/swd50-cut.tickwave&tag=${tag}&firstRead=256&after=${n}&stall=2000&fail=500`);
  const view = page.locator("#v");
  await drawn(view);
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  const title = (await view.locator(".summary .title").textContent())!;
  const log = async () => (await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { status: number }[];
  const before = (await log()).length;
  // Cursor A's list at tick 25,000, inside the first 50 µs where the analog samples lie, reads
  // each analog channel's value there, from its block.
  const box = (await view.locator(".plot").boundingBox())!;
  const tickAt = (x: number) => view.evaluate((v, x) => (v as unknown as { tickAt(x: number): number }).tickAt(x), x);
  const [t0, t1] = [await tickAt(box.x + 100), await tickAt(box.x + 400)];
  await page.mouse.click(box.x + 100 + ((25_000 - t0) * 300) / (t1 - t0), box.y + 60);
  await openMeasure(view);
  await expect.poll(async () => (await log()).length).toBeGreaterThan(before);
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await expect(view.locator(".summary .title")).not.toHaveText(title, { timeout: 20_000 });
  await expect.poll(async () => (await log()).every((e) => e.status !== 0), { timeout: 10_000 }).toBe(true);
  // The server has sent the late failures: the page has taken them too.
  await answered(page);
  await expect(notice(view)).toBeHidden();
});

test("a collapsed view drops the old notice for a new recording", async ({ page }) => {
  await page.goto(`${VIEW}?src=fixtures/missing.tickwave`);
  const view = page.locator("#v");
  await expect(notice(view)).toContainText("404");
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  // The new footer is in: the summary gives its facts.
  await expect(view.locator(".summary .facts")).not.toBeEmpty({ timeout: 20_000 });
  await expect(notice(view)).toBeHidden();
});

test("a recording the page names again while the view is collapsed brings its sidecar's problem back on Open", async ({ page }) => {
  await page.goto(`${VIEW}?open&annotations=fixtures/missing.annotations.toml`);
  const view = page.locator("#v");
  await drawn(view);
  await expect(notice(view)).toContainText("404");
  await view.locator(".toggle").click();
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-jtag.tickwave"));
  await expect(notice(view)).toBeHidden();
  await view.evaluate((v) => v.setAttribute("src", "../../fixtures/identify-swd.tickwave"));
  await view.locator(".toggle").click();
  await expect(notice(view)).toContainText("404");
});

test("the line's button opens and closes the view, keeps the focus, and names its recording", async ({ page }) => {
  await page.goto(VIEW);
  const view = page.locator("#v");
  const toggle = view.locator(".toggle");
  await expect(toggle).toHaveText("Open");
  await expect(toggle).toHaveAttribute("aria-label", /^Open .+/);
  await toggle.focus();
  await page.keyboard.press("Enter");
  await drawn(view);
  await expect(toggle).toHaveText("Close");
  await expect(toggle).toHaveAttribute("aria-label", /^Close .+/);
  await expect(view.locator('[part~="title"]')).toHaveCount(1);
  expect(await view.evaluate((v) => v.shadowRoot!.activeElement?.className)).toBe("toggle");
  await page.keyboard.press("Enter");
  await expect(view.locator('[part="viewer"]')).toBeHidden();
  await expect(toggle).toHaveText("Open");
  expect(await view.evaluate((v) => v.shadowRoot!.activeElement?.className)).toBe("toggle");
});

test("a page's ::part() rules that give a part its display don't show the parts the view hides", async ({ page }) => {
  await page.goto(VIEW);
  await page.addStyleTag({
    content: `tickwave-view::part(viewer) { display: flex; }
      tickwave-view::part(shelf) { display: flex !important; }`,
  });
  const view = page.locator("#v");
  await expect(view.locator('[part="summary"]')).toBeVisible();
  await expect(view.locator('[part="viewer"]')).toBeHidden();
  await view.locator(".toggle").click();
  await drawn(view);
  await expect(view.locator('[part="viewer"]')).toBeVisible();
  // Nothing is listed or selected yet.
  await expect(view.locator('[part~="shelf"]')).toBeHidden();
});

test("with the page giving the view its height, the shelf opening keeps the plot that tall", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor&src=fixtures/swd50-cut.tickwave`);
  const view = page.locator("#v");
  await view.evaluate((v) => {
    v.style.display = "flex";
    v.style.flexDirection = "column";
    v.style.height = "520px";
  });
  await drawn(view);
  await expect.poll(() => drawn(view)).toBeGreaterThan(280);
  const tall = await drawn(view);
  await clickRow(page, view, 300);
  await openMeasure(view);
  await filled(view);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  // The shelf covers rows, and the plot does not fall back to its own height.
  expect(await drawn(view)).toBe(tall);
});

test("reveal() opens the view at an annotation and puts the focus on its plot once it has drawn", async ({ page }) => {
  await page.goto(`${VIEW}?annotations=fixtures/identify-swd.annotations.toml`);
  const view = page.locator("#v");
  await view.evaluate((v) => (v as HTMLElement & { reveal(id: string): Promise<void> }).reveal("dpidr-read"));
  await expect(view).toHaveAttribute("open", "");
  expect(await view.evaluate((v) => [document.activeElement === v, v.shadowRoot!.activeElement?.getAttribute("part")])).toEqual([true, "plot"]);
});

/** A reference before a closed view at the page's foot opened by its Open, a click on its text or
 * a tap on its inset's Open: where the plot and the shelf are on screen once the view has drawn
 * with the cited transfer selected, and the screen's height. */
async function revealedAtTheFoot(page: Page, tap: boolean): Promise<{ plot: number[]; shelf: number; screen: number }> {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${VIEW}?src=fixtures/decoding.record.tickwave&below&near&last&cite=wire/transfer/377095057`);
  const ref = page.locator("tickwave-ref");
  const view = page.locator("#v");
  if (tap) {
    await ref.tap();
    await ref.locator("tickwave-inset .open").tap({ timeout: 20_000 });
  } else await ref.click();
  await expect(view).toHaveAttribute("open", "");
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? null), { timeout: 20_000 }).toBe("wire/transfer/377095057");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  return view.evaluate((v) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
    const p = v.shadowRoot!.querySelector(".shelf")!.getBoundingClientRect();
    return { plot: [Math.round(c.top), Math.round(c.bottom)], shelf: Math.round(p.top), screen: window.innerHeight };
  });
}

test.describe("at 390 on a touch screen", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a reference's inset's Open, with the view at the page's foot, scrolls once the view has its height: the plot in sight, and the shelf's top", async ({ page }) => {
    const at = await revealedAtTheFoot(page, true);
    expect(at.plot[0] >= 0 && at.plot[1] <= at.screen && at.shelf < at.screen, JSON.stringify(at)).toBe(true);
  });
});

test("a reference's Open with a slow load brings the opening view into sight at once, and where the reader scrolls before it has drawn, the page stays where they left it", async ({ page }, info) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  // Every read of the recording after the first waits 600 ms.
  const tag = `stall-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;
  await page.goto(`${VIEW}?src=fixtures/decoding.record.tickwave&below&near&last&cite=wire/transfer/377095057&tag=${tag}&after=0&stall=600`);
  const view = page.locator("#v");
  const scrolled = () => page.evaluate(() => Math.round(window.scrollY));
  const before = await scrolled();
  await page.locator("tickwave-ref").click();
  await expect.poll(scrolled).toBeGreaterThan(before);
  expect(await view.evaluate((v) => (v as unknown as { selectedItem: unknown }).selectedItem)).toBeNull();
  const first = await scrolled();
  await page.mouse.wheel(0, -150);
  await expect.poll(scrolled).toBeLessThan(first);
  const left = await scrolled();
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? null), { timeout: 30_000 }).toBe("wire/transfer/377095057");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  expect(await scrolled()).toBe(left);
});

test("reveal() leaves the focus where the reader moved it before the view had drawn", async ({ page }, info) => {
  // Every read of the recording waits 600 ms, so the view draws well after the click below.
  await page.goto(`${VIEW}?annotations=fixtures/identify-swd.annotations.toml&tag=reveal-${info.project.name}-${info.repeatEachIndex}-${Date.now()}&after=0&stall=600`);
  await page.evaluate(() => {
    const button = Object.assign(document.createElement("button"), { id: "elsewhere", textContent: "Elsewhere" });
    document.body.prepend(button);
    const w = window as unknown as { revealed: Promise<void>; done: boolean };
    w.done = false;
    w.revealed = (document.getElementById("v") as HTMLElement & { reveal(id: string): Promise<void> }).reveal("dpidr-read").then(() => {
      w.done = true;
    });
  });
  await page.locator("#elsewhere").click();
  expect(await page.evaluate(() => (window as unknown as { done: boolean }).done)).toBe(false);
  await page.evaluate(() => (window as unknown as { revealed: Promise<void> }).revealed);
  // It has drawn there, and the focus is where the reader put it.
  const view = page.locator("#v");
  await expect(view).toHaveAttribute("open", "");
  // dpidr-read runs from 377,094,557 to 377,140,560 ticks; the view shows it with room either side.
  const w = await view.evaluate((v) => (v as HTMLElement & { window: { start: number; end: number } }).window);
  expect(w.start < 377094557 && w.end > 377140560 && w.end - w.start < 100_000).toBe(true);
  await expect(page.locator("#elsewhere")).toBeFocused();
});

test("a reference answers Space as a button does, and its annotation describes it", async ({ page }) => {
  await page.goto(`${VIEW}?annotations=fixtures/identify-swd.annotations.toml`);
  const ref = page.locator("tickwave-ref");
  await ref.scrollIntoViewIfNeeded();
  // The label, then the text: what the inset shows, which a screen reader cannot reach.
  await expect(ref).toHaveAttribute("aria-description", /^Reading the debug port's ID register\. A DP read of DPIDR\./, { timeout: 20_000 });
  await ref.focus();
  await page.keyboard.press(" ");
  await expect(page.locator("#v")).toHaveAttribute("open", "");
});

/**
 * Two references citing identify-swd's DPIDR read, its every read held back by `served` (the
 * server's query); `moves` then names identify-jtag, which has no annotations. The log's reader is
 * returned, to wait for the held reads to be answered.
 */
async function twoRefs(page: Page, tag: string, served: string): Promise<() => Promise<{ status: number }[]>> {
  await page.goto(VIEW);
  await page.evaluate(
    ([tag, served]) => {
      const w = window as Window & { errors?: string[] };
      w.errors = [];
      document.addEventListener("tickwave-error", (e) => w.errors!.push((e.target as Element).id));
      for (const id of ["stays", "moves"]) {
        const r = document.createElement("tickwave-ref");
        r.id = id;
        r.setAttribute("src", `../../fixtures/identify-swd.tickwave?tag=${tag}&${served}`);
        r.setAttribute("annotations", "../../fixtures/identify-swd.annotations.toml");
        r.setAttribute("annotation", "dpidr-read");
        r.textContent = id;
        document.body.prepend(r, " ");
      }
    },
    [tag, served],
  );
  const log = async () => (await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as { status: number }[];
  await expect.poll(async () => (await log()).length).toBeGreaterThan(0);
  await page.locator("#moves").evaluate((r) => {
    r.setAttribute("src", "../../fixtures/identify-jtag.tickwave");
    r.removeAttribute("annotations");
  });
  return log;
}

const refErrors = (page: Page) => page.evaluate(() => (window as Window & { errors?: string[] }).errors!);

test("a reference that names another recording is not described by the last one's annotations when they arrive", async ({ page }, info) => {
  const log = await twoRefs(page, `ref-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`, "after=0&stall=2000");
  // The held reads are answered: the reference that stayed is described.
  await expect(page.locator("#stays")).toHaveAttribute("aria-description", /^Reading the debug port's ID register/, { timeout: 20_000 });
  await expect.poll(async () => (await log()).every((e) => e.status !== 0), { timeout: 10_000 }).toBe(true);
  await page.waitForTimeout(300);
  await expect(page.locator("#moves")).not.toHaveAttribute("aria-description", /./);
});

test("a reference that names another recording reports nothing when the last one fails", async ({ page }, info) => {
  const log = await twoRefs(page, `ref-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`, "after=0&stall=2000&fail=500");
  // The held reads fail: the reference that stayed says so.
  await expect.poll(() => refErrors(page), { timeout: 20_000 }).toContain("stays");
  await expect.poll(async () => (await log()).every((e) => e.status !== 0), { timeout: 10_000 }).toBe(true);
  await page.waitForTimeout(300);
  expect(await refErrors(page)).not.toContain("moves");
});

test("a URL that is not a .tickwave file is refused once the page has loaded, not left waiting", async ({ page }) => {
  await page.goto(`${VIEW}?open&src=fixtures/figure1.chart.json`);
  await expect(notice(page.locator("#v"))).toContainText("no loader reads it", { timeout: 10_000 });
  // The extension in capitals is still one: this file is missing, so the server says so.
  await page.goto(`${VIEW}?open&src=fixtures/IDENTIFY-SWD.TICKWAVE`);
  await expect(notice(page.locator("#v"))).toContainText("404", { timeout: 10_000 });
});

test("a collapsed view keeps its height when its footer arrives", async ({ page }, info) => {
  const tag = `summary-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;
  // Every frame from the view's first: its height, and whether the footer has filled the facts.
  await page.addInitScript(() => {
    const w = window as unknown as { frames: [number, string][] };
    w.frames = [];
    const tick = () => {
      const el = document.getElementById("v");
      const facts = el?.shadowRoot?.querySelector(".facts");
      if (facts) w.frames.push([el!.getBoundingClientRect().height, facts.textContent ?? ""]);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  // The server holds every read a second, the footer's too.
  await page.goto(`${VIEW}?tag=${tag}&after=0&stall=1000`);
  await expect(page.locator("#v .facts")).toHaveText("524 ms; 2 channels: SWCLK, SWDIO; 4.6 KiB", { timeout: 10_000 });
  // The facts are in before the frame that shows them.
  await page.waitForFunction(() => (window as unknown as { frames: [number, string][] }).frames.at(-1)![1] !== "");
  const frames = await page.evaluate(() => (window as unknown as { frames: [number, string][] }).frames);
  // Frames before the footer and after it, at one height.
  expect(frames.filter(([, f]) => f === "").length).toBeGreaterThan(20);
  expect(new Set(frames.map(([h]) => h))).toEqual(new Set([frames[0][0]]));
});

test("an inset takes its final height once its footer and sidecar are in, and its data moves nothing", async ({ page }, info) => {
  const tag = `steady-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;
  // Every frame from the label's arrival: the inset's height, and whether its measure has come.
  await page.addInitScript(() => {
    const w = window as unknown as { frames: [number, string][] };
    w.frames = [];
    const tick = () => {
      const el = document.getElementById("i");
      const root = el?.shadowRoot;
      if (root?.querySelector("figcaption")?.textContent) w.frames.push([el!.getBoundingClientRect().height, root.querySelector(".measure")!.textContent ?? ""]);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  // A small first read, so the data is a read of its own; the server holds it a second after the
  // footer's two.
  await page.goto(
    `/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=dpidr-read&firstRead=512&tag=${tag}&after=2&stall=1000`,
  );
  await expect(page.locator("#i .measure")).toHaveText("SWCLK 999.93 kHz mean of 45 periods", { timeout: 10_000 });
  // The measure is in before the frame that shows it.
  await page.waitForFunction(() => (window as unknown as { frames: [number, string][] }).frames.at(-1)![1] !== "");
  const frames = await page.evaluate(() => (window as unknown as { frames: [number, string][] }).frames);
  // The label came well before the data: frames without the measure.
  expect(frames.filter(([, m]) => m === "").length).toBeGreaterThan(20);
  expect(new Set(frames.map(([h]) => h))).toEqual(new Set([frames[0][0]]));
});

test("an inset's notes draw on with its sweep, not whole once it has passed them", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=dpidr-read&sweep");
  // Each frame of the sweep, the ink in the inset's lane: its one row of notes, 18 px from 2 px down.
  const ink = await page.locator("#i").evaluate(
    (el) =>
      new Promise<number[]>((done) => {
        const canvas = el.shadowRoot!.querySelector("canvas")!;
        const ctx = canvas.getContext("2d")!;
        const seen: number[] = [];
        const read = () => {
          const dpr = canvas.width / canvas.getBoundingClientRect().width;
          const d = ctx.getImageData(0, Math.round(2 * dpr), canvas.width, Math.round(18 * dpr)).data;
          let n = 0;
          for (let i = 3; i < d.length; i += 4) if (d[i] > 0) n++;
          return n;
        };
        const give = setTimeout(() => done(seen), 15_000);
        const frame = () => {
          if ((el as unknown as { sweeping: boolean }).sweeping) seen.push(read());
          else if (seen.length > 0) {
            clearTimeout(give);
            return done([...seen, read()]);
          }
          requestAnimationFrame(frame);
        };
        requestAnimationFrame(frame);
      }),
  );
  // The note grows frame by frame as the sweep crosses it, rather than appearing in one.
  const grown = new Set(ink.filter((n) => n > 0));
  expect(ink.length).toBeGreaterThan(10);
  expect(grown.size).toBeGreaterThanOrEqual(8);
});

// The empty lane's words. identify-swd.tickwave with a sidecar whose one annotation lies on SWDIO
// alone, from 376.7 to 377.1 ms of the 523.6 ms capture: shown SWCLK, no annotation falls on a
// shown channel anywhere in the recording.
const EMPTY_LANE = "No notes on the channels shown";
const ON_SWDIO = [
  'format = "tickwave-annotations/1"',
  'recording = "identify-swd.tickwave"',
  'recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"',
  "",
  "[[annotation]]",
  'id = "on-swdio"',
  'start = "376.719436 ms"',
  'end = "377.140560 ms"',
  'channels = ["SWDIO"]',
  'label = "On SWDIO alone"',
  "",
].join("\n");

/** Serves ON_SWDIO as fixtures/lane.annotations.toml, or fails it with `status`, once `release` is called. */
async function heldSidecar(page: Page, status = 200): Promise<() => void> {
  let release!: () => void;
  const held = new Promise<void>((r) => (release = r));
  await page.route("**/fixtures/lane.annotations.toml", async (route) => {
    await held;
    await route.fulfill({ status, contentType: "text/plain", body: status === 200 ? ON_SWDIO : "" });
  });
  return release;
}

/** The view of identify-swd.tickwave with that sidecar, showing `channels`, still as it opens. */
async function openWith(page: Page, channels: string): Promise<Locator> {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`${VIEW}?editor&annotations=fixtures/lane.annotations.toml`);
  const view = page.locator("#v");
  await view.evaluate((v, c) => {
    v.setAttribute("channels", c);
    v.setAttribute("open", "");
  }, channels);
  return view;
}

/** The ink in the lane's first sub-lane over the canvas's width from `f0` to `f1`, as its leftmost
 * and rightmost inked device column (or null where there is none), and the width in CSS pixels
 * that the empty lane's words take in the lane's own font. */
async function laneInk(view: Locator, f0 = 0, f1 = 1): Promise<{ ink: [number, number] | null; dpr: number; words: number }> {
  return view.evaluate(
    (v, [f0, f1, words]) => {
      const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      const dpr = canvas.width / canvas.getBoundingClientRect().width;
      // The lane sits 2 px below the 24 px axis, its first sub-lane 2 px below that, 18 px tall.
      const y0 = Math.round(28 * dpr);
      const h = Math.round(18 * dpr);
      const x0 = Math.round(canvas.width * f0);
      const w = Math.round(canvas.width * (f1 - f0));
      const d = canvas.getContext("2d")!.getImageData(x0, y0, w, h).data;
      let [lo, hi] = [Infinity, -Infinity];
      for (let i = 0; i < w * h; i++) {
        if (d[4 * i + 3] === 0) continue;
        lo = Math.min(lo, x0 + (i % w));
        hi = Math.max(hi, x0 + (i % w));
      }
      // The plot's labels: 12 px of the page's text face, resolved as the view resolves it.
      const probe = v.shadowRoot!.querySelector(".probe") as HTMLElement;
      const was = probe.style.fontFamily;
      probe.style.fontFamily = "var(--font-text, system-ui, sans-serif)";
      const family = getComputedStyle(probe).fontFamily;
      probe.style.fontFamily = was;
      const ctx = document.createElement("canvas").getContext("2d")!;
      ctx.font = `400 12px ${family}`;
      const m = ctx.measureText(words as string);
      return { ink: lo <= hi ? ([lo, hi] as [number, number]) : null, dpr, words: m.actualBoundingBoxLeft + m.actualBoundingBoxRight };
    },
    [f0, f1, EMPTY_LANE] as const,
  );
}

const frames = (page: Page) => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
/** The plot group, whose accessible description carries the words while the lane draws them. */
const plotGroup = (view: Locator) => view.locator('.plot[role="group"]');
/** The element the group's description comes from, if any: whether it or an ancestor is live or a status. */
const describedBy = (view: Locator) =>
  view.evaluate((v) => {
    const id = v.shadowRoot!.querySelector(".plot")!.getAttribute("aria-describedby");
    const el = id ? v.shadowRoot!.getElementById(id) : null;
    return el && { text: el.textContent, live: el.closest("[aria-live], [role=status], [role=alert], [role=log]") !== null };
  });
const box = (view: Locator) => view.locator(".plot").evaluate((p) => JSON.stringify(p.getBoundingClientRect()));
const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());

test("a lane with no annotation on the channels shown says so once they have landed, not while they load, and keeps its height", async ({ page }) => {
  const release = await heldSidecar(page);
  const view = await openWith(page, "SWCLK");
  const height = await drawn(view);
  await frames(page);
  // The sidecar is held: the lane is kept for it, and says nothing.
  expect((await laneInk(view)).ink).toBeNull();
  await expect(plotGroup(view)).toHaveAccessibleDescription("");
  expect(await describedBy(view)).toBeNull();
  const laidOut = await box(view);
  release();
  await settled(view);
  await frames(page);
  const { ink, dpr, words } = await laneInk(view);
  // The words, whole, in the lane's label face.
  expect(ink).not.toBeNull();
  expect(Math.abs((ink![1] - ink![0] + 1) / dpr - words)).toBeLessThan(1.5);
  expect(await drawn(view)).toBe(height);
  expect(await box(view)).toBe(laidOut);
  // Read with the plot when assistive tech reaches it, from an element that is not live.
  await expect(plotGroup(view)).toHaveAccessibleDescription(EMPTY_LANE);
  expect(await describedBy(view)).toEqual({ text: EMPTY_LANE, live: false });
  // Nothing that announces holds them: no live region, no status.
  const live = await view.evaluate((v) => [...v.shadowRoot!.querySelectorAll("[aria-live], [role=status], [role=alert], [role=log]")].map((e) => e.textContent ?? ""));
  expect(live.some((t) => t.includes("No annotations"))).toBe(false);
});

test("the lane tests the channels shown again when they change, and a failed sidecar keeps its notice and no words", async ({ page }) => {
  const release = await heldSidecar(page);
  release();
  const view = await openWith(page, "SWCLK");
  await drawn(view);
  await settled(view);
  await frames(page);
  expect((await laneInk(view)).ink).not.toBeNull();
  await expect(plotGroup(view)).toHaveAccessibleDescription(EMPTY_LANE);
  await view.evaluate((v) => v.setAttribute("channels", "SWCLK SWDIO"));
  await settled(view);
  await frames(page);
  // The note sits at 72 % of the width; left of it, nothing.
  expect((await laneInk(view, 0, 0.6)).ink).toBeNull();
  await expect(plotGroup(view)).toHaveAccessibleDescription("");
  expect(await describedBy(view)).toBeNull();
  // From 100 to 200 ms no annotation lies in view; the recording still has one on SWDIO.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(100_000_000, 200_000_000));
  await settled(view);
  await frames(page);
  expect((await laneInk(view)).ink).toBeNull();
  await expect(plotGroup(view)).toHaveAccessibleDescription("");
  await view.evaluate((v) => v.setAttribute("channels", "SWCLK"));
  await settled(view);
  await frames(page);
  expect((await laneInk(view)).ink).not.toBeNull();
  await expect(plotGroup(view)).toHaveAccessibleDescription(EMPTY_LANE);
  // A sidecar that fails: its notice, and no words of a lane.
  await page.unrouteAll();
  const fail = await heldSidecar(page, 404);
  fail();
  const failed = await openWith(page, "SWCLK");
  await drawn(failed);
  await expect(notice(failed)).toBeVisible();
  await expect(plotGroup(failed)).toHaveAccessibleDescription("");
});

test("an inset's measure across a gap counts no period across it", async ({ page }) => {
  // middle-gap.tickwave's A: a 10 µs clock, unknown from 600 to 700 µs and high after. From 580
  // to 730 µs it rises at 580 and 590 µs, then falls at 705 and rises at 710 and 720 µs: two
  // periods in two runs. Joined, a 115 µs period would span the gap, and the mean be of 4.
  const sidecar = [
    'format = "tickwave-annotations/1"',
    'recording = "middle-gap.tickwave"',
    'recording_id = "blake3:c043f9a31f4718829df1ad844fb546ca4a5a365edc136bd80b4aa1f5e10ec3b8"',
    "",
    "[[annotation]]",
    'id = "across"',
    "start = 580000",
    "end = 730000",
    'channels = ["A"]',
    'label = "Across the gap"',
    'measure = { channel = "A", what = "period" }',
  ].join("\n");
  await page.route("**/fixtures/middle-gap.annotations.toml", (r) => r.fulfill({ body: sidecar, contentType: "text/plain" }));
  await page.goto("/e2e/pages/inset.html?src=fixtures/middle-gap.tickwave&annotations=fixtures/middle-gap.annotations.toml&annotation=across");
  await expect(page.locator("#i .measure")).toHaveText("A 10.000 µs mean of 2 periods", { timeout: 10_000 });
});

test("the view and inset follow pixel ratio changes at the same CSS size", async ({ page, browserName }) => {
  if (browserName === "firefox") await page.addInitScript(() => {
    const media = window.matchMedia.bind(window);
    const queries = new Map<string, MediaQueryList>();
    window.matchMedia = (q) => {
      if (!queries.has(q)) queries.set(q, media(q));
      return queries.get(q)!;
    };
  });
  await page.goto(`${VIEW}?open&src=fixtures/identify-swd.tickwave`);
  await page.evaluate(() => (document.body.style.width = "1100px"));
  await drawn(page.locator("#v"));
  await page.evaluate(() => {
    const inset = document.createElement("tickwave-inset");
    inset.id = "ratio";
    inset.setAttribute("src", "../../fixtures/identify-swd.tickwave");
    inset.setAttribute("annotations", "../../fixtures/identify-swd.annotations.toml");
    inset.setAttribute("annotation", "dpidr-read");
    document.body.prepend(inset);
  });
  const canvases = page.locator("tickwave-view canvas, #ratio canvas");
  const sizes = () => canvases.evaluateAll((cs) => cs.map((c) => {
    const { width, height } = c as HTMLCanvasElement;
    return [width, height];
  }));
  await drawn(page.locator("#ratio"));
  const initial = await sizes();
  expect(initial).toHaveLength(2);
  // CDP changes the ratio silently until a viewport change makes Chromium evaluate media queries.
  const cdp = browserName === "chromium" ? await page.context().newCDPSession(page) : null;
  for (const ratio of [1.5, 1, 2]) {
    if (cdp) await cdp.send("Emulation.setDeviceMetricsOverride", { width: ratio === 1 ? 1280 : 1279, height: 720, deviceScaleFactor: ratio, mobile: false });
    else await page.evaluate((ratio) => {
      const query = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
      Object.defineProperty(window, "devicePixelRatio", { value: ratio, configurable: true });
      query.dispatchEvent(new Event("change"));
    }, ratio);
    await expect.poll(sizes).toEqual(initial.map((size) => size.map((n) => Math.round(n * ratio / 2))));
  }
});
