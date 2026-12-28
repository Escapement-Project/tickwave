// A view's rows as one list: a decoder folded over its wires, the grips that move the rows, what
// each reads, an analog row's scale, the time axis kept in sight, and what an article shows of a
// cited item. On e2e/pages/view.html, whose view stands in an article unless its wheel zooms.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import { readingOf, rowMiddle, rowNames, unfold } from "./rows.ts";

const VIEW = "/e2e/pages/view.html";
/** An SPI bus on SCK, CS, IO0 and IO1, with IO2 and IO3 beside it. */
const SPI = "fixtures/spi.tickwave";
/** SWD, its sessions, and a clock on SWCLK. */
const SESSIONS = "fixtures/sessions.bundle.tickwave";
const RECORD = "fixtures/decoding.record.tickwave";
/** A bus on which nobody answers at 0x2C, and a byte after that is refused. */
const I2C = "fixtures/i2c.tickwave";
const READ = { start: 377_000_000, end: 377_150_000 };

test.skip(![SPI, SESSIONS, RECORD, I2C].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());

async function open(page: Page, query: string): Promise<Locator> {
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
  await settled(view);
  return view;
}

/** The SPI bus decoded, and a clock found on IO3; what the view tells of its decoders counted. */
async function openBus(page: Page, query = "wheel=zoom"): Promise<Locator> {
  const view = await open(page, `src=${SPI}&${query}`);
  await view.evaluate((v) => {
    const spi = '[[decode]]\nid = "spi"\ndecoder = "spi"\nversion = 1\ninputs = { SCK = "SCK", CS = "CS", MOSI = "IO0", MISO = "IO1" }\n';
    const clock = '[[decode]]\nid = "clock"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "IO3" }\n';
    (v as unknown as { recipe: string }).recipe = `${spi}\n${clock}`;
  });
  await expect.poll(() => rowNames(view)).toContainEqual(expect.stringMatching(/^IO3 clock|^Clock/));
  await settled(view);
  await view.evaluate((v) => {
    const w = window as unknown as { told: number };
    w.told = 0;
    for (const e of ["tickwave-recipe", "tickwave-decode"]) v.addEventListener(e, () => w.told++);
  });
  return view;
}

const told = (page: Page) => page.evaluate(() => (window as unknown as { told: number }).told);
const fold = (view: Locator, name: string) => view.getByRole("button", { name: `The rows of ${name}`, exact: true });
const grip = (view: Locator, name: string) => view.getByRole("button", { name: `Move ${name}`, exact: true });
/** Where the plot's box begins on screen. */
const plotTop = (view: Locator) => view.evaluate((v) => v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect().top);

/** How far the darkest pixel of the name at `middle` is from the page's ground, out of 255. */
const inkOf = (view: Locator, middle: number) =>
  view.evaluate((v, middle) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>("canvas.drawing")!;
    const s = c.width / c.getBoundingClientRect().width;
    const d = c.getContext("2d")!.getImageData(Math.round(32 * s), Math.round((middle - 8) * s), Math.round(60 * s), Math.round(16 * s)).data;
    let most = 0;
    for (let i = 0; i < d.length; i += 4) most = Math.max(most, ((255 - d[i]) * d[i + 3]) / 255);
    return most;
  }, middle);

const SHUT = ["SPI, SCK CS IO0 IO1", "IO2", "Clock, IO3"];

test("a decoder's wires stand in its row until its chevron opens it, which moves no row over it, and shuts it as it was", async ({ page }) => {
  const view = await openBus(page);
  expect(await rowNames(view)).toEqual(SHUT);
  const before = await rowMiddle(view, "IO2");
  await fold(view, "Clock").click();
  await expect(fold(view, "Clock")).toHaveAttribute("aria-expanded", "true");
  const open = await rowNames(view);
  expect(open.slice(0, 2)).toEqual(SHUT.slice(0, 2));
  expect(open).toContain("IO3");
  expect(open.length).toBeGreaterThan(SHUT.length);
  expect(await rowMiddle(view, "IO2")).toBe(before);
  await fold(view, "Clock").click();
  expect(await rowNames(view)).toEqual(SHUT);
  expect(await told(page)).toBe(0);
});

test("in an article a decoder's wires have rows with it shut, and its chevron opens the rest", async ({ page }) => {
  const view = await openBus(page, "");
  expect(await rowNames(view)).toEqual(["SCK", "CS", "IO0", "IO1", "SPI", "IO2", "IO3", "Clock"]);
  await unfold(view, "SPI");
  await expect.poll(async () => (await rowNames(view)).length).toBeGreaterThan(8);
  expect((await rowNames(view)).slice(0, 4)).toEqual(["SCK", "CS", "IO0", "IO1"]);
});

test("a grip's keys and a drag move a decoder with its wires among the channels, telling the page of no change; Escape puts a drag back", async ({ page }) => {
  const view = await openBus(page);
  await grip(view, "Clock").focus();
  await page.keyboard.press("ArrowUp");
  await expect.poll(() => rowNames(view)).toEqual([SHUT[0], SHUT[2], SHUT[1]]);
  await expect(grip(view, "Clock")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect.poll(() => rowNames(view)).toEqual([SHUT[2], SHUT[0], SHUT[1]]);
  // Its wire opens under it, where it stands now.
  await unfold(view, "Clock");
  expect((await rowNames(view)).indexOf("IO3")).toBeLessThan((await rowNames(view)).indexOf(SHUT[0]));
  await fold(view, "Clock").click();
  // A drag shows the order it would leave, and Escape the one it began with.
  const ink = async (name: string) => inkOf(view, await rowMiddle(view, name));
  const drag = async () => {
    const g = (await grip(view, "Clock").boundingBox())!;
    await page.mouse.move(g.x + g.width / 2, g.y + g.height / 2);
    await page.mouse.down();
    await page.mouse.move(g.x + g.width / 2, (await plotTop(view)) + (await rowMiddle(view, "IO2")) + 12, { steps: 6 });
    await expect.poll(() => rowNames(view)).toEqual(SHUT);
    // What is dragged is faded, and nothing else.
    await expect.poll(() => ink("Clock")).toBeLessThan(150);
    expect(await ink("SPI")).toBeGreaterThan(220);
  };
  await drag();
  await page.keyboard.press("Escape");
  await expect.poll(() => rowNames(view)).toEqual([SHUT[2], SHUT[0], SHUT[1]]);
  await page.mouse.up();
  await settled(view);
  expect(await rowNames(view)).toEqual([SHUT[2], SHUT[0], SHUT[1]]);
  await drag();
  await page.mouse.up();
  await settled(view);
  expect(await rowNames(view)).toEqual(SHUT);
  await expect.poll(() => ink("Clock")).toBeGreaterThan(220);
  expect(await told(page)).toBe(0);
  // Other channels from the page are in the page's order.
  await grip(view, "Clock").focus();
  await page.keyboard.press("ArrowUp");
  await view.evaluate((v) => v.setAttribute("channels", "IO2 SCK CS IO0 IO1 IO3"));
  await expect.poll(() => rowNames(view)).toEqual([SHUT[1], SHUT[0], SHUT[2]]);
});

test("a grip the browser gives no focus when pressed, as Safari doesn't a button, takes it itself, so Escape reaches it, and the page sees that key taken", async ({ page }) => {
  const view = await openBus(page);
  await view.evaluate((v) => v.shadowRoot!.addEventListener("mousedown", (e) => (e.target as Element).closest(".row-grip") && e.preventDefault(), { capture: true }));
  await page.evaluate(() => {
    const w = window as unknown as { escapes: boolean[] };
    w.escapes = [];
    document.addEventListener("keydown", (e) => e.key === "Escape" && w.escapes.push(e.defaultPrevented));
  });
  const g = (await grip(view, "Clock").boundingBox())!;
  await page.mouse.move(g.x + g.width / 2, g.y + g.height / 2);
  await page.mouse.down();
  await page.mouse.move(g.x + g.width / 2, (await plotTop(view)) + (await rowMiddle(view, "SPI")) - 12, { steps: 6 });
  await expect.poll(() => rowNames(view)).toEqual([SHUT[2], SHUT[0], SHUT[1]]);
  await expect(grip(view, "Clock")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect.poll(() => rowNames(view)).toEqual(SHUT);
  expect(await page.evaluate(() => (window as unknown as { escapes: boolean[] }).escapes)).toEqual([true]);
  await page.mouse.up();
});

test("a grip with nothing to move among is not there", async ({ page }) => {
  const view = await open(page, `src=${SESSIONS}&wheel=zoom&window=${READ.start}%20${READ.end}`);
  await expect(grip(view, "SWCLK")).toBeHidden();
});

test("rows slide to a new order over a few frames, quick at first; at once where the reader asks for less motion", async ({ page }) => {
  const view = await openBus(page);
  // The page's clock goes 16 ms a frame, so that the slide takes as many frames on any machine, and
  // no draw counts as slow, which would make it jump.
  await page.evaluate(() => {
    let now = performance.now();
    performance.now = () => now;
    const frame = () => {
      now += 16;
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  const watch = () =>
    view.evaluate((v) => {
      const w = window as unknown as { tops: number[] };
      const tops: number[] = (w.tops = []);
      const box = v.shadowRoot!.querySelector<HTMLElement>('.row-grip[aria-label="Move Clock"]')!.parentElement!;
      const frame = () => {
        const top = parseFloat(box.style.top);
        if (tops.at(-1) !== top) tops.push(top);
        if (w.tops === tops) requestAnimationFrame(frame);
      };
      frame();
    });
  const tops = () => page.evaluate(() => (window as unknown as { tops: number[] }).tops);
  const last = async () => (await tops()).at(-1)!;
  const [from, to] = [await rowMiddle(view, "Clock"), await rowMiddle(view, "IO2")];
  await watch();
  await grip(view, "Clock").focus();
  await page.keyboard.press("ArrowUp");
  // There, on a whole pixel, as each way there is not.
  await expect.poll(async () => Math.abs((await last()) - to) < 12 && Number.isInteger(await last())).toBe(true);
  await settled(view);
  const slid = await tops();
  expect(slid.length, JSON.stringify(slid)).toBeGreaterThan(3);
  for (let i = 1; i < slid.length; i++) expect(slid[i], JSON.stringify(slid)).toBeLessThan(slid[i - 1]);
  // Quick at first: halfway through its steps less than a third of the way is left.
  const left = (t: number) => (t - slid.at(-1)!) / (slid[0] - slid.at(-1)!);
  expect(left(slid[Math.floor(slid.length / 2)]), JSON.stringify(slid)).toBeLessThan(1 / 3);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await watch();
  await page.keyboard.press("ArrowDown");
  await expect.poll(last).toBe(from);
  expect(await tops()).toEqual([slid.at(-1), from]);
});

test("each row reads at the pointer, a channel its level and a decoder its item, and at the selected item while the pointer is elsewhere", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&wheel=zoom&window=${READ.start}%20${READ.end}`);
  await unfold(view, "SWD");
  await settled(view);
  const all = async () => Promise.all(["SWCLK", "SWDIO", "SWD"].map((n) => readingOf(view, n)));
  expect(await all()).toEqual(["", "", ""]);
  // In the read's data, over another row than those that read.
  const x = await view.evaluate((v, t) => {
    const r = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.getBoundingClientRect();
    const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(r.x + x);
    const [a, b] = [tickAt(r.width * 0.5), tickAt(r.width * 0.75)];
    return r.x + r.width * (0.5 + (0.25 * (t - a)) / (b - a));
  }, 377_120_000);
  await page.mouse.move(x, (await plotTop(view)) + (await rowMiddle(view, "SWDIO")));
  await expect.poll(() => readingOf(view, "SWD")).toContain("Read DP 0x00");
  expect(["low", "high"]).toContain(await readingOf(view, "SWDIO"));
  await page.mouse.move(1, 1);
  await expect.poll(all).toEqual(["", "", ""]);
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "wire/transfer/377095057"));
  await expect.poll(() => readingOf(view, "SWD")).toContain("Read DP 0x00");
  expect(["low", "high"]).toContain(await readingOf(view, "SWCLK"));
});

test("a name its column can't hold is cut, clear of a figure beside it, with the whole of it on hover", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { names: { text: string; end: number }[] };
    w.names = [];
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
      if (text.startsWith("T")) w.names.push({ text, end: rest[0] + this.measureText(text).width });
      return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
    };
  });
  const view = await open(page, "src=fixtures/identify-swd.tickwave&wheel=zoom");
  const whole = "The clock of the debug port, from the probe";
  await view.evaluate((v, name) => void ((v as unknown as { names: object }).names = { SWCLK: name }), whole);
  const drawn = () => page.evaluate(() => (window as unknown as { names: { text: string; end: number }[] }).names.at(-1) ?? { text: "", end: 0 });
  await expect.poll(async () => (await drawn()).text).toMatch(/^T.*…$/);
  const middle = await rowMiddle(view, whole);
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.6, box.y + middle);
  await expect.poll(() => readingOf(view, whole)).toMatch(/^(low|high)$/);
  const reading = (await view.locator(".row-reading").filter({ hasText: /low|high/ }).first().boundingBox())!;
  await expect.poll(async () => (await drawn()).end).toBeLessThanOrEqual(reading.x - box.x - 8);
  // The figure is whole.
  const fits = await view.evaluate((v) => [...v.shadowRoot!.querySelectorAll<HTMLElement>(".row-reading")].every((r) => r.scrollWidth <= r.clientWidth + 1));
  expect(fits).toBe(true);
});

test("a press on an analog row's scale fits the row to the window, and the next goes back; the view moving leaves the scale as it is", async ({ page }) => {
  const view = await open(page, "src=fixtures/energy.tickwave&wheel=zoom");
  const scale = view.locator(".scale").first();
  // Its name gives the two values it labels.
  const labels = async () => /, (.+? to .+?)\.(?: |$)/.exec((await scale.getAttribute("aria-label"))!)![1];
  const whole = await labels();
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(1_000_000, 1_020_000));
  await settled(view);
  expect(await labels()).toBe(whole);
  await scale.click();
  await expect.poll(labels).not.toBe(whole);
  await scale.click();
  await expect.poll(labels).toBe(whole);
});

test.describe("of more rows than it is high", () => {
  /** A canvas's ink in its first `height` CSS pixels, and where the canvas begins on screen. */
  const head = (view: Locator) =>
    view.evaluate((v) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".kept-axis canvas");
      if (!c || c.getClientRects().length === 0) return null;
      const d = c.getContext("2d")!.getImageData(0, 0, c.width, Math.round((24 * c.width) / c.getBoundingClientRect().width)).data;
      let ink = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i] > 100) ink++;
      return { top: c.getBoundingClientRect().top, ink };
    });
  const box = (view: Locator) => view.evaluate((v) => {
    const s = v.shadowRoot!.querySelector(".scroll")!;
    return { top: s.getBoundingClientRect().top, high: s.scrollHeight - s.clientHeight, open: v.shadowRoot!.querySelector<HTMLElement>(".viewer")!.offsetHeight };
  });

  test("an article's view is 540 px high and scrolls its rows, the time axis staying over them", async ({ page }) => {
    const view = await open(page, "src=fixtures/octal.tickwave");
    // Rows the reader makes taller than the view.
    for (let i = 0; i < 4; i++) {
      await view.locator(".row-handle").nth(i).focus();
      await page.keyboard.press("End");
    }
    await settled(view);
    const { high, open: tall } = await box(view);
    expect(high).toBeGreaterThan(50);
    expect(tall).toBeGreaterThan(520);
    expect(tall).toBeLessThanOrEqual(540);
    const page0 = await page.evaluate(() => scrollY);
    await view.evaluate((v) => (v.shadowRoot!.querySelector(".scroll")!.scrollTop = 50));
    await expect.poll(async () => (await head(view))?.ink ?? 0).toBeGreaterThan(100);
    expect((await head(view))!.top).toBeCloseTo((await box(view)).top, 0);
    expect(await page.evaluate(() => scrollY)).toBe(page0);
  });

  test("one whose wheel zooms is as high as its rows, and its axis stays in sight as the page scrolls", async ({ page }) => {
    await page.setViewportSize({ width: 1000, height: 420 });
    const view = await open(page, "src=fixtures/octal.tickwave&wheel=zoom");
    expect((await box(view)).high).toBe(0);
    await page.evaluate((y) => scrollTo(0, scrollY + y), (await plotTop(view)) + 60);
    await expect.poll(async () => (await head(view))?.ink ?? 0).toBeGreaterThan(100);
    // The toolbar, the strip and the axis under each other, from the window's top.
    const over = (await view.locator(".over").boundingBox())!;
    expect(over.y).toBeGreaterThanOrEqual(0);
    expect(over.y).toBeLessThan(60);
    expect((await head(view))!.top).toBeCloseTo(over.y + over.height, 0);
  });
});

test.describe("a cited item", () => {
  const CITED = ["SWCLK", "SWDIO", "SWD, transfers", "bits"];
  const TRANSFER = "swd/transfer/377095057";
  const reveal = (view: Locator, id: string) => view.evaluate((v, id) => (v as unknown as { reveal(id: string): Promise<void> }).reveal(id), id);

  test("in an article shows its row, its bits and the wires its decoder reads, and one line for the rest, which opens them and shuts them again", async ({ page }) => {
    const view = await open(page, `src=${SESSIONS}`);
    await reveal(view, TRANSFER);
    await settled(view);
    await expect.poll(() => rowNames(view)).toHaveLength(CITED.length + 1);
    const shut = await rowNames(view);
    expect(shut.slice(0, 2)).toEqual(CITED.slice(0, 2));
    expect(shut[2]).toMatch(/^SWD\b/);
    expect(shut[3]).toBe("bits");
    expect(shut[4]).toMatch(/^1 more, /);
    const scrolled = await page.evaluate(() => scrollY);
    await view.getByRole("button", { name: "1 more", exact: true }).click();
    await expect.poll(async () => (await rowNames(view)).length).toBeGreaterThan(shut.length);
    expect((await rowNames(view)).at(-1)).toBe("Fewer");
    expect(await page.evaluate(() => scrollY)).toBe(scrolled);
    await view.getByRole("button", { name: "Fewer", exact: true }).click();
    await expect.poll(() => rowNames(view)).toEqual(shut);
  });

  test("keeps its row where it is on screen as the rest opens over it, and as that shuts", async ({ page }) => {
    await page.setViewportSize({ width: 1000, height: 480 });
    const view = await open(page, `src=${SESSIONS}`);
    await reveal(view, "sessions/session/377095057");
    await settled(view);
    await expect.poll(async () => (await rowNames(view)).at(-1)).toMatch(/ more, SWD/);
    const at = async () => (await plotTop(view)) + (await rowMiddle(view, "SWD sessions"));
    const [on, from] = [await at(), await rowMiddle(view, "SWD sessions")];
    // Pressed where it is: a mouse would have the rows scrolled to it first.
    const press = (name: RegExp | string) => view.getByRole("button", { name, exact: true }).evaluate((b) => (b as HTMLElement).click());
    await press(/ more$/);
    await expect.poll(() => rowMiddle(view, "SWD sessions")).toBeGreaterThan(from + 20);
    await expect.poll(at).toBeCloseTo(on, 0);
    await press("Fewer");
    await expect.poll(() => rowMiddle(view, "SWD sessions")).toBe(from);
    await expect.poll(at).toBeCloseTo(on, 0);
  });

  test("where the wheel zooms leaves the rows as they are", async ({ page }) => {
    const view = await open(page, `src=${SESSIONS}&wheel=zoom`);
    const before = await rowNames(view);
    await reveal(view, TRANSFER);
    await settled(view);
    expect(await rowNames(view)).toEqual(before);
  });
});

test("under 640 px a name stands over its row, and the trace takes the width", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const view = await openBus(page);
  // Where the window begins, from the plot box's left.
  const plotLeft = () =>
    view.evaluate((v) => {
      const e = v as unknown as { tickAt(x: number): number; window: { start: number } };
      const r = v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect();
      const [a, b] = [e.tickAt(r.left + r.width / 2), e.tickAt(r.right)];
      return r.width / 2 - ((a - e.window.start) / (b - a)) * (r.width / 2);
    });
  const apart = async () => (await rowMiddle(view, "IO2")) - (await rowMiddle(view, "SPI"));
  expect(await rowNames(view)).toEqual(SHUT);
  expect(await plotLeft()).toBeCloseTo(10, 0);
  const over = await apart();
  await page.setViewportSize({ width: 1000, height: 844 });
  await settled(view);
  await expect.poll(async () => Math.round(await plotLeft())).toBe(232);
  expect(await apart()).toBeLessThan(over - 15);
});

test("a bus that nobody answered says so in its shut row and beside its name, and nothing does where all went well", async ({ page }) => {
  const view = await open(page, `src=${I2C}&wheel=zoom&style=${encodeURIComponent("--fault-fill: rgb(255, 0, 254)")}`);
  await view.evaluate((v) => void ((v as unknown as { recipe: string }).recipe = '[[decode]]\nid = "i2c"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n'));
  await expect.poll(() => rowNames(view)).toEqual(["I2C, SCL SDA"]);
  await settled(view);
  /** The stretches of the row's foot in the fault colour, CSS px from the plot's left edge. */
  const middle = await rowMiddle(view, "I2C, SCL SDA");
  const marked = () =>
    view.evaluate((v, middle) => {
      const c = v.shadowRoot!.querySelector<HTMLCanvasElement>("canvas.drawing")!;
      const s = c.width / c.getBoundingClientRect().width;
      const [h, w] = [Math.round(40 * s), c.width];
      const d = c.getContext("2d")!.getImageData(0, Math.round((middle - 20) * s), w, h).data;
      const at = (x: number) => Array.from({ length: h }, (_, y) => 4 * (y * w + x)).some((i) => d[i] === 255 && d[i + 1] === 0 && d[i + 2] === 254);
      const out: [number, number][] = [];
      for (let x = 0; x < w; x++) {
        const last = out.at(-1);
        if (!at(x)) continue;
        if (last && last[1] === x / s) last[1] = (x + 1) / s;
        else out.push([x / s, (x + 1) / s]);
      }
      return out;
    }, middle);
  await expect.poll(async () => (await marked()).length).toBe(2);
  const [nobody, refused] = await marked();
  const box = (await view.locator(".plot").boundingBox())!;
  const over = (x: number) => page.mouse.move(box.x + x, box.y + middle);
  const reading = () => readingOf(view, "I2C, SCL SDA");
  await over((nobody[0] + nobody[1]) / 2);
  await expect.poll(reading).toMatch(/^No answer/);
  await over((refused[0] + refused[1]) / 2);
  await expect.poll(reading).toMatch(/refused/i);
  // The sensor's read, before either.
  await over(nobody[0] - 80);
  await expect.poll(reading).toMatch(/^Read 0x48/);
  await page.mouse.move(1, 1);
  const ticks = await view.evaluate((v, xs) => xs.map((x) => (v as unknown as { tickAt(x: number): number }).tickAt(x)), nobody.map((x) => box.x + x));
  await view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a - (b - a) / 2, b + (b - a) / 2), ticks);
  await settled(view);
  await expect.poll(async () => (await marked()).length).toBe(1);
});
