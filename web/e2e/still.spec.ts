// The rows stay as they are drawn while only marks move over them: a frame for the pointer or a cursor
// gives the picture that one drawing the rows too gives, and leaves out drawing them.

import { expect, test, type Locator, type Page } from "@playwright/test";

type Span = { start: number; end: number };
type View = HTMLElement & { settled(): Promise<void>; window: Span; selection: Span | null };

/** Opened over `window`, noting of each frame of its plot whether it drew the rows or kept them. */
async function open(page: Page, query: string, window: Span): Promise<Locator> {
  await page.addInitScript(() => {
    const frames: string[] = [];
    Object.assign(globalThis, { frames });
    const { drawImage, clearRect } = CanvasRenderingContext2D.prototype;
    const plot = (c: CanvasRenderingContext2D) => c.canvas.classList.contains("drawing");
    CanvasRenderingContext2D.prototype.clearRect = function (...a) {
      if (plot(this)) frames.push("drew the rows");
      return clearRect.apply(this, a);
    };
    CanvasRenderingContext2D.prototype.drawImage = function (this: CanvasRenderingContext2D, ...a: unknown[]) {
      const { width, height } = a[0] as HTMLCanvasElement;
      if (plot(this) && width === this.canvas.width && height === this.canvas.height) frames[frames.length - 1] = "kept them";
      return (drawImage as (...a: unknown[]) => void).apply(this, a);
    } as typeof drawImage;
  });
  await page.goto(`/e2e/pages/view.html?open&editor&${query}`);
  const view = page.locator("#v");
  await view.evaluate((v, w) => ((v as View).window = w), window);
  await view.evaluate((v) => (v as View).settled());
  return view;
}

const frames = (view: Locator) => view.evaluate(async () => {
  for (let k = 0; k < 2; k++) await new Promise(requestAnimationFrame);
});

/** What the last frame did two frames on, and the most that any of the plot's colours is off what it was
 * at the last look. */
async function look(view: Locator): Promise<{ did: string | undefined; off: number }> {
  await frames(view);
  return view.evaluate((v) => {
    const c = v.shadowRoot!.querySelector("canvas.drawing") as HTMLCanvasElement;
    const page = globalThis as unknown as { frames: string[]; seen?: Uint8ClampedArray };
    const was = page.seen;
    const now = (page.seen = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data);
    return { did: page.frames.at(-1), off: was ? now.reduce((most, p, i) => Math.max(most, Math.abs(p - was[i])), 0) : 255 };
  });
}

for (const [rows, query, window] of [
  ["wires", "src=fixtures/identify-swd.tickwave", { start: 376_900_000, end: 377_000_000 }],
  ["analog rows", "src=fixtures/energy.tickwave", { start: 0, end: 960_000 }],
  ["decoded rows", "src=fixtures/decoding.bundle.tickwave", { start: 376_900_000, end: 377_000_000 }],
] as const) {
  test(`a frame for the pointer or a cursor keeps the ${rows} as they were, which gives what drawing them does`, async ({ page }) => {
    const view = await open(page, query, window);
    const box = (await view.locator("canvas.drawing").boundingBox())!;
    const [x, y] = [box.x + box.width * 0.6, box.y + box.height * 0.6];
    const [start, end] = [0.25, 0.5].map((f) => Math.round(window.start + (window.end - window.start) * f));
    await page.mouse.move(x, y);
    const select = (to: Span | null) => view.evaluate((v, to) => ((v as View).selection = to), to);
    // And again once the rows show another window.
    for (const past of [0, Math.round((window.end - window.start) / 3)]) {
      await view.evaluate((v, w) => ((v as View).window = w), { start: window.start + past, end: window.end + past });
      await view.evaluate((v) => (v as View).settled());
      // Until what the pointer rests on has been read, too: the same twice over.
      await expect.poll(async () => {
        await select(null);
        await frames(view);
        await select({ start, end });
        return look(view);
      }).toEqual({ did: "kept them", off: 0 });
      // Waiting for it asks for a frame that draws them, with the same to show.
      await view.evaluate((v) => (v as View).settled());
      const { did, off } = await look(view);
      expect(did).toBe("drew the rows");
      // One canvas laid over another rounds a colour once more.
      expect(off).toBeLessThanOrEqual(2);
    }
  });
}
