// More rows than there is room for: while the view moves, the traces near what's on screen are drawn,
// and those far off it once it rests.

import { test, expect, type Locator } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, relative } from "node:path";
import { commandWrites } from "../test/cli.ts";

const ROOT = new URL("../..", import.meta.url).pathname;
const WIRES = 60;

/** A recording of that many wires, each its own clock, 1 ms long. */
function wires(path: string): void {
  mkdirSync(dirname(path), { recursive: true });
  const each = Array.from({ length: WIRES }, (_, k) => k);
  const id = (k: number) => String.fromCharCode(33 + k);
  const lines = ["$timescale 1 us $end", ...each.map((k) => `$var wire 1 ${id(k)} W${k} $end`), "$enddefinitions $end"];
  for (let t = 0; t <= 1000; t++) {
    const turns = each.filter((k) => t % (10 + k) === 0);
    if (turns.length > 0 || t === 1000) lines.push(`#${t}`, ...turns.map((k) => `${(t / (10 + k)) % 2}${id(k)}`));
  }
  writeFileSync(`${path}.vcd`, `${lines.join("\n")}\n`);
  writeFileSync(path, commandWrites("wires.tickwave", "convert", "vcd", `${path}.vcd`).bytes);
}

/** Which rows, from the top, have their trace on the canvas. */
const drawn = (view: Locator) =>
  view.evaluate((v) => {
    const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
    const from = canvas.getBoundingClientRect();
    const per = canvas.height / from.height;
    const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
    return [...v.shadowRoot!.querySelectorAll('[part~="row-name"]')].map((name) => {
      const { top, height } = name.getBoundingClientRect();
      const at = (top + height / 2 - from.top) * per;
      const { data } = ctx.getImageData(canvas.width / 2, at - 12 * per, canvas.width / 4, 24 * per);
      let ink = 0;
      for (let i = 3; i < data.length; i += 4) if (data[i] > 0) ink++;
      // The lines of the time axis go through a row without a trace, too.
      return ink > data.length / 4 / 40;
    });
  });

test("a moving view draws the traces near what's on screen, those that are scrolled to at once, and the rest as it comes to rest", async ({ page }, info) => {
  const path = info.outputPath("wires.tickwave");
  wires(path);
  await page.clock.install();
  await page.goto(`/e2e/pages/view.html?open&editor&src=${encodeURIComponent(relative(`${ROOT}web`, path))}&style=${encodeURIComponent("height: 400px")}`);
  const view = page.locator("#v");
  await view.evaluate((v) => (v as HTMLElement & { settled(): Promise<void> }).settled());
  const all = Array.from({ length: WIRES }, () => true);
  await expect.poll(() => drawn(view)).toEqual(all);

  // Time goes on only as it's told to, so the view can't come to rest before it's looked at.
  await page.clock.pauseAt(new Date(Date.now() + 60_000));
  const inSight = () => view.evaluate((v) => {
    const { top, bottom } = v.shadowRoot!.querySelector(".scroll")!.getBoundingClientRect();
    return [...v.shadowRoot!.querySelectorAll('[part~="row-name"]')].map((name) => {
      const box = name.getBoundingClientRect();
      return box.bottom > top && box.top < bottom;
    });
  });
  const near = async () => {
    const [there, seen] = [await drawn(view), await inSight()];
    return { seen: there.filter((_, k) => seen[k]).every(Boolean), far: there.filter((_, k) => !seen[k]).every(Boolean) };
  };
  await view.locator(".plot").focus();
  await page.keyboard.press("ArrowRight");
  await page.clock.runFor(300);
  expect(await near()).toEqual({ seen: true, far: false });
  await view.evaluate((v) => void (v.shadowRoot!.querySelector(".scroll")!.scrollTop = 1e6));
  let now = await near();
  // Fewer frames than it takes to come to rest.
  for (let k = 0; !now.seen && k < 20; k++) {
    await page.clock.runFor(17);
    now = await near();
  }
  expect(now).toEqual({ seen: true, far: false });
  await page.clock.runFor(500);
  expect(await drawn(view)).toEqual(all);
});
