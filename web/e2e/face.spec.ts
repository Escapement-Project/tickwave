// What tickwave does while a page's face turns, on e2e/pages/face.html: the project's switch, which
// changes the face under a cover, beside a chart and an open view.

import { test, expect, type Page } from "@playwright/test";

/** One frame while the face turns: the face on <html>, how opaque the cover is (-1 with none up),
 * and what tickwave shows. Each is read after the frame's drawings, at the frame's animation time. */
interface Frame {
  readonly face: string;
  readonly cover: number;
  readonly ring: string;
  readonly line: string;
  readonly panel: string;
  readonly canvas: number;
  readonly rebuilds: number;
}

async function ready(page: Page): Promise<void> {
  await page.goto("/e2e/pages/face.html");
  await expect(page.locator("#c svg .tw-pt").first()).toBeAttached({ timeout: 20_000 });
  await page.locator("#v").evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
  await expect(page.locator("#faces.ready")).toBeAttached();
  // The chart's first sweep has played: nothing redraws for half a second.
  await page.evaluate(
    () =>
      new Promise<void>((done) => {
        let timer = setTimeout(done, 500);
        new MutationObserver(() => {
          clearTimeout(timer);
          timer = setTimeout(done, 500);
        }).observe(document.querySelector("#c svg")!, { childList: true, subtree: true });
      }),
  );
}

/** Clicks the switch and records what shows just before it acts, then every frame until the face has
 * turned and the cover gone, and for 200 ms more. */
async function turn(page: Page): Promise<Frame[]> {
  await page.evaluate(() => {
    const w = window as unknown as { frames: Frame[] };
    w.frames = [];
    const svg = document.querySelector("#c svg")!;
    let rebuilds = 0;
    new MutationObserver(() => rebuilds++).observe(svg, { childList: true, subtree: true });
    const view = document.querySelector("#v")!.shadowRoot!;
    const canvas = view.querySelector<HTMLCanvasElement>(".drawing")!;
    const ctx = canvas.getContext("2d")!;
    const pixels = () => {
      const d = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
      let h = 0;
      for (let i = 0; i < d.length; i += 4 * 53) h = (h * 31 + d[i] + d[i + 1] * 7 + d[i + 2] * 13 + d[i + 3]) | 0;
      return h;
    };
    const style = (sel: Element | null, prop: "stroke" | "backgroundColor") => (sel ? getComputedStyle(sel)[prop] : "");
    const snap = (): Frame => {
      const wash = document.querySelector(".face-cover > i");
      return {
        face: document.documentElement.dataset.face ?? "",
        cover: wash ? Number(getComputedStyle(wash).opacity) : -1,
        ring: style(svg.querySelector(".tw-pt"), "stroke"),
        line: style(svg.querySelector(".tw-series path"), "stroke"),
        panel: style(view.querySelector(".viewer"), "backgroundColor"),
        canvas: pixels(),
        rebuilds,
      };
    };
    const read = () => {
      if (w.frames.length > 0) w.frames.push(snap());
      requestAnimationFrame(later);
    };
    // After the frame's callbacks, where its drawings are done: its animation time holds until the next.
    const later = () => setTimeout(read, 0);
    requestAnimationFrame(later);
    // At the switch itself a capturing listener runs first, before the switch's own.
    document.getElementById("faces")!.addEventListener(
      "click",
      () => w.frames.push(snap()),
      { capture: true },
    );
  });
  await page.click("#faces");
  await page.waitForFunction(() => {
    const last = (window as unknown as { frames: Frame[] }).frames.at(-1)!;
    return last.face === "night" && last.cover === -1;
  });
  await page.waitForTimeout(200);
  return page.evaluate(() => (window as unknown as { frames: Frame[] }).frames);
}

const KEYS = ["ring", "line", "panel", "canvas"] as const;
/** The frames at which `key` shows something other than the frame before. */
const changes = (frames: Frame[], key: (typeof KEYS)[number]) => frames.flatMap((f, i) => (i > 0 && f[key] !== frames[i - 1][key] ? [i] : []));

test("under the switch's cover, a chart and a view each turn once, while the cover is full", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "no-preference" });
  await ready(page);
  const frames = await turn(page);
  expect(frames[0].face).toBe("");
  expect(frames.at(-1)!.face).toBe("night");
  // The chart's colours are the page's CSS: nothing is redrawn.
  expect(frames.at(-1)!.rebuilds).toBe(0);
  const turned = frames.findIndex((f) => f.face === "night");
  for (const key of KEYS) {
    // Old, then new: one change, no colour in between, and never back.
    const at = changes(frames, key);
    expect(at, key).toHaveLength(1);
    expect(frames[at[0]].cover, `${key}: the cover when it turns`).toBe(1);
    // In the frame the face changes, or for the canvas, the one after at most.
    expect(at[0] - turned, key).toBeGreaterThanOrEqual(0);
    expect(at[0] - turned, key).toBeLessThanOrEqual(1);
  }
  // The cover has lifted and gone.
  expect(frames.at(-1)!.cover).toBe(-1);
});

test("without motion, the page, the chart and the view turn at once, with no cover", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
  await ready(page);
  const frames = await turn(page);
  expect(frames.at(-1)!.rebuilds).toBe(0);
  // From the first frame after the click, each shows the night face.
  expect(frames.slice(1).every((f) => f.face === "night" && f.cover === -1)).toBe(true);
  for (const key of KEYS) expect(changes(frames, key), key).toEqual([1]);
});

test("a dark page prints its plots in the page's light colours, whole, and shows them as before afterwards", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium prints from a test");
  await page.setViewportSize({ width: 1280, height: 300 });
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "no-preference" });
  // Colours of the browser's own, which it turns light for a print. The inset is under the window's
  // foot, so its trace hasn't swept in.
  const body = `<!doctype html><meta charset="utf-8"><meta name="color-scheme" content="light dark"><script type="module" src="/dist/tickwave.js"></script>
    <tickwave-view src="/fixtures/identify-swd.tickwave" open></tickwave-view>
    <tickwave-view src="/fixtures/identify-swd.tickwave" annotations="/fixtures/persistence.annotations.toml" persistence="times" open></tickwave-view><div style="height: 400px"></div>
    <tickwave-inset src="/fixtures/identify-swd.tickwave" annotations="/fixtures/identify-swd.annotations.toml" annotation="dpidr-read"></tickwave-inset>`;
  await page.route("**/e2e/pages/print.html", (r) => r.fulfill({ contentType: "text/html", body }));
  await page.goto("/e2e/pages/print.html");
  for (const view of await page.locator("tickwave-view").all()) await view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
  await expect(page.locator("tickwave-view .key .counted")).toBeVisible();
  await expect(page.locator("tickwave-inset .measure")).toContainText("SWCLK");
  await page.evaluate(() => {
    // How light the ink of each canvas is, whether it covers its background, and how far it runs past
    // its element's right.
    const read = () =>
      ["tickwave-view", "tickwave-view[persistence]", "tickwave-inset"].map((name) => {
        const element = document.querySelector(name)!;
        const root = element.shadowRoot!;
        // A view has a canvas of its own for paper.
        const canvas = ["canvas.paper, .paper > canvas", ".persistence > canvas", ".drawing, .frame > canvas"].map((c) => root.querySelector<HTMLCanvasElement>(c)).find((c) => c)!;
        const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
        let [ink, inked] = [0, 0];
        for (let i = 0; i < data.length; i += 4) {
          // The traces' own colour is the furthest from the middle; a filled background is the corner's.
          if (data[i + 3] !== 255 || data[i] === (data[3] === 255 ? data[0] : -1)) continue;
          if (inked === 0 || Math.abs(data[i] - 128) > Math.abs(ink - 128)) ink = data[i];
          inked++;
        }
        const over = canvas.getBoundingClientRect().right - element.getBoundingClientRect().right;
        return { name, ink: inked === 0 ? "none" : ink < 128 ? "dark" : "light", behind: data[3] === 0 ? "clear" : data[0] < 128 ? "dark" : "light", whole: over < 1 };
      });
    const w = window as unknown as { read: typeof read; printed: ReturnType<typeof read> };
    w.read = read;
    matchMedia("print").addEventListener("change", (e) => {
      if (e.matches) w.printed = read();
    });
  });
  await page.pdf();
  const each = (what: object) => ["tickwave-view", "tickwave-view[persistence]", "tickwave-inset"].map((name) => ({ name, ...what }));
  expect(await page.evaluate(() => (window as unknown as { printed: unknown }).printed)).toEqual(each({ ink: "dark", behind: "light", whole: true }));
  await expect.poll(() => page.evaluate(() => (window as unknown as { read(): unknown }).read())).toEqual(each({ ink: "light", behind: "clear", whole: true }));
});

test("an inset's persistence view prints from a dark page as it does from a light one", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium prints from a test");
  const body = `<!doctype html><meta charset="utf-8"><meta name="color-scheme" content="light dark"><script type="module" src="/dist/tickwave.js"></script>
    <tickwave-inset src="/fixtures/persistence-analog.bundle.tickwave" persistence="rails"></tickwave-inset>`;
  await page.route("**/e2e/pages/print.html", (r) => r.fulfill({ contentType: "text/html", body }));
  const inset = page.locator("tickwave-inset");
  const printed: number[][] = [];
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    await page.goto("/e2e/pages/print.html");
    await expect(inset.locator(".key .counted").first()).toBeVisible();
    await inset.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
    await inset.evaluate((v) => {
      // Each pixel over white, as the paper is.
      const read = () => {
        const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".persistence > canvas")!;
        const on = Object.assign(document.createElement("canvas"), { width: canvas.width, height: canvas.height }).getContext("2d")!;
        on.fillStyle = "#fff";
        on.fillRect(0, 0, canvas.width, canvas.height);
        on.drawImage(canvas, 0, 0);
        return [...on.getImageData(0, 0, canvas.width, canvas.height).data];
      };
      matchMedia("print").addEventListener("change", (e) => {
        if (e.matches) Object.assign(window, { printed: read() });
      });
    });
    await page.pdf();
    printed.push(await page.evaluate(() => (window as unknown as { printed: number[] }).printed));
  }
  const [light, dark] = printed;
  expect(dark).toHaveLength(light.length);
  // Within what a shade is rounded by.
  expect(light.filter((v, i) => Math.abs(v - dark[i]) > 3)).toHaveLength(0);
});
