// The strip over a view's time axis: the window taken hold of there, by pointer, wheel and key, back
// and forward, and the strip kept in sight and as it is drawn. The cursors' flags are in
// cursors.spec.ts, what the strip draws in test/whole.test.ts.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { menuButton } from "./menus.ts";

const VIEW = "/e2e/pages/view.html";
type Window = { start: number; end: number };
type View = HTMLElement & { settled(): Promise<void>; setWindow(a: number, b: number): void; window: Window };

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const shown = (view: Locator) => view.evaluate((v) => (v as View).window);

/** A view of the clock's recording, `length` ticks long, on the window given in parts of it. */
async function open(page: Page, [from, to] = [0.4, 0.6], query = ""): Promise<{ view: Locator; strip: Locator; length: number }> {
  await page.goto(`${VIEW}?open&editor${query}`);
  const view = page.locator("#v");
  await settled(view);
  const length = (await shown(view)).end;
  await view.evaluate((v, w) => (v as View).setWindow(w[0], w[1]), [from * length, to * length]);
  await settled(view);
  return { view, strip: view.getByRole("slider", { name: "Window in the whole capture" }), length };
}

/** Where `part` of the recording is on the strip, in the viewport. */
async function along(strip: Locator, part: number): Promise<[number, number]> {
  const box = (await strip.boundingBox())!;
  return [box.x + Math.min(part * box.width, box.width - 1), box.y + box.height / 2];
}

/** That the view shows the parts [from, to) of `length` ticks, to a few px of the strip. */
async function shows(view: Locator, length: number, from: number, to: number): Promise<void> {
  await settled(view);
  const w = await shown(view);
  expect(Math.abs(w.start / length - from), `starts at ${w.start / length}, not ${from}`).toBeLessThan(0.006);
  expect(Math.abs(w.end / length - to), `ends at ${w.end / length}, not ${to}`).toBeLessThan(0.006);
}

async function drag(page: Page, from: [number, number], to: [number, number]): Promise<void> {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move(...to, { steps: 6 });
  await page.mouse.up();
}

test("the strip stands on the plot's edges, and its window moves by the middle and changes by an end", async ({ page }) => {
  const { view, strip, length } = await open(page);
  const edges = await view.evaluate((v) => {
    const t = v as unknown as { tickAt(x: number): number; window: Window };
    const { left, right } = v.shadowRoot!.querySelector(".strip")!.getBoundingClientRect();
    return [t.tickAt(left) - t.window.start, t.tickAt(right) - t.window.end];
  });
  for (const e of edges) expect(Math.abs(e)).toBeLessThan(length / 10_000);
  await drag(page, await along(strip, 0.5), await along(strip, 0.7));
  await shows(view, length, 0.6, 0.8);
  // Past the recording's end it stops as wide as it was.
  await drag(page, await along(strip, 0.7), await along(strip, 0.99));
  await shows(view, length, 0.8, 1);
  await drag(page, await along(strip, 0.8), await along(strip, 0.3));
  await shows(view, length, 0.3, 1);
  await drag(page, await along(strip, 1), await along(strip, 0.5));
  await shows(view, length, 0.3, 0.5);
  // An end stops short of the other rather than passing it.
  await drag(page, await along(strip, 0.3), await along(strip, 0.9));
  const w = await shown(view);
  expect(w.end - w.start).toBeGreaterThan(0);
  expect(Math.abs(w.end / length - 0.5)).toBeLessThan(0.01);
});

test("a press beside the window brings it there and goes on as a drag", async ({ page }) => {
  const { view, strip, length } = await open(page, [0.1, 0.2]);
  await page.mouse.click(...(await along(strip, 0.6)));
  await shows(view, length, 0.55, 0.65);
  await drag(page, await along(strip, 0.3), await along(strip, 0.4));
  await shows(view, length, 0.35, 0.45);
  // At the whole recording there is none beside it, and its ends come in.
  await view.evaluate((v) => (v as View).setWindow(0, 1e12));
  await page.mouse.click(...(await along(strip, 0.6)));
  await shows(view, length, 0, 1);
  await drag(page, await along(strip, 0.01), await along(strip, 0.51));
  await shows(view, length, 0.5, 1);
});

test("the strip is one Tab stop after the corner's, whose keys move the window and zoom it, and which says what it shows", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const { view, strip, length } = await open(page);
  await menuButton(view, "corner").focus();
  await page.keyboard.press("Tab");
  await expect(strip).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await shows(view, length, 0.42, 0.62);
  await page.keyboard.press("Shift+ArrowLeft");
  await shows(view, length, 0.22, 0.42);
  await page.keyboard.press("End");
  await shows(view, length, 0.8, 1);
  await page.keyboard.press("Home");
  await shows(view, length, 0, 0.2);
  await expect(strip).toHaveAttribute("aria-valuetext", /^0\S*\s\S*s to [\d.]+\s\S*s of [\d.]+\s\S*s$/);
  await expect(strip).toHaveAttribute("aria-valuenow", "10");
  await page.keyboard.press("-");
  await shows(view, length, 0, 0.32);
  await page.keyboard.press("+");
  await shows(view, length, 0.06, 0.26);
  // Up and down are the page's.
  await page.keyboard.press("ArrowDown");
  await shows(view, length, 0.06, 0.26);
});

test("in an article the wheel over the strip scrolls the page until a press there, and then zooms about the pointer", async ({ page }) => {
  const { view, strip, length } = await open(page);
  await page.mouse.move(...(await along(strip, 0.45)));
  await page.mouse.wheel(0, 40);
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(0);
  await shows(view, length, 0.4, 0.6);
  await page.evaluate(() => scrollTo(0, 0));
  const at = await along(strip, 0.45);
  await page.mouse.move(...at);
  await page.mouse.down();
  await page.mouse.up();
  // How many px a turn is depends on the browser and the screen's density.
  await view.evaluate((v) => v.addEventListener("wheel", (e) => ((v as HTMLElement).dataset.turned = String((e as WheelEvent).deltaY)), { capture: true }));
  const zoomed = async (turn: () => Promise<void>, from: number) => {
    const span = async () => ((w) => w.end - w.start)(await shown(view));
    const before = await span();
    await turn();
    await expect.poll(span).toBeLessThan(before);
    return from * Math.exp(0.004 * Number(await view.getAttribute("data-turned")));
  };
  const span = await zoomed(() => page.mouse.wheel(0, -200), 0.2);
  expect(span).toBeLessThan(0.15);
  await shows(view, length, 0.45 - span / 4, 0.45 + (3 * span) / 4);
  const { end } = await shown(view);
  expect(await page.evaluate(() => scrollY)).toBe(0);
  // Beside the window it zooms about the end of it that is nearer.
  await page.mouse.move(...(await along(strip, 0.9)));
  await page.keyboard.down("Control");
  const nearer = await zoomed(() => page.mouse.wheel(0, -200), span);
  await page.keyboard.up("Control");
  await shows(view, length, end / length - nearer, end / length);
});

/** Lets the window rest long enough to be a place to come back to. */
const rest = (page: Page) => page.waitForTimeout(500);

test("back goes to the windows the view rested on and forward again, by button and by key, but not while typing", async ({ page }) => {
  const { view, strip, length } = await open(page, [0, 1]);
  const [back, forward] = [view.getByRole("button", { name: "Back to what was shown before" }), view.getByRole("button", { name: "Forward again" })];
  await expect(back).toHaveAttribute("aria-disabled", "true");
  await expect(forward).toHaveAttribute("aria-disabled", "true");
  await rest(page);
  // One drag is one move, however many windows it goes through.
  await drag(page, await along(strip, 0), await along(strip, 0.5));
  await rest(page);
  await drag(page, await along(strip, 1), await along(strip, 0.7));
  await shows(view, length, 0.5, 0.7);
  await back.click();
  await shows(view, length, 0.5, 1);
  await expect(forward).toHaveAttribute("aria-disabled", "false");
  await view.locator(".plot").focus();
  await page.keyboard.press("Backspace");
  await shows(view, length, 0, 1);
  await expect(back).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Shift+Backspace");
  await page.keyboard.press("Shift+Backspace");
  await shows(view, length, 0.5, 0.7);
  await expect(forward).toHaveAttribute("aria-disabled", "true");
  await view.locator(".plot").press("Shift+Enter");
  await view.getByRole("textbox", { name: "Time of cursor A" }).focus();
  await page.keyboard.press("End");
  await page.keyboard.press("Backspace");
  await shows(view, length, 0.5, 0.7);
  await view.getByRole("button", { name: "The whole capture" }).click();
  await shows(view, length, 0, 1);
});

/** `sel` of the view, in the window. */
const rectOf = (view: Locator, sel: string) => view.evaluate((v, s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().toJSON() as DOMRect, sel);
/** Eight rows, whose page can scroll on past them, `style` on their view. */
async function onPage(page: Page, style: string): Promise<Locator> {
  await page.setViewportSize({ width: 1280, height: 700 });
  await page.goto(`${VIEW}?open&editor&src=fixtures/octal.tickwave&wheel=zoom&style=${encodeURIComponent(`margin-bottom: 1500px; ${style}`)}`);
  const view = page.locator("#v");
  await settled(view);
  return view;
}
const scrollPage = (page: Page, by: number) =>
  page.evaluate(async (by) => {
    scrollBy(0, by);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  }, by);

for (const [width, over] of [
  [1280, "all of it with the corner beside it"],
  [390, "the corner's line over it gone with the page"],
] as const)
  test(`at ${width}, the strip keeps in sight with the axis under it while the page takes the rows by, ${over}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    const { view, strip } = await open(page, [0.4, 0.6], "&wheel=zoom&style=display:block");
    await page.evaluate(() => (document.getElementById("spacer")!.style.height = "300px"));
    await view.locator('[part="row-handle"]').first().focus();
    await page.keyboard.press("End");
    const [room, stands] = [await rectOf(view, ".over"), await rectOf(view, ".strip")];
    await scrollPage(page, stands.top + 200);
    await expect(view.locator(".kept-axis canvas")).toBeVisible();
    const [kept, at, corner] = [await rectOf(view, ".over"), (await strip.boundingBox())!, await rectOf(view, ".corner")];
    expect(kept.height).toBe(room.height);
    expect(at.y).toBeCloseTo(width === 390 ? 0 : stands.top - room.top, 0);
    if (width === 390) expect(corner.bottom).toBeLessThanOrEqual(0.5);
    else expect(corner.top).toBeGreaterThanOrEqual(0);
    expect((await rectOf(view, ".kept-axis canvas")).top).toBeCloseTo(kept.bottom, 0);
    expect((await rectOf(view, ".plot")).top).toBeLessThan(kept.bottom - 100);
  });

for (const [offset, px] of [["40px", 40], ["2.5rem", 40], ["none", 0]] as const)
  test(`--tickwave-toolbar-top: ${offset} stops the strip ${px} px under the window's top while the plot is on screen, and it goes with the plot past its foot`, async ({ page }) => {
    const view = await onPage(page, `--tickwave-toolbar-top: ${offset}`);
    const rest = await rectOf(view, ".over");
    expect(rest.top).not.toBeCloseTo(px, 0);
    await scrollPage(page, rest.top - px + 100);
    const kept = await rectOf(view, ".over");
    expect([kept.top, kept.height]).toEqual([px, rest.height]);
    expect((await rectOf(view, ".kept-axis canvas")).top).toBeCloseTo(kept.bottom, 0);
    // The rows' foot 50 px past the strip's: the strip goes with it, hiding none of them.
    await scrollPage(page, (await rectOf(view, ".scroll")).bottom - kept.bottom + 50);
    const gone = await rectOf(view, ".over");
    expect(gone.top).toBeLessThan(px);
    expect(gone.bottom).toBeLessThanOrEqual((await rectOf(view, ".scroll")).bottom + 0.5);
    await scrollPage(page, -5000);
    expect((await rectOf(view, ".over")).top).toBe(rest.top);
  });

test("what is kept in sight has the viewer's background, as a page sets it, and a hairline under it, there only while rows pass under it", async ({ page }) => {
  const view = await onPage(page, "--hair: rgb(200, 0, 0)");
  await page.addStyleTag({ content: "body { background: rgb(250, 250, 250); } #v::part(viewer) { background: rgb(10, 20, 30); }" });
  // Drawn again, for what the page's styles have changed.
  await page.setViewportSize({ width: 1200, height: 700 });
  await settled(view);
  const kept = view.locator(".kept-axis canvas");
  await expect(kept).toHaveCount(0);
  await scrollPage(page, (await rectOf(view, ".over")).top + 100);
  await expect(kept).toHaveCSS("box-shadow", /rgb\(200, 0, 0\)/);
  await expect(kept).toHaveCSS("background-color", "rgb(10, 20, 30)");
  await expect(view.locator(".over")).toHaveCSS("background-color", "rgb(10, 20, 30)");
  await scrollPage(page, -5000);
  await expect(kept).toHaveCount(0);
});

// Narrower than where the recording takes the window, and the page scrolls.
for (const width of [860, 390])
  test(`on the Open page at ${width}, the strip stops ${width === 860 ? "under the header" : "at the window's top as the header scrolls away, which comes back over it"}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/dist/site/open.html?src=/fixtures/octal.tickwave");
    const view = page.locator("tickwave-view");
    await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.style.height), { timeout: 20_000 }).not.toBe("");
    await settled(view);
    await page.addStyleTag({ content: "body { padding-bottom: 1500px; }" });
    const header = () => page.locator("header").evaluate((h) => h.getBoundingClientRect().bottom);
    // The strip past where it stops, with rows under it: at 390 the header goes away first, on the
    // page's scroll event, which comes with the next frame.
    await scrollPage(page, 90);
    await scrollPage(page, (await rectOf(view, ".strip")).top - (await header()) + 60);
    await scrollPage(page, 0);
    const at = () => rectOf(view, ".strip").then((r) => r.top);
    expect((await rectOf(view, ".plot")).top).toBeLessThan((await rectOf(view, ".over")).bottom - 20);
    if (width === 860) {
      expect(await header()).toBeGreaterThan(40);
      expect((await rectOf(view, ".over")).top).toBeCloseTo(await header(), 0);
      return;
    }
    expect(await header()).toBeLessThanOrEqual(0);
    expect(await at()).toBeCloseTo(0, 0);
    // A scroll up brings the header back once the reader has done something, and the strip stays.
    await page.keyboard.press("Shift");
    await scrollPage(page, -20);
    await expect.poll(header).toBeGreaterThan(30);
    expect(await at()).toBeCloseTo(0, 0);
    expect(await page.evaluate(() => !!document.elementFromPoint(60, 15)!.closest("header"))).toBe(true);
  });

test("a window that moves draws neither the recording nor the marks in the strip again", async ({ page }) => {
  const { view } = await open(page);
  const drew = await view.evaluate(async (v) => {
    const drew = { kept: 0, shown: 0 };
    const clear = CanvasRenderingContext2D.prototype.clearRect;
    const over = v.shadowRoot!.querySelector(".strip canvas");
    CanvasRenderingContext2D.prototype.clearRect = function (...a) {
      if (this.canvas === over) drew.shown++;
      else if (!this.canvas.isConnected) drew.kept++;
      clear.apply(this, a);
    };
    const t = v as View;
    const { start, end } = t.window;
    for (let i = 1; i <= 5; i++) {
      t.setWindow(start + i * 1000, end + i * 1000);
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    }
    const panned = { ...drew };
    t.style.width = `${t.offsetWidth - 40}px`;
    await new Promise((r) => setTimeout(r, 300));
    return { panned, after: drew };
  });
  expect(drew.panned.kept).toBe(0);
  expect(drew.panned.shown).toBeGreaterThanOrEqual(5);
  expect(drew.after.kept, "another width draws both").toBeGreaterThan(0);
});

test("a finger brings the window to where it taps, and scrolls the page from the strip without moving it", async ({ browser }, info) => {
  test.skip(info.project.name !== "chromium", "touch is driven through Chromium's protocol");
  const context = await browser.newContext({ hasTouch: true, viewport: { width: 390, height: 700 } });
  const page = await context.newPage();
  const { view, strip, length } = await open(page, [0.1, 0.2]);
  // The buttons have no room beside the strip here.
  await expect(view.locator(".corner .moves")).toBeVisible();
  const client = await context.newCDPSession(page);
  const swipe = async ([x, y]: [number, number], dx: number, dy: number) => {
    const touch = (type: string, points: { x: number; y: number }[]) => client.send("Input.dispatchTouchEvent", { type: type as "touchStart", touchPoints: points });
    await touch("touchStart", [{ x, y }]);
    for (let i = 1; i <= 8; i++) await touch("touchMove", [{ x: x + (dx * i) / 8, y: y + (dy * i) / 8 }]);
    await touch("touchEnd", []);
  };
  await swipe(await along(strip, 0.7), 0, -60);
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(20);
  await shows(view, length, 0.1, 0.2);
  await page.evaluate(() => scrollTo(0, 0));
  await page.touchscreen.tap(...(await along(strip, 0.7)));
  await shows(view, length, 0.65, 0.75);
  await context.close();
});

test("the strip prints as light as it stands on the screen", async ({ page }) => {
  const { view } = await open(page);
  /** How light it is over the page, 0 to 255, on average. */
  const light = () => view.evaluate((v) => {
    const drawn = v.shadowRoot!.querySelector<HTMLCanvasElement>(".strip canvas")!;
    const { data } = drawn.getContext("2d")!.getImageData(0, 0, drawn.width, drawn.height);
    let sum = 0;
    for (let i = 0; i < data.length; i += 4) sum += (data[i + 1] * data[i + 3]) / 255 + 255 - data[i + 3];
    return sum / (data.length / 4);
  });
  const screen = await light();
  await page.emulateMedia({ media: "print" });
  await page.waitForTimeout(300);
  await settled(view);
  expect(Math.abs((await light()) - screen), `${screen} on the screen`).toBeLessThan(25);
});

test("a persistence view leaves the strip nothing to take hold of", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor&src=fixtures/persistence.bundle.tickwave`);
  const view = page.locator("#v");
  await settled(view);
  await view.evaluate((v) => (v as unknown as { persistence: string }).persistence = (v as unknown as { persistences: { id: string }[] }).persistences[0].id);
  await settled(view);
  const strip = view.getByRole("slider", { name: "Window in the whole capture" });
  const before = await shown(view);
  await page.mouse.click(...(await along(strip, 0.8)));
  // End would move nothing where the window is all there is.
  await strip.press("+");
  await page.waitForTimeout(300);
  expect(await shown(view)).toEqual(before);
  await expect(view.getByRole("button", { name: "Fit the window around each occurrence" })).toBeVisible();
  await expect(view.locator(".flags")).toBeHidden();
});

test("a persistence view's plot has the timeline's edges, and the strip stands on them while it shows and after", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor&src=fixtures/persistence.bundle.tickwave`);
  const view = page.locator("#v");
  await settled(view);
  const show = (which: number | null) =>
    view.evaluate((v, which) => {
      const t = v as unknown as { persistence: string | null; persistences: { id: string }[] };
      t.persistence = which === null ? null : t.persistences[which].id;
      return (v as View).settled();
    }, which);
  const strip = () => view.evaluate((v) => [...v.shadowRoot!.querySelectorAll(".strip, .strip canvas")].map((e) => [e.getBoundingClientRect().left, e.getBoundingClientRect().right].map(Math.round)));
  const [timeline] = await strip();
  await show(0);
  /** The longest line across the persistence view's canvas: a level, over all of its plot. */
  const plot = await view.evaluate((v) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence canvas")!;
    const { left, width } = c.getBoundingClientRect();
    const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
    let best = [0, 0];
    for (let y = 0; y < c.height; y++)
      for (let x = 0, from = 0; x < c.width; x++) {
        if (data[4 * (y * c.width + x) + 3] === 0) from = x + 1;
        else if (x + 1 - from > best[1] - best[0]) best = [from, x + 1];
      }
    return best.map((x) => Math.round(left + (x * width) / c.width));
  });
  expect(plot).toEqual(timeline);
  await expect.poll(strip).toEqual([timeline, timeline]);
  await show(null);
  await expect.poll(strip).toEqual([timeline, timeline]);
});

/** Where on the strip the columns that hold an edge are, CSS px along it: those that differ there
 * from the blank between them and the errors' marks, off the strip's ends, which the piece's outline
 * crosses. */
const busy = (view: Locator) =>
  view.evaluate((v) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".strip canvas")!;
    const { width } = c.getBoundingClientRect();
    const { height } = v.shadowRoot!.querySelector(".strip")!.getBoundingClientRect();
    const scale = c.width / width;
    const row = (y: number) => c.getContext("2d")!.getImageData(0, Math.round(y * scale), c.width, 1).data;
    const [foot, blank] = [row(height - 8), row(height - 7)];
    const at: number[] = [];
    for (let x = 8; x < width - 8; x += 2) {
      const i = 4 * Math.round(x * scale);
      if (Math.abs(foot[i] - blank[i]) > 4) at.push(x);
    }
    return at;
  });

test("bursts on quiet lines stand apart in the strip, as they are, where the view opens whole and where it opens zoomed in", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const src = `${VIEW}?open&editor&src=fixtures/i2c.tickwave`;
  await page.goto(src);
  const view = page.locator("#v");
  await settled(view);
  /** How many bursts there are: stretches of such columns with a blank one on each side. */
  const stretches = async () => (await busy(view)).filter((x, i, all) => x !== all[i - 1] + 2).length;
  // The clock's row has five. Each line's finest overview bucket is an eighth of the capture or
  // more: from those the strip has one, all over it.
  await expect.poll(stretches).toBe(5);
  const whole = await busy(view);
  const width = await view.evaluate((v) => v.shadowRoot!.querySelector(".strip")!.getBoundingClientRect().width);
  await page.goto(`${src}&window=${encodeURIComponent("300 us 310 us")}`);
  await settled(view);
  const { start, end } = await shown(view);
  expect(end - start).toBe(10_000);
  // The outline of the window's piece crosses the columns there.
  const beside = (all: number[]) => all.filter((x) => Math.abs(x / width - (start + end) / 2 / 1_015_001) > 0.02);
  await expect.poll(async () => beside(await busy(view))).toEqual(beside(whole));
  // A view asks for the whole recording before it goes to the window it opens at. In another order
  // its rows begin again there, so the strip has only what it asks for itself.
  await view.evaluate((v) => v.setAttribute("channels", "SDA SCL"));
  await settled(view);
  await expect.poll(async () => beside(await busy(view))).toEqual(beside(whole));
});

test("a bus's activity stays in the strip when a decoder folds its wires away", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor&src=fixtures/i2c.tickwave&wheel=zoom`);
  const view = page.locator("#v");
  await settled(view);
  /** How often the strip changes along a line over its foot, between the ends of its window. */
  const active = () =>
    view.evaluate((v) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".strip canvas")!;
      const { width } = c.getBoundingClientRect();
      const s = c.width / width;
      const strip = v.shadowRoot!.querySelector(".strip")!.getBoundingClientRect().height;
      const y = Math.round((strip - 12) * s);
      const d = c.getContext("2d")!.getImageData(Math.round(20 * s), y, Math.round((width - 40) * s), 1).data;
      let n = 0;
      for (let i = 4; i < d.length; i += 4) if (d[i] !== d[i - 4]) n++;
      return n;
    });
  await expect.poll(active).toBeGreaterThan(50);
  const before = await active();
  await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "i2c"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n'));
  await expect(view.getByRole("button", { name: "The rows of I2C" })).toHaveAttribute("aria-expanded", "false");
  await settled(view);
  // The strip draws after the frame that laid the rows out.
  await page.waitForTimeout(300);
  expect(await active()).toBe(before);
});

test("every error of the capture stands at the strip's foot, over its decoder's row at the whole recording and wherever the window is", async ({ page }) => {
  await page.goto(`${VIEW}?open&editor&src=fixtures/i2c.tickwave&wheel=zoom&style=${encodeURIComponent("--fault-fill: rgb(255, 0, 254)")}`);
  const view = page.locator("#v");
  await settled(view);
  /** The stretches of `canvas` with the fault colour in them, CSS px along it. */
  const marked = (canvas: string) =>
    view.evaluate((v, canvas) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(canvas)!;
      const s = c.width / c.getBoundingClientRect().width;
      const d = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
      const columns = new Set<number>();
      for (let i = 0; i < d.length; i += 4) if (d[i] === 255 && d[i + 1] === 0 && d[i + 2] === 254) columns.add((i / 4) % c.width);
      const runs: [number, number][] = [];
      for (const x of [...columns].sort((a, b) => a - b)) {
        const last = runs.at(-1);
        if (last && x <= last[1] + 1) last[1] = x;
        else runs.push([x, x]);
      }
      return runs.map(([a, b]) => [a / s, (b + 1) / s]);
    }, canvas);
  expect(await marked(".strip canvas")).toEqual([]);
  await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "i2c"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n'));
  await expect.poll(async () => (await marked(".strip canvas")).length).toBe(2);
  await settled(view);
  const errors = await marked(".strip canvas");
  // The row's come with the window's answer, along each transfer it happened to; the strip's from the
  // search, where the error starts.
  const left = await view.evaluate((v) => v.shadowRoot!.querySelector(".strip")!.getBoundingClientRect().x - v.shadowRoot!.querySelector(".drawing")!.getBoundingClientRect().x);
  const own = await marked(".drawing");
  expect(own).toHaveLength(2);
  for (const [i, [a, b]] of errors.entries()) {
    expect(left + b).toBeGreaterThan(own[i][0]);
    expect(left + a).toBeLessThan(own[i][1]);
  }
  const { end } = await shown(view);
  await view.evaluate((v, end) => (v as View).setWindow(0, end / 10), end);
  await settled(view);
  expect(await marked(".drawing")).toEqual([]);
  expect(await marked(".strip canvas")).toEqual(errors);
});
