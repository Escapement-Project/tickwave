// "Save a picture": the plot as it stands, cursors and selection with it, as a PNG on the viewer's
// background, with nothing the pointer adds.

import { readFileSync } from "node:fs";
import { test, expect, type Locator, type Page } from "@playwright/test";
import { fromMenu, menuItems, menuButton } from "./menus.ts";

type View = HTMLElement & { settled(): Promise<void>; tickAt(x: number): number };

const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());

/** The picture the menu saves, how much larger it is than `canvas`, how many of its pixels differ
 * from `canvas` drawn over the viewer's background, their last pixels together, in the time axis and
 * under it, and its first pixel. */
async function saved(page: Page, view: Locator, canvas: string): Promise<{ png: Buffer; name: string; size: [number, number]; axis: number; differ: number; corner: number[] }> {
  const [d] = await Promise.all([page.waitForEvent("download"), fromMenu(view, "corner", "Save a picture")]);
  const png = readFileSync((await d.path())!);
  // The pointer goes where it adds nothing, so the canvas is the plot alone.
  await page.mouse.move(1, 1);
  await settled(view);
  const compared = await view.evaluate(
    async (v, [png, canvas]) => {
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
        ctx.fillRect(0, 0, plot.width, plot.height);
        const x = img.naturalWidth - plot.width;
        ctx.drawImage(plot, x, img.naturalHeight - plot.height);
        // The time axis over the lane, which a picture may leave out.
        const axis = (24 * plot.width) / plot.getBoundingClientRect().width;
        ctx.fillRect(0, 0, plot.width, axis);
        ctx.drawImage(plot, 0, 0, plot.width, axis, x, 0, plot.width, axis);
      });
      const under = (24 * plot.width * img.naturalWidth) / plot.getBoundingClientRect().width;
      const differs = [...got].flatMap((p, i) => (p === want[i] ? [] : [i]));
      return {
        size: [img.naturalWidth - plot.width, img.naturalHeight - plot.height] as [number, number],
        axis: differs.filter((i) => i < under).length,
        differ: differs.filter((i) => i >= under).length,
        corner: [...new Uint8Array(got.buffer, 0, 4)],
      };
    },
    [png.toString("base64"), canvas] as const,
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

test("a persistence view is saved as its fold stands", async ({ page }) => {
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/persistence-analog.bundle.tickwave&persistence=rails");
  const view = page.locator("#v");
  await settled(view);
  expect(await saved(page, view, ".persistence > canvas")).toMatchObject({ name: "persistence-analog.bundle.png", size: [0, 0], axis: 0, differ: 0 });
});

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
