// An inset keeps one height whatever its foot shows (AGENTS.md, "Nothing moves under the
// reader"): with nothing in the line, a reading at the pointer, a measure, and the key. The foot's
// figures are in a font of their own, which the page picks: here one whose line is taller than
// the text's, as a host page's may be, so a line that held only the text's font would grow.

import { test, expect, type Page } from "@playwright/test";

const FONTS = "--font-text: 'DejaVu Sans', sans-serif; --font-figures: 'C059', serif";
const INSET = (annotation: string) =>
  `/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=${annotation}`;

/** The inset's, its foot's and its caption's boxes, to the pixel. */
function boxes(page: Page) {
  return page.locator("#i").evaluate((i) => {
    const r = (e: Element) => {
      const b = e.getBoundingClientRect();
      return [b.top, b.height].map((x) => Math.round(x * 100) / 100);
    };
    const root = i.shadowRoot!;
    return { inset: r(i), foot: r(root.querySelector(".foot")!), caption: r(root.querySelector("figcaption")!) };
  });
}

async function open(page: Page, annotation: string, caption: RegExp): Promise<void> {
  await page.goto(INSET(annotation));
  await page.locator("#i").evaluate((i, fonts) => i.setAttribute("style", `${i.getAttribute("style") ?? ""}; ${fonts}`), FONTS);
  await expect(page.locator("#i figcaption")).toHaveText(caption);
  await page.evaluate(() => document.fonts.ready);
}

/** The pointer over the middle of the inset's plot, reading SWDIO there. */
async function point(page: Page): Promise<void> {
  const b = (await page.locator("#i canvas").boundingBox())!;
  await page.mouse.move(b.x + b.width * 0.55, b.y + b.height * 0.75);
  await expect(page.locator("#i .line.reads")).toHaveCount(1);
}

test("an inset with a measure keeps its boxes as the pointer reads a row and leaves it", async ({ page }) => {
  await open(page, "dpidr-read", /debug port's ID register/);
  await expect(page.locator("#i .measure")).toContainText("SWCLK");
  await expect(page.locator("#i .key > span")).toHaveCount(2);
  const measured = await boxes(page);
  await point(page);
  const read = await boxes(page);
  await page.mouse.move(0, 0);
  await expect(page.locator("#i .line.reads")).toHaveCount(0);
  expect([read, await boxes(page)]).toEqual([measured, measured]);
});

test("an inset without a measure keeps its boxes as a reading brings figures in, and its foot is the same height as one with a measure", async ({ page }) => {
  await open(page, "dpidr-read", /debug port's ID register/);
  const withMeasure = (await boxes(page)).foot[1];
  await open(page, "attach", /Attaching/);
  await expect(page.locator("#i .key > span")).toHaveCount(2);
  const nothing = await boxes(page);
  await point(page);
  expect(await boxes(page)).toEqual(nothing);
  expect(nothing.foot[1]).toBe(withMeasure);
});

test("in a 288 px panel, as on a 320 px phone, Open shares the foot's first line: the inset is as tall as one that opens nothing, and stays so as the pointer reads a row", async ({ page }) => {
  const narrow = async (query: string) => {
    await page.goto(INSET("dpidr-read") + query);
    await page.locator("#i").evaluate((i, fonts) => i.setAttribute("style", `max-width: 288px; ${fonts}`), FONTS);
    await expect(page.locator("#i figcaption")).toHaveText(/debug port's ID register/);
    await page.evaluate(() => document.fonts.ready);
    await expect(page.locator("#i .measure")).toContainText("SWCLK");
    await expect(page.locator("#i .key > span")).toHaveCount(2);
  };
  await narrow("");
  await expect(page.locator("#i .open")).toBeHidden();
  const plain = await boxes(page);
  await narrow(`&href=${encodeURIComponent("/dist/site/open.html")}`);
  await expect(page.locator("#i .open")).toBeVisible();
  expect(await boxes(page)).toEqual(plain);
  await point(page);
  expect(await boxes(page)).toEqual(plain);
});

test("a measure the line can't hold whole leaves its note off and keeps its figure, and takes the note back as the line widens or a reading ends", async ({ page }) => {
  await page.goto(INSET("dpidr-read") + `&href=${encodeURIComponent("/dist/site/open.html")}`);
  // Two frames on, the line's resize has been seen: a poll can't pass on the state before it.
  const frames = () => page.evaluate(async () => {
    for (let f = 0; f < 2; f++) await new Promise(requestAnimationFrame);
  });
  const width = async (w: number) => {
    await page.locator("#i").evaluate((i, w) => i.setAttribute("style", `max-width: ${w}px`), w);
    await frames();
  };
  const shown = () =>
    page.locator("#i").evaluate((i) => {
      const root = i.shadowRoot!;
      const line = root.querySelector(".line") as HTMLElement;
      const parts = [...root.querySelector(".measure")!.children] as HTMLElement[];
      return { parts: parts.filter((p) => !p.hidden).map((p) => p.textContent!.trim()), clipped: line.scrollWidth > line.clientWidth };
    });
  const figure = expect.stringMatching(/^SWCLK\s[\d.]+\skHz$/);
  const both = { parts: [figure, "mean of 45 periods"], clipped: false };
  const cut = { parts: [figure], clipped: false };
  await width(288);
  await expect(page.locator("#i .measure")).toContainText("SWCLK");
  await page.evaluate(() => document.fonts.ready);
  await expect.poll(shown).toEqual(cut);
  await width(900);
  await expect.poll(shown).toEqual(both);
  await width(288);
  await expect.poll(shown).toEqual(cut);
  // The line narrowed while the pointer reads, the measure set aside: it fits as the reading ends.
  // The page narrows the foot, not the inset, so the plot stays under the pointer.
  await width(900);
  await expect.poll(shown).toEqual(both);
  await point(page);
  const room = await page.addStyleTag({ content: "tickwave-inset::part(foot) { padding-right: 640px; }" });
  await frames();
  await expect(page.locator("#i .line.reads")).toHaveCount(1);
  await page.mouse.move(0, 0);
  await expect(page.locator("#i .line.reads")).toHaveCount(0);
  await expect.poll(shown).toEqual(cut);
  await room.evaluate((s) => (s as HTMLStyleElement).remove());
  // A font that arrives wider fits it again, the line's box unchanged.
  await width(400);
  await expect.poll(shown).toEqual(both);
  await page.addStyleTag({ content: "tickwave-inset::part(measure) { letter-spacing: 6px; }" });
  await page.evaluate(() => document.fonts.dispatchEvent(new Event("loadingdone")));
  await expect.poll(shown).toEqual(cut);
  // Too narrow for the figure too: the figure stays, as the reading's first item does.
  await width(120);
  await expect.poll(shown).toEqual({ parts: [figure], clipped: true });
});
