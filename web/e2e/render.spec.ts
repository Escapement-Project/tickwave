// The PNG `tickwave render` writes, against the SVG it writes beside it as Chromium draws that as
// an image: what a page's reader sees of the SVG. scripts/generate.ts writes both of the synthetic
// energy capture and of the SWD fixture decoded, with target/release/tickwave; each PNG by day and
// by night, and the SVG drawn on the face the page asks for.

import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";

const fixtures = resolve(import.meta.dirname, "../fixtures");
const CASES = ["render-energy", "render-swd"];
const FILES = CASES.flatMap((n) => [`${n}.svg`, `${n}-day.png`, `${n}-night.png`]);

test.skip(!FILES.every((f) => existsSync(resolve(fixtures, f))), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");
test.skip(({ browserName }) => browserName !== "chromium", "held to Chromium's drawing");

/** The two images drawn into canvases the PNG's size, and how far apart: the largest difference in
 * a channel, and the share of pixels a channel of which differs by more than `by`. The SVG is
 * drawn until two draws a frame apart agree, as its faces load when it is first drawn. */
async function apart(page: import("@playwright/test").Page, name: string, face: string, by: number) {
  return page.evaluate(
    async ({ name, face, by }) => {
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
      return { worst, share: over / (ours.length / 4), size: [png.naturalWidth, png.naturalHeight] };
    },
    { name, face, by },
  );
}

for (const name of CASES) {
  for (const face of ["day", "night"]) {
    test(`${name}: the ${face} PNG is the SVG as Chromium draws it on that face`, async ({ page }) => {
      await page.emulateMedia({ colorScheme: face === "night" ? "dark" : "light" });
      await page.goto("/e2e/pages/render.html");
      // Chromium antialiases glyphs, and places a trace's edges, a little apart from tiny-skia:
      // 0.4 % of energy's pixels and 2.0 % of the SWD transfer's differ by more than 8 levels.
      const got = await apart(page, name, face, 8);
      expect(got.share, JSON.stringify(got)).toBeLessThan(0.03);
    });
  }
}
