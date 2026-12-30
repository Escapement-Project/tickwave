// "Save a picture": the plot as it stands, cursors and selection with it, as a PNG on the viewer's
// background, with nothing the pointer adds.

import { readFileSync } from "node:fs";
import { test, expect, type Locator, type Page } from "@playwright/test";
import { fromMenu, menuItems, menuButton } from "./menus.ts";

type View = HTMLElement & { settled(): Promise<void>; tickAt(x: number): number };

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());

interface Saved {
  readonly png: Buffer;
  readonly name: string;
  readonly size: [number, number];
  readonly axis: number;
  readonly line: number;
  readonly differ: number;
  readonly corner: number[];
}

/** The picture the menu saves, how much larger it is than `canvas`, how many of its pixels differ
 * from `canvas` drawn over the viewer's background, their last pixels together, in the time axis, in
 * the line of `line` CSS px under it that `canvas` has, and under that, and its first pixel. */
async function saved(page: Page, view: Locator, canvas: string, line = 0, save = () => fromMenu(view, "corner", "Save a picture")): Promise<Saved> {
  const [d] = await Promise.all([page.waitForEvent("download"), save()]);
  const png = readFileSync((await d.path())!);
  // The pointer goes where it adds nothing, so the canvas is the plot alone.
  await page.mouse.move(1, 1);
  await settled(view);
  const compared = await view.evaluate(
    async (v, [png, canvas, line]) => {
      const img = new Image();
      img.src = `data:image/png;base64,${png}`;
      await img.decode();
      const plot = v.shadowRoot!.querySelector<HTMLCanvasElement>(canvas)!;
      const pixels = (draw: (ctx: CanvasRenderingContext2D) => void) => {
        const c = Object.assign(document.createElement("canvas"), { width: img.naturalWidth, height: img.naturalHeight });
        const ctx = c.getContext("2d")!;
        draw(ctx);
        return new Uint32Array(ctx.getImageData(0, 0, c.width, c.height).data.buffer);
      };
      const got = pixels((ctx) => ctx.drawImage(img, 0, 0));
      const want = pixels((ctx) => {
        ctx.fillStyle = getComputedStyle(v.shadowRoot!.querySelector(".viewer")!).backgroundColor;
        ctx.fillRect(0, 0, img.naturalWidth, img.naturalHeight);
        const x = img.naturalWidth - plot.width;
        ctx.drawImage(plot, x, img.naturalHeight - plot.height);
        // The time axis over the lane, which a picture may leave out.
        const axis = (24 * plot.width) / plot.getBoundingClientRect().width;
        ctx.fillRect(0, 0, plot.width, axis);
        ctx.drawImage(plot, 0, 0, plot.width, axis, x, 0, plot.width, axis);
      });
      const under = (24 * plot.width * img.naturalWidth) / plot.getBoundingClientRect().width;
      const foot = line > 0 ? (under * (24 + line)) / 24 + (img.naturalHeight - plot.height) * img.naturalWidth : under;
      const differs = [...got].flatMap((p, i) => (p === want[i] ? [] : [i]));
      return {
        size: [img.naturalWidth - plot.width, img.naturalHeight - plot.height] as [number, number],
        axis: differs.filter((i) => i < under).length,
        line: differs.filter((i) => i >= under && i < foot).length,
        differ: differs.filter((i) => i >= foot).length,
        corner: [...new Uint8Array(got.buffer, 0, 4)],
      };
    },
    [png.toString("base64"), canvas, line] as const,
  );
  return { png, name: d.suggestedFilename(), ...compared };
}

test("the plot is saved as it stands on the viewer's background, without the pointer's row lit", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/identify-swd.4k.tickwave");
  await page.addStyleTag({ content: "#v { --surface: rgb(20, 40, 60); }" });
  const view = page.locator("#v");
  await settled(view);
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.4, box.y + 40);
  await page.mouse.click(box.x + box.width * 0.7, box.y + 40);
  await expect(view.locator('[part~="cursor-flag"]:visible')).toHaveCount(2);
  const plot = () => view.evaluate((v) => v.shadowRoot!.querySelector<HTMLCanvasElement>(".plot > canvas")!.toDataURL());
  // By keys the pointer stays on the row, which it lights.
  await page.mouse.move(1, 1);
  await settled(view);
  const alone = await plot();
  await page.mouse.move(box.x + box.width * 0.5, box.y + 40);
  await expect.poll(plot).not.toBe(alone);
  const lit = await plot();
  await menuButton(view, "corner").focus();
  await page.keyboard.press("Enter");
  const item = menuItems(view, "corner").filter({ hasText: "Save a picture" });
  const [d] = await Promise.all([page.waitForEvent("download"), item.press("Enter")]);
  const underPointer = readFileSync((await d.path())!);
  await expect.poll(plot).toBe(lit);
  const again = await saved(page, view, ".plot > canvas");
  expect(again).toMatchObject({ name: "identify-swd.4k.png", size: [0, 0], differ: 0, corner: [20, 40, 60, 255] });
  // The cursors' flags are elements over the plot, and the picture draws them.
  expect(again.axis).toBeGreaterThan(1000);
  expect(underPointer.equals(again.png)).toBe(true);
});

const SIDECAR = `format = "tickwave-annotations/1.3"
recording = "identify-swd.tickwave"
recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"

[[annotation]]
id = "read"
start = "377.05 ms"
end = "377.12 ms"

`;
const TABLES = {
  plain: `id = "own"
anchor = "SWCLK:rise"
around = "-1us..3us"
traces = [{ channel = "SWCLK" }]
`,
  named: `id = "own"
label = "The clock of the first read in the sequence that finds the target out, laid over itself as it falls, twenty-six times over and twice as slow as the others"
anchor = "SWCLK:fall"
around = "-1us..3us"
span = "@read"
traces = [{ channel = "SWCLK" }]
`,
};

const NAMED = "The clock of the first read in the sequence that finds the target out, laid over itself as it falls, twenty-six times over and twice as slow as the others, at every fall of SWCLK, within \u201cread\u201d";

for (const [table, width, words, key] of [
  ["plain", 1440, "At every rise of SWCLK", "7,643"],
  ["named", 1440, NAMED, "26"],
  // Of more lines than the line on screen has room for.
  ["named", 390, NAMED, "26"],
] as const) {
  test(`a persistence view is saved as its fold stands, and says over the plot what it is: ${table} at ${width} px`, async ({ page }) => {
    // What is written on a canvas that isn't on the page, where, and the shades laid on it.
    await page.addInitScript(() => {
      const [text, image] = [CanvasRenderingContext2D.prototype.fillText, CanvasRenderingContext2D.prototype.drawImage];
      const put = ((window as unknown as { put: unknown[][] }).put = []) as unknown[][];
      CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, ...of: Parameters<typeof text>) {
        if (!this.canvas.isConnected && this.canvas.width > 300) put.push([of[0], Math.round(of[1]), Math.round(of[2])]);
        text.apply(this, of);
      };
      CanvasRenderingContext2D.prototype.drawImage = function (this: CanvasRenderingContext2D, ...of: unknown[]) {
        if (!this.canvas.isConnected && of.length === 5 && (of[0] as HTMLElement).ariaHidden) put.push(["shades", Math.round(of[1] as number), of[3]]);
        (image as (...of: unknown[]) => void).apply(this, of);
      } as typeof image;
    });
    await page.setViewportSize({ width, height: 900 });
    await page.route("**/of-its-own.toml", (r) => r.fulfill({ contentType: "text/plain", body: `${SIDECAR}[[persistence]]\n${TABLES[table]}` }));
    await page.goto(`/dist/site/open.html?src=../../fixtures/identify-swd.tickwave&annotations=../../fixtures/of-its-own.toml&persistence=own`);
    const view = page.locator("#stage tickwave-view");
    await expect(view.locator(".lays .edge")).toBeEnabled();
    await settled(view);
    const high = await view.locator(".folds").evaluate((e) => (e as HTMLElement).offsetHeight);
    const got = await saved(page, view, ".persistence > canvas", high, async () => {
      await page.locator("#name").click();
      await page.locator("#about").getByRole("button", { name: "Save a picture" }).click();
    });
    const ratio = await page.evaluate(() => devicePixelRatio);
    const put = await page.evaluate(() => (window as unknown as { put: [string, number, number][] }).put);
    const at = put.findIndex(([says]) => says.startsWith("share of"));
    const [names, [of, one, shades, count]] = [put.slice(0, at), put.slice(at)];
    expect(names.map(([says]) => says).join(" ")).toBe(words);
    expect([of, one, shades, count].map(([says]) => says)).toEqual([`share of ${key} occurrences`, "1", "shades", key]);
    // The key at the right, beside the words' last line or under it.
    const last = names.at(-1)!;
    expect(new Set([of[2], one[2], count[2]]).size).toBe(1);
    expect([0, 20]).toContain(of[2] - last[2]);
    expect(of[1]).toBeGreaterThan(last[1]);
    expect(count[1]).toBeGreaterThan(width - 70);
    const lines = (of[2] - names[0][2]) / 20 + 1;
    const more = Math.max(0, lines * 20 + 8 - high);
    expect(more > 0, `${lines} lines in ${high} px`).toBe(table === "named");
    expect(got).toMatchObject({ name: "identify-swd.png", size: [0, more * ratio], axis: 0, differ: 0 });
    expect(got.line).toBeGreaterThan(500);
  });
}

test("the room for the grips and a lane that holds no note stay out of the picture", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&shaping&src=fixtures/identify-swd.4k.tickwave");
  const view = page.locator("#v");
  await view.evaluate((v) => v.setAttribute("channels", "SWCLK"));
  await settled(view);
  const height = () => view.locator(".plot > canvas").evaluate((c) => (c as HTMLCanvasElement).height);
  const bare = await height();
  // On the channel that isn't shown.
  const elsewhere = [
    'format = "tickwave-annotations/1"',
    'recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"',
    "[[annotation]]",
    'id = "data"',
    'start = "1 ms"',
    'channels = ["SWDIO"]',
  ].join("\n");
  await view.evaluate((v, text) => ((v as unknown as { annotationsText: string }).annotationsText = text), elsewhere);
  await expect.poll(height).toBeGreaterThan(bare);
  await settled(view);
  const lane = (await height()) - bare;
  const { size, axis, differ } = await saved(page, view, ".plot > canvas");
  const ratio = await page.evaluate(() => devicePixelRatio);
  expect(size[0]).toBe(-14 * ratio);
  expect(size[1]).toBeLessThan(-lane + 4 * ratio);
  expect(size[1]).toBeGreaterThanOrEqual(-lane - 4 * ratio);
  expect([axis, differ]).toEqual([0, 0]);
});
