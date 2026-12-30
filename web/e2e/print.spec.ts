// What a print of the Open page has: the recording's name, the stretch of it and the plot, in the day's
// colours on white and as wide as the paper; of a persistence view, what it is of and its key in words
// over its plot. A browser says `beforeprint` and `afterprint` round a print, which only Chromium does
// from a test, so these are sent as it would.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { fromName } from "./corner.ts";

const RECORDING = "fixtures/decoding.record.tickwave";
/** Persistence views of fixtures/identify-swd.tickwave, `times` of 70 us of it. */
const VIEWS = "fixtures/persistence.annotations.toml";
const A4 = { width: 794, height: 1123 };

test.skip(!existsSync(RECORDING), "needs target/release/tickwave: scripts/generate.ts writes the fixture with it");

async function open(page: Page, query = "", recording = RECORDING): Promise<Locator> {
  await page.goto(`/dist/site/open.html?src=../../${recording}${query}`);
  const view = page.locator("#stage tickwave-view");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot?.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  return view;
}

/** The page as the browser lays it out for the paper; back on the screen, `size` px, with `off`. */
async function onPaper(page: Page): Promise<void> {
  await page.evaluate(() => dispatchEvent(new Event("beforeprint")));
  await page.emulateMedia({ media: "print" });
  await page.setViewportSize(A4);
}

/** The pages a print of the page has, in each layout. */
async function pages(page: Page): Promise<unknown[]> {
  const of = async (landscape: boolean) => (await page.pdf({ format: "A4", landscape })).toString("latin1").match(/\/Type\s*\/Page\b/g)?.length;
  return [await of(false), await of(true)];
}

async function off(page: Page, size: { width: number; height: number }): Promise<void> {
  await page.setViewportSize(size);
  // Left at "screen", a PDF would be of the screen's.
  await page.emulateMedia({ media: null });
  await page.evaluate(() => dispatchEvent(new Event("afterprint")));
}

/** The sheet: how light its ground and its darkest ink are, 0 to 255, and at what share of its width the
 * plot begins, as it was `laid` out so many px wide. */
const sheet = (view: Locator, laid: number) =>
  view.evaluate((v, laid) => {
    const paper = v.shadowRoot!.querySelector<HTMLCanvasElement>("canvas.paper, .paper > canvas")!;
    const { width, height } = paper;
    const { data } = paper.getContext("2d")!.getImageData(0, 0, width, height);
    // The time axis with the rule under it.
    const axis = (28 * width) / laid;
    let [ink, from] = [255, width];
    for (let i = 0; i < data.length; i += 4) {
      ink = Math.min(ink, data[i]);
      if (data[i] < 250 && i < 4 * width * axis) from = Math.min(from, (i / 4) % width);
    }
    return { ground: data[0], ink, plot: from / width };
  }, laid);

for (const [scheme, width] of [["light", 1440], ["dark", 2560], ["dark", 390]] as const) {
  test(`a print from a ${scheme} page ${width} px wide is the name, the stretch and the plot, dark on white, and leaves the page as it was`, async ({ page }) => {
    const size = { width, height: 900 };
    await page.setViewportSize(size);
    await page.emulateMedia({ colorScheme: scheme });
    const view = await open(page, `&window=${encodeURIComponent("377 ms 377.15 ms")}`);
    const drawn = () => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.toDataURL());
    const attributes = () => view.evaluate((v) => [...v.attributes].map((a) => `${a.name}=${a.value}`).filter((a) => a !== "style=").sort());
    await page.mouse.move(0, 0);
    const before = [await drawn(), await attributes()];

    await onPaper(page);
    await expect(page.locator("#paper-name")).toHaveText("decoding.record");
    await expect(page.locator("#paper-stretch")).toHaveText("377.0000 ms to 377.1500 ms, of 523.6 ms");
    for (const gone of ["header", "footer", "#corner-name", "#about"]) await expect(page.locator(gone).first(), gone).toBeHidden();
    for (const gone of [".strip", ".foot", ".add-row", ".drawing"]) await expect(view.locator(gone).first(), gone).toBeHidden();
    // With the browser's backgrounds on, too.
    expect(await page.evaluate(() => getComputedStyle(document.body).backgroundColor)).toBe("rgb(255, 255, 255)");
    const paper = view.locator(".paper");
    const box = (await paper.boundingBox())!;
    expect([Math.round(box.x), Math.round(box.width)]).toEqual([0, A4.width]);
    expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBeLessThanOrEqual(A4.height);
    const { ground, ink, plot } = await sheet(view, Math.min(1000, width));
    expect(ground).toBe(255);
    expect(ink).toBeLessThan(60);
    // Laid out as for a screen 1,000 px wide, whose names take 232 of them; a phone's stand over their rows.
    if (width > 1000) expect(Math.abs(plot - 0.232)).toBeLessThan(0.02);
    else expect(plot).toBeLessThan(0.1);

    await off(page, size);
    await expect(paper).toHaveCount(0);
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    expect(await attributes()).toEqual(before[1]);
    await expect.poll(async () => (await drawn()) === before[0]).toBe(true);
  });
}

test("Print in the recording's sheet prints one page, the plot as it is by then", async ({ page, browserName }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const view = await open(page);
  await page.evaluate(() => void Object.assign(window, { print: () => Object.assign(window, { printed: document.querySelector("#about")!.checkVisibility() }) }));
  await fromName(page, "Print");
  expect(await page.evaluate(() => (window as unknown as { printed: boolean }).printed)).toBe(false);
  await onPaper(page);
  await expect(page.locator("#paper-stretch")).toHaveText("All of it, 523.6 ms");
  // The reader made the window smaller while the browser's dialog was open.
  await off(page, { width: 1100, height: 900 });
  const past = () => view.evaluate((v) => v.shadowRoot!.querySelector(".drawing")!.getBoundingClientRect().right - v.getBoundingClientRect().right);
  await expect.poll(past).toBeLessThanOrEqual(0);
  test.skip(browserName !== "chromium", "only Chromium prints from a test");
  expect(await pages(page)).toEqual([1, 1]);
});

type View = HTMLElement & { settled(): Promise<void> };

/** The ops the page has sent its workers, from here on. */
async function countOps(page: Page): Promise<() => Promise<string[]>> {
  await page.addInitScript(() => {
    const ops: string[] = [];
    (window as unknown as { ops: string[] }).ops = ops;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
      if (m && typeof m === "object" && "op" in m) ops.push(String((m as { op: unknown }).op));
      return (post as (...a: unknown[]) => void).call(this, m, ...rest);
    } as Worker["postMessage"];
  });
  return () => page.evaluate(() => (window as unknown as { ops: string[] }).ops.filter((o) => o.startsWith("persist")));
}

/** The words that canvases are drawn with as the page is made ready for a print, as one line. */
const wordsOnPaper = (page: Page): Promise<string> =>
  page.evaluate(() => {
    const said: string[] = [];
    const { fillText } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest) {
      said.push(text);
      fillText.call(this, text, ...rest);
    };
    dispatchEvent(new Event("beforeprint"));
    CanvasRenderingContext2D.prototype.fillText = fillText;
    return said.join(" ");
  });

/** The picture in the persistence view's canvas `which`, `laid` out so many px wide, of a view `screen` px
 * wide: how dark each pixel of a line is, 0 to 255, for each line, one for those alike that follow each
 * other; -1 about the line through the occurrences. */
const picture = (view: Locator, which: ".persistence > canvas" | ".paper > canvas", laid: number, screen: number) =>
  view.evaluate((v, { which, laid, screen }) => {
    const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(which)!;
    const { width, height } = canvas;
    const on = Object.assign(document.createElement("canvas"), { width, height }).getContext("2d")!;
    on.fillStyle = "#fff";
    on.fillRect(0, 0, width, height);
    on.drawImage(canvas, 0, 0);
    // The names take 232 px, and 10 at the right are free.
    const [from, columns] = [Math.round((232 * width) / laid), (screen - 232 - 10) * devicePixelRatio];
    const line = (y: number) => {
      const { data } = on.getImageData(from, y, columns, 1);
      return Array.from({ length: columns }, (_, x) => 255 - data[4 * x]);
    };
    // Under the axis, and over the line at the foot.
    const [top, foot] = [Math.ceil((30 * width) / laid), height - Math.ceil((4 * width) / laid)];
    const rule = line(top).findIndex((d) => d > 10);
    const lines: number[][] = [];
    for (let y = top; y < foot; y++) {
      const l = line(y).map((d, x) => (Math.abs(x - rule) < 9 ? -1 : d));
      // The top and the bottom of a scale are lighter than any trace.
      const [bare, scale] = [l.every((d) => d <= 0), l.filter((d) => d > 1 && d < 100).length > columns / 2];
      if (!bare && !scale && String(l) !== String(lines.at(-1))) lines.push(l);
    }
    return lines;
  }, { which, laid, screen });

for (const [scheme, width] of [["light", 1440], ["dark", 2560], ["dark", 390]] as const) {
  test(`a print of a persistence view from a ${scheme} page ${width} px wide is its words, its key and its plot, dark on white, and leaves the page as it was`, async ({ page, browserName }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const ops = await countOps(page);
    const size = { width, height: 900 };
    await page.setViewportSize(size);
    await page.emulateMedia({ colorScheme: scheme });
    const view = await open(page, `&annotations=../../${VIEWS}&persistence=times`, "fixtures/identify-swd.tickwave");
    await expect(view.locator(".key .counted").first()).toBeVisible();
    // Its picture, and each part of its key that shows, with its place.
    const drawn = () =>
      view.evaluate((v) => {
        const parts = [...v.shadowRoot!.querySelectorAll(".key, .key *")].filter((e) => e.checkVisibility()).map((e) => [e.textContent, ...Object.values(e.getBoundingClientRect().toJSON())].join(" "));
        return [...parts, v.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence > canvas")!.toDataURL()].join("\n");
      });
    await page.mouse.move(0, 0);
    const before = await drawn();
    if (browserName === "chromium") {
      const folded = await ops();
      expect(await pages(page)).toEqual([1, 1]);
      await view.evaluate((v) => (v as View).settled());
      // The picture it had, neither folded nor shaded again.
      expect(await ops()).toEqual(folded);
      expect(await drawn()).toBe(before);
    }
    // A font comes with the paper, in a window as large as it was.
    await page.evaluate(() => dispatchEvent(new Event("beforeprint")));
    await page.emulateMedia({ media: "print" });
    await page.evaluate(() => document.fonts.dispatchEvent(new Event("loadingdone")));
    await page.emulateMedia({ media: null });
    await page.evaluate(() => dispatchEvent(new Event("afterprint")));
    await expect.poll(async () => (await drawn()) === before).toBe(true);

    await onPaper(page);
    await expect(page.locator("#paper-name")).toHaveText("identify-swd");
    // The part it looks at.
    await expect(page.locator("#paper-stretch")).toHaveText("377.05000 ms to 377.12000 ms, of 523.6 ms");
    const paper = view.locator(".paper");
    await expect(paper.locator(".of > b")).toHaveText("At every rise of SWCLK");
    await expect(paper.locator(".of > span")).toHaveText(["share of 25 occurrences125"]);
    await expect(paper.locator(".of canvas")).toHaveCount(1);
    for (const gone of ["header", "footer", "#corner-name", "#about"]) await expect(page.locator(gone).first(), gone).toBeHidden();
    expect(await view.evaluate((v) => [...v.shadowRoot!.querySelectorAll("button, select, input, a, .persistence, .drawing")].filter((e) => e.checkVisibility()).length)).toBe(0);
    const box = (await paper.boundingBox())!;
    expect([Math.round(box.x), Math.round(box.width)]).toEqual([0, A4.width]);
    expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBeLessThanOrEqual(A4.height);
    const { ground, ink, plot } = await sheet(view, Math.min(1000, width));
    expect(ground).toBe(255);
    expect(ink).toBeLessThan(60);
    if (width > 1000) expect(Math.abs(plot - 0.232)).toBeLessThan(0.02);
    else expect(plot).toBeLessThan(0.1);

    await off(page, size);
    await expect(paper).toHaveCount(0);
    await view.evaluate((v) => (v as View).settled());
    await expect.poll(async () => (await drawn()) === before).toBe(true);
    expect(errors).toEqual([]);
  });
}

for (const [what, size, recording, sidecar, table] of [
  [
    "traces that share a row",
    // So low that the sheet's row is taller than the picture's pixels.
    { width: 2560, height: 480 },
    "overlaid",
    readFileSync("fixtures/overlaid.annotations.toml", "utf8").replace("annotations/1.2", "annotations/1.3"),
    'anchor = "EN:rise"\naround = "-5ms..10ms"\nscale = "shared"\ntraces = [{ channel = "V5" }, { channel = "V3" }]',
  ],
  [
    "a channel traced under two anchors",
    { width: 1440, height: 900 },
    "identify-swd",
    readFileSync(VIEWS, "utf8").split("[[persistence]]")[0],
    'anchor = "SWCLK:rise"\naround = "-1us..3us"\ntraces = [{ channel = "SWCLK" }, { channel = "SWDIO" }, { channel = "SWCLK", anchor = "SWDIO:edge" }]',
  ],
] as const) {
  test(`the sheet of a persistence view has the screen's picture pixel by pixel, and the same one from a dark page: ${what}`, async ({ page }) => {
    await page.route("**/of-its-own.toml", (r) => r.fulfill({ contentType: "text/plain", body: `${sidecar}\n[[persistence]]\nid = "own"\n${table}\n` }));
    let screen: number[][] = [];
    for (const scheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: scheme, media: null });
      await page.setViewportSize(size);
      const view = await open(page, "&annotations=../../fixtures/of-its-own.toml&persistence=own", `fixtures/${recording}.tickwave`);
      await expect(view.locator(".key .counted").first()).toBeVisible();
      await view.evaluate((v) => (v as View).settled());
      // Folded again, so the picture isn't the first it had.
      await view.locator(".plot").focus();
      await page.keyboard.press("+");
      await view.evaluate((v) => (v as View).settled());
      await page.mouse.move(0, 0);
      if (scheme === "light") screen = await picture(view, ".persistence > canvas", size.width, size.width);
      expect(screen.length).toBeGreaterThan(3);
      expect(new Set(screen.map(String)).size, "each line another").toBe(screen.length);
      await onPaper(page);
      const paper = await picture(view, ".paper > canvas", 1000, size.width);
      expect(paper, scheme).toHaveLength(screen.length);
      // Within what a shade is rounded by.
      const off = paper.map((line, y) => Math.max(...line.map((d, x) => (d < 0 || screen[y][x] < 0 ? 0 : Math.abs(d - screen[y][x])))));
      expect(Math.max(...off), `${scheme}: ${off}`).toBeLessThanOrEqual(3);
    }
  });
}

test("a persistence view printed before its picture has come says why there is none, and has it afterwards", async ({ page, browserName }, info) => {
  // Its plot is taller than a sheet on its side.
  const size = { width: 1000, height: 2000 };
  await page.setViewportSize(size);
  const tag = `print-${info.project.name}-${info.repeatEachIndex}-${info.retry}`;
  const src = `fixtures/persistence.bundle.tickwave?by=decode&after=0&stall=3000&tag=${tag}`;
  await page.goto(`/dist/site/open.html?src=${encodeURIComponent(`../../${src}`)}&persistence=clock`);
  const view = page.locator("#stage tickwave-view");
  await expect(view.locator(".persistence .none")).toHaveText("reading the recording");
  expect(await wordsOnPaper(page)).toMatch(/^SWCLK SWDIO .* reading the recording$/);
  await expect(view.locator(".paper > .of")).toHaveText("Both lines about each SWCLK rise, at every rise of SWCLK");
  await off(page, size);
  await page.request.get(`/__up?tag=${tag}`);
  await expect(view.locator(".key .counted").first()).toBeVisible({ timeout: 20_000 });
  await view.evaluate((v) => (v as View).settled());
  if (browserName === "chromium") expect(await pages(page)).toEqual([1, 1]);
  await onPaper(page);
  await expect(view.locator(".paper > .of > span")).toHaveText(/^share of 192,160 occurrences/);
});

test("a persistence view whose picture comes while the page is on paper has its key as if it had come before", async ({ page }, info) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const tag = `meanwhile-${info.project.name}-${info.repeatEachIndex}-${info.retry}`;
  const src = `fixtures/persistence.bundle.tickwave?by=decode&after=0&stall=3000&tag=${tag}`;
  await page.goto(`/dist/site/open.html?src=${encodeURIComponent(`../../${src}`)}&persistence=clock`);
  const view = page.locator("#stage tickwave-view");
  await expect(view.locator(".persistence .none")).toHaveText("reading the recording");
  await page.evaluate(() => dispatchEvent(new Event("beforeprint")));
  await page.emulateMedia({ media: "print" });
  await page.request.get(`/__up?tag=${tag}`);
  await expect(view.locator(".key .counted").first()).toHaveText(/^192,160/, { timeout: 20_000 });
  await page.emulateMedia({ media: null });
  await page.evaluate(() => dispatchEvent(new Event("afterprint")));
  const key = () =>
    view.evaluate((v) => {
      const line = v.shadowRoot!.querySelector(".folds")!;
      return [line, ...line.querySelectorAll(".key > *, .counted")].map((e) => [e.className, e.checkVisibility(), ...Object.values(e.getBoundingClientRect().toJSON())].join(" "));
    });
  await view.evaluate((v) => (v as View).settled());
  const after = await key();
  await page.reload();
  await expect(view.locator(".key .counted").first()).toHaveText(/^192,160/, { timeout: 20_000 });
  await view.evaluate((v) => (v as View).settled());
  expect(after).toEqual(await key());
});

test("a page that is light on paper alone has its views' sheets in those colours", async ({ page }) => {
  const body = `<!doctype html><meta charset="utf-8"><script type="module" src="/dist/tickwave.js"></script>
    <style>:root { --page: #111; --surface: #111; --ink: #eee; } @media print { :root { --page: #fff; --surface: #fff; --ink: #111; } }</style>
    <tickwave-view src="/fixtures/identify-swd.tickwave" open></tickwave-view>
    <tickwave-view src="/fixtures/identify-swd.tickwave" annotations="/fixtures/persistence.annotations.toml" persistence="times" open></tickwave-view>`;
  await page.route("**/e2e/pages/print.html", (r) => r.fulfill({ contentType: "text/html", body }));
  await page.goto("/e2e/pages/print.html");
  const views = await page.locator("tickwave-view").all();
  for (const view of views) await view.evaluate((v) => (v as View).settled());
  await expect(views[1].locator(".key .counted")).toBeVisible();
  await onPaper(page);
  for (const view of views) {
    await expect.poll(async () => (await sheet(view, 1000)).ground).toBeGreaterThan(250);
    expect((await sheet(view, 1000)).ink).toBeLessThan(60);
    await expect(view.locator(".paper")).toHaveCount(1);
  }
});
