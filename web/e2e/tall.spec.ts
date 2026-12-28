// A view of more rows than one canvas holds: it draws at a pixel ratio of 1, then the first rows
// that fit, says how many, and reads nothing for the rest.

import { test, expect, type Page } from "@playwright/test";

/** Shows a view, or an inset of the annotation `all`, of `n` digital channels of a few edges, from a
 * source of the page's own that notes which channels it is asked for. */
async function many(page: Page, n: number, element: "view" | "inset" = "view"): Promise<void> {
  await page.goto("/e2e/pages/view.html");
  await page.evaluate(
    async ([n, element]) => {
      const { registerLoader } = (await import("../../dist/tickwave.js" as string)) as typeof import("../src/index.ts");
      const w = window as unknown as { asked: Set<number> };
      w.asked = new Set();
      const ticks = Float64Array.of(1000, 4000, 9000);
      const all = { id: "all", start: 100, end: 9900, label: "all", kind: "mark", channels: null, paint: null, ref: null, measure: null, text: null, values: null } as unknown as import("../src/index.ts").Annotation;
      registerLoader({
        accepts: (u) => u.pathname.endsWith(".rows"),
        source: () => ({
          info: async () => ({ title: "Many rows", timebase: { num: 1e6, den: 1 }, length: 10_000, bundled: true, channels: Array.from({ length: n }, (_, i) => ({ kind: "digital" as const, name: `D${i}`, end: 10_000 })) }),
          prefetch: async () => undefined,
          edges: async (c, a, b) => {
            w.asked.add(c);
            const within = ticks.filter((t) => t >= a && t < b);
            const before = ticks.filter((t) => t < a).length;
            return { level: (before % 2) as 0 | 1, ticks: within };
          },
          edgeCount: async (c, a, b) => (w.asked.add(c), ticks.filter((t) => t >= a && t < b).length),
          overview: async (c) => (w.asked.add(c), null),
          samples: async () => Promise.reject(new Error("none is analog")),
        }),
        bundledIn: async () => ({ annotations: [all], problems: [], complete: true }),
      });
      const v = document.createElement(`tickwave-${element}`);
      v.id = "many";
      v.setAttribute("src", "/many.rows");
      v.setAttribute(element === "view" ? "open" : "annotation", element === "view" ? "" : "all");
      document.getElementById("here")!.replaceChildren(v);
    },
    [n, element] as const,
  );
}

/** The element's canvas: its size in CSS pixels and its own, and whether its last row is drawn. */
const canvas = (page: Page) =>
  page.locator("#many").evaluate((v) => {
    const c = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing, .frame > canvas")!;
    const ratio = c.width / c.clientWidth;
    // The last row's name, at the left of the 26 px above the axis.
    const d = c.getContext("2d")!.getImageData(0, Math.round(c.height - 62 * ratio), Math.round(60 * ratio), Math.round(34 * ratio)).data;
    let inked = 0;
    for (let i = 3; i < d.length; i += 4) if (d[i] > 0) inked++;
    return { css: c.clientHeight, own: c.height, inked };
  });

const asked = (page: Page) => page.evaluate(() => [...(window as unknown as { asked: Set<number> }).asked].sort((a, b) => a - b));
const notice = (page: Page) => page.locator('#many [part="notice"]');

for (const element of ["view", "inset"] as const) {
  test(`${element === "view" ? "a view" : "an inset"} of more rows than a canvas holds draws the first that fit, says how many, and reads no other`, async ({ page }) => {
    const told: string[] = [];
    page.on("console", (m) => m.type() === "info" && told.push(m.text()));
    await many(page, 3000, element);
    await expect(notice(page)).toHaveText(new RegExp(`^This ${element} shows the first 2,\\d{3} of 3,000 rows\\.$`), { timeout: 30_000 });
    const rows = Number(/first ([\d,]+)/.exec((await notice(page).textContent())!)![1].replace(",", ""));
    await expect.poll(async () => (await canvas(page)).inked, { timeout: 30_000 }).toBeGreaterThan(20);
    const { css, own } = await canvas(page);
    expect(css).toBeLessThanOrEqual(65_535);
    expect(own).toBe(css);
    await expect.poll(async () => (await asked(page)).length, { timeout: 30_000 }).toBe(rows);
    expect((await asked(page)).at(-1)).toBe(rows - 1);
    expect(told.filter((m) => m.includes("shows the first"))).toHaveLength(1);
    if (element === "inset") return;
    // A selection's readout counts the rows drawn, and reads no other either.
    await page.locator("#many").evaluate((v) => v.addEventListener("tickwave-select", (e) => ((window as unknown as { edges: unknown }).edges = (e as CustomEvent<{ edges: unknown }>).detail.edges)));
    // The channels' names, over the plot, take the page's first screens.
    const plot = page.locator('#many [part="plot"]');
    await plot.hover({ position: { x: 300, y: 100 } });
    const box = (await plot.boundingBox())!;
    await page.keyboard.down("Shift");
    await page.mouse.down();
    await page.mouse.move(box.x + 500, box.y + 100, { steps: 4 });
    await page.mouse.up();
    await page.keyboard.up("Shift");
    const counted = () => page.evaluate(() => Object.keys((window as unknown as { edges?: object }).edges ?? {}).length);
    await expect.poll(counted, { timeout: 30_000 }).toBe(rows);
    expect((await asked(page)).length).toBe(rows);
    // Given fewer, it draws them all and says nothing.
    await page.locator("#many").evaluate((v) => v.setAttribute("channels", "D2999 D0"));
    await expect(notice(page)).toBeHidden();
  });
}

test.describe("on a screen of two pixels a CSS pixel", () => {
  test.use({ deviceScaleFactor: 2 });
  test("a view whose rows fit a canvas only at one draws them all at one", async ({ page }) => {
    await many(page, 1500);
    await expect.poll(async () => (await canvas(page)).inked, { timeout: 30_000 }).toBeGreaterThan(20);
    const { css, own } = await canvas(page);
    expect(css).toBeGreaterThan(65_535 / 2);
    expect(own).toBe(css);
    await expect(notice(page)).toBeHidden();
    expect((await asked(page)).length).toBe(1500);
  });
});
