// The PNG `tickwave render` writes, against the SVG it writes beside it as a browser draws that as
// an image: what a page's reader sees of the SVG. scripts/generate.ts writes both of the synthetic
// energy capture, of the SWD fixture decoded and of a persistence view of the committed SWD
// recording, with target/release/tickwave; each PNG by day and by night, and the SVG drawn on the
// face the page asks for. The persistence view's shade is a raster the SVG masks its traces'
// colours with, so it is held in Firefox too.

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";

const fixtures = resolve(import.meta.dirname, "../fixtures");
const CASES = ["render-energy", "render-swd"];
const FOLD = "render-persistence";
const FILES = [...CASES, FOLD].flatMap((n) => [`${n}.svg`, `${n}-day.png`, `${n}-night.png`]);

test.skip(!FILES.every((f) => existsSync(resolve(fixtures, f))), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

/** The two images drawn into canvases the PNG's size, and how far apart: the largest difference in
 * a channel, the share of pixels a channel of which differs by more than `by`, and the largest
 * difference inside `rects`, each [x, y, width, height] in the PNG's pixels. The SVG is drawn until
 * two draws a frame apart agree, as its faces load when it is first drawn. */
async function apart(page: import("@playwright/test").Page, name: string, face: string, by: number, rects: readonly (readonly number[])[] = []) {
  return page.evaluate(
    async ({ name, face, by, rects }) => {
      const load = (src: string) =>
        new Promise<HTMLImageElement>((ok, fail) => {
          const img = new Image();
          img.onload = () => ok(img);
          img.onerror = () => fail(new Error(src));
          img.src = src;
        });
      const png = await load(`/fixtures/${name}-${face}.png`);
      const svg = await load(`/fixtures/${name}.svg`);
      await svg.decode();
      const pixels = (img: HTMLImageElement) => {
        const c = document.createElement("canvas");
        [c.width, c.height] = [png.naturalWidth, png.naturalHeight];
        const ctx = c.getContext("2d")!;
        ctx.drawImage(img, 0, 0, c.width, c.height);
        return ctx.getImageData(0, 0, c.width, c.height).data;
      };
      const frame = () => new Promise((ok) => requestAnimationFrame(ok));
      let drawn = pixels(svg);
      for (let k = 0; k < 20; k++) {
        await frame();
        const again = pixels(svg);
        const same = again.every((v, i) => v === drawn[i]);
        drawn = again;
        if (same && k > 1) break;
      }
      const ours = pixels(png);
      let [worst, over] = [0, 0];
      for (let i = 0; i < ours.length; i += 4) {
        let m = 0;
        for (let c = 0; c < 4; c++) m = Math.max(m, Math.abs(ours[i + c] - drawn[i + c]));
        worst = Math.max(worst, m);
        if (m > by) over++;
      }
      let inside = 0;
      for (const [x0, y0, w, h] of rects) {
        for (let y = y0; y < y0 + h; y++) {
          for (let x = x0; x < x0 + w; x++) {
            const i = 4 * (y * png.naturalWidth + x);
            for (let c = 0; c < 4; c++) inside = Math.max(inside, Math.abs(ours[i + c] - drawn[i + c]));
          }
        }
      }
      return { worst, share: over / (ours.length / 4), inside, size: [png.naturalWidth, png.naturalHeight] };
    },
    { name, face, by, rects },
  );
}

for (const name of CASES) {
  for (const face of ["day", "night"]) {
    test(`${name}: the ${face} PNG is the SVG as Chromium draws it on that face`, async ({ page, browserName }) => {
      test.skip(browserName !== "chromium", "held to Chromium's drawing");
      await page.emulateMedia({ colorScheme: face === "night" ? "dark" : "light" });
      await page.goto("/e2e/pages/render.html");
      // Chromium antialiases glyphs, and places a trace's edges, a little apart from tiny-skia:
      // 0.4 % of energy's pixels and 2.0 % of the SWD transfer's differ by more than 8 levels.
      const got = await apart(page, name, face, 8);
      expect(got.share, JSON.stringify(got)).toBeLessThan(0.03);
    });
  }
}

for (const face of ["day", "night"]) {
  test(`${FOLD}: the ${face} PNG is the SVG as the browser draws it on that face, its shade's mask and all`, async ({ page, browserName }) => {
    // Under an emulated dark scheme Firefox still draws an SVG image on its day face, render-swd's
    // as much as this one's.
    test.skip(browserName === "firefox" && face === "night", "Firefox draws SVG images by day under an emulated night");
    await page.emulateMedia({ colorScheme: face === "night" ? "dark" : "light" });
    await page.goto("/e2e/pages/render.html");
    // The rasters the SVG masks its traces' colours with, in the PNG's pixels as its viewBox is: the
    // table's two traces each shade a row and a swatch in the key.
    const svg = readFileSync(resolve(fixtures, `${FOLD}.svg`), "utf8");
    const rects = [...svg.matchAll(/<image x="(\d+)" y="(\d+)" width="(\d+)" height="(\d+)"/g)].map((m) => m.slice(1, 5).map(Number));
    expect(rects.length).toBe(4);
    const got = await apart(page, FOLD, face, 8, rects);
    // Over the shade, one level in 255 apart at most in Chromium and two in Firefox; outside it,
    // as above, glyphs' edges: 0.9 % of the pixels in Chromium and 1.3 % in Firefox differ by more
    // than 8 levels.
    expect(got.inside, JSON.stringify(got)).toBeLessThanOrEqual(2);
    expect(got.share, JSON.stringify(got)).toBeLessThan(0.02);
  });
}
