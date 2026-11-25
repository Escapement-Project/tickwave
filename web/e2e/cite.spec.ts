// <tickwave-ref> citing a chart's points, and a chart kept in step with the page's table, on
// e2e/pages/cite.html: Figure 1 with `highlight="clang@1"` and Table 1 keyed by `data-ref`, as the
// Escapement site's Verge page has them, below the fold; and the evidence chart with the view of its
// recording. The page loads tickwave.js alone: a reference citing a chart loads tickwave-chart.js.

import { test, expect, type Locator, type Page } from "@playwright/test";

const PAGE = "/e2e/pages/cite.html";
const ORIGIN = "http://127.0.0.1:8124";

/** Waits for a chart to be defined and drawn. */
async function settled(chart: Locator): Promise<void> {
  await chart.evaluate(async (c) => {
    await customElements.whenDefined("tickwave-chart");
    await (c as HTMLElement & { settled(): Promise<void> }).settled();
  });
}

async function open(page: Page): Promise<void> {
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: "light" });
  await page.goto(PAGE);
  await settled(page.locator("#c"));
  await settled(page.locator("#e"));
}

/** The rings Figure 1 draws: its highlight's and a reference's. */
const rings = (page: Page) => page.locator('#c svg circle[r="9"]');
/** The table's elements a mark is on, by their `data-ref`, in the table's order. */
const marked = (page: Page, mark: "data-ringed" | "data-picked" | "data-dimmed") =>
  page.locator(`#t [${mark}]`).evaluateAll((els) => els.map((e) => (e as HTMLElement).dataset.ref));
const popOpen = (ref: Locator) => ref.locator(".pop").evaluate((p) => p.matches(":popover-open"));
const readout = (page: Page) => page.locator("#c .tw-readout");

test("a reference rings its points over the chart's highlight, in the plot and the table, and lists them as the tooltip does", async ({ page }) => {
  await open(page);
  const both = page.locator("#both");
  await expect(rings(page)).toHaveCount(1);
  expect(await marked(page, "data-ringed")).toEqual(["clang@1"]);
  // A point named twice is ringed and listed once.
  await both.evaluate((r) => r.setAttribute("points", "clang@50 stock@20 clang@50"));
  await both.hover();
  await expect(rings(page)).toHaveCount(3);
  expect(await marked(page, "data-ringed")).toEqual(["clang@1", "stock@20", "clang@50"]);
  // A setting's head, then a line a point: its swatch, its series' short name and its figure, in the
  // order the reference names them.
  await expect.poll(() => popOpen(both)).toBe(true);
  await expect(both.locator(".points b")).toHaveText(["50 MHz", "20 MHz"]);
  await expect(both.locator(".point")).toHaveText(["Verge 2,257.8 KiB/s", "NXP 666.7 KiB/s"]);
  await expect(both.locator(".point svg.tw-swatch")).toHaveCount(2);
  // As the chart draws them: Verge's line and circle in --series-verge.
  await expect(both.locator(".point svg.tw-swatch line").first()).toHaveAttribute("stroke", "#0f8a6c");
  await expect(both).toHaveAttribute("aria-description", "50 MHz: Verge 2,257.8 KiB/s; 20 MHz: NXP 666.7 KiB/s");
  await expect(both).toHaveAttribute("role", "button");
});

test("a reference rings its points over the plot without drawing it again, and the rings follow the points when the chart lays out again", async ({ page }) => {
  await open(page);
  const c = page.locator("#c");
  // Each ring's centre, and the centre of clang's marker at each setting, in the plot's units.
  const ringed = () => c.locator(".tw-rings circle").evaluateAll((cs) => cs.map((e) => [(e as SVGCircleElement).cx.baseVal.value, (e as SVGCircleElement).cy.baseVal.value]));
  const markers = () =>
    c.locator('.tw-data g.tw-series[data-series="clang"] :is(.tw-pt, .tw-hollow)').evaluateAll((ms) =>
      ms.map((m) => {
        const b = (m as SVGGraphicsElement).getBBox();
        return [b.x + b.width / 2, b.y + b.height / 2];
      }),
    );
  // clang@1, the highlight's, then clang@50, the reference's: the first setting and the last.
  const onMarkers = async () => {
    const [at, m] = [await ringed(), await markers()];
    return at.length === 2 && [m[0], m[m.length - 1]].every((p, k) => Math.hypot(p[0] - at[k][0], p[1] - at[k][1]) < 0.1);
  };
  await c.evaluate((el) => ((window as unknown as { drawn: Element }).drawn = el.querySelector(".tw-data > g.tw-series")!));
  await page.locator("#ours").hover();
  await expect(rings(page)).toHaveCount(2);
  expect(await onMarkers()).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { drawn: Element }).drawn.isConnected), "the plot drawn again").toBe(true);
  // Narrower, the chart lays out again, and the rings go where the points do.
  const before = await ringed();
  await c.evaluate((el) => (el.closest("figure")!.style.width = "460px"));
  await expect.poll(async () => (await ringed())[1]?.[0]).not.toBe(before[1][0]);
  expect(await onMarkers()).toBe(true);
  await expect.poll(() => popOpen(page.locator("#ours"))).toBe(true);
  await page.mouse.move(5, 5);
  await expect(rings(page)).toHaveCount(1);
});

test("a chart built again keeps its rings, its highlight's and a reference's", async ({ page }) => {
  await open(page);
  const c = page.locator("#c");
  await page.locator("#ours").hover();
  await expect(rings(page)).toHaveCount(2);
  // A legend asked for builds the chart's parts again.
  await c.evaluate((el) => el.setAttribute("legend", "above"));
  await expect(c.locator(".tw-legend")).toHaveCount(1);
  await expect(rings(page)).toHaveCount(2);
  await page.mouse.move(5, 5);
  await expect(rings(page)).toHaveCount(1);
});

test("a reference's popover of points shows in the frame its rings do", async ({ page }) => {
  await open(page);
  const states = await page.locator("#ours").evaluate(async (el) => {
    const ref = el as HTMLElement;
    const pop = ref.shadowRoot!.querySelector(".pop")!;
    const chart = document.getElementById("c")!;
    const state = () => [chart.querySelectorAll(".tw-rings circle").length, pop.matches(":popover-open")];
    ref.focus();
    // The focus's promises settled, in the same task, before any frame.
    for (let k = 0; k < 50; k++) await Promise.resolve();
    const settled = state();
    const first = await new Promise((r) => requestAnimationFrame(() => r(state())));
    return { settled, first };
  });
  expect(states).toEqual({ settled: [2, true], first: [2, true] });
});

test("the mouse leaving clears a reference's rings, and Escape does", async ({ page }) => {
  await open(page);
  const ours = page.locator("#ours");
  await ours.hover();
  await expect(rings(page)).toHaveCount(2);
  await page.mouse.move(5, 5);
  await expect(rings(page)).toHaveCount(1);
  expect(await marked(page, "data-ringed")).toEqual(["clang@1"]);
  expect(await popOpen(ours)).toBe(false);
  await ours.focus();
  await expect(rings(page)).toHaveCount(2);
  await page.keyboard.press("Escape");
  await expect(rings(page)).toHaveCount(1);
  expect(await popOpen(ours)).toBe(false);
});

test.describe("on a touch screen", () => {
  test.use({ hasTouch: true });

  test("a tap rings a reference's points and the finger lifting keeps them; the next tap closes it, and a tap elsewhere clears them, but not one on the chart", async ({ page }) => {
    await open(page);
    const both = page.locator("#both");
    const tapOn = async (l: Locator) => {
      await l.scrollIntoViewIfNeeded();
      const b = (await l.boundingBox())!;
      await page.touchscreen.tap(b.x + b.width / 2, b.y + b.height / 2);
    };
    await tapOn(both);
    await expect(rings(page)).toHaveCount(3);
    await page.waitForTimeout(500);
    await expect(rings(page)).toHaveCount(3);
    expect(await popOpen(both)).toBe(true);
    await tapOn(both);
    await expect(rings(page)).toHaveCount(1);
    expect(await popOpen(both)).toBe(false);
    // A tap on the chart reads it with the points still ringed, and one on its table too.
    await tapOn(both);
    await expect(rings(page)).toHaveCount(3);
    await tapOn(page.locator("#c svg.tw-plot"));
    await expect(readout(page)).toContainText("MHz");
    expect(await popOpen(both)).toBe(false);
    await expect(rings(page)).toHaveCount(3);
    await tapOn(page.locator('#t td[data-ref="gcc@2"]'));
    await expect(rings(page)).toHaveCount(3);
    await tapOn(page.locator("#t caption"));
    await expect(rings(page)).toHaveCount(3);
    // Beside the table, on the page.
    const table = (await page.locator("#t").boundingBox())!;
    await page.touchscreen.tap(table.x + table.width + 200, table.y + 10);
    await expect(rings(page)).toHaveCount(1);
  });

  test("a tap on a cell picks its setting and series, the finger lifting keeps the pick, and a tap elsewhere clears it", async ({ page }) => {
    await open(page);
    const cell = page.locator('#t td[data-ref="stock@20"]');
    await cell.scrollIntoViewIfNeeded();
    const b = (await cell.boundingBox())!;
    await page.touchscreen.tap(b.x + b.width / 2, b.y + b.height / 2);
    await expect(readout(page)).toContainText("20 MHz");
    await page.waitForTimeout(400);
    expect(await marked(page, "data-picked")).toEqual(["@20", "clang@20", "gcc@20", "stock@20"]);
    await page.touchscreen.tap(b.x + b.width + 200, b.y);
    await expect.poll(() => marked(page, "data-picked")).toEqual([]);
    await expect(readout(page)).toBeEmpty();
  });
});

test("the arrow keys light a reference's points; Enter on one that names a recording opens it, as a click on the point does", async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const w = window as unknown as { evidence: unknown[] };
    w.evidence = [];
    document.addEventListener("tickwave-evidence", (e) => w.evidence.push({ chart: (e.target as Element).id, ...(e as CustomEvent).detail }));
  });
  const steps = page.locator("#steps");
  await steps.focus();
  await expect(steps.locator(".point")).toHaveText(["A 100.0 kHz", "A 150.0 kHz", "A 200.0 kHz"]);
  const lit = () => steps.locator(".point[data-lit]");
  await expect(lit()).toHaveCount(0);
  await page.keyboard.press("ArrowDown");
  await expect(lit()).toHaveText("A 100.0 kHz");
  // The keys' lit point is said politely, with its setting.
  await expect(steps.locator(".said")).toHaveText("1: A 100.0 kHz");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(lit()).toHaveText("A 200.0 kHz");
  await page.keyboard.press("ArrowUp");
  await expect(lit()).toHaveText("A 150.0 kHz");
  await page.keyboard.press("ArrowRight");
  await expect(lit()).toHaveText("A 200.0 kHz");
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => (window as unknown as { evidence: unknown[] }).evidence)).toEqual([
    { chart: "e", x: "3", series: "a", recording: `${ORIGIN}/fixtures/identify-swd.tickwave`, annotations: `${ORIGIN}/fixtures/identify-swd.annotations.toml`, annotation: "dpidr-read" },
  ]);
  await expect(page.locator("#v")).toHaveAttribute("open", "");
  expect(await popOpen(steps)).toBe(false);
});

test("with no point lit, or one that names no recording, Enter brings the chart into view with the points ringed; the focus going anywhere but the chart, or Escape, takes them away", async ({ page }) => {
  await open(page);
  const c = page.locator("#c");
  await expect(c).not.toBeInViewport();
  const ours = page.locator("#ours");
  await ours.focus();
  await expect(rings(page)).toHaveCount(2);
  await page.keyboard.press("Enter");
  await expect(c).toBeInViewport();
  expect(await popOpen(ours)).toBe(false);
  await expect(rings(page)).toHaveCount(2);
  expect(await marked(page, "data-ringed")).toEqual(["clang@1", "clang@50"]);
  // The focus moving on to anything but the chart takes them away, held as they are, whether a script
  // moves it, as here, or the keys do, below.
  await page.locator("#after").evaluate((a) => (a as HTMLElement).focus());
  await expect(rings(page)).toHaveCount(1);
  expect(await marked(page, "data-ringed")).toEqual(["clang@1"]);
  // The focus going to the chart keeps them while the reader reads it, and leaving it for anything
  // else takes them away.
  await ours.focus();
  await expect(rings(page)).toHaveCount(2);
  await c.focus();
  await expect(readout(page)).toContainText("50 MHz");
  await expect(rings(page)).toHaveCount(2);
  await page.keyboard.press("Tab");
  await expect(page.locator("#after")).toBeFocused();
  await expect(rings(page)).toHaveCount(1);
  // Escape takes away rings Enter held.
  await ours.focus();
  await page.keyboard.press("Enter");
  await expect(rings(page)).toHaveCount(2);
  await page.keyboard.press("Escape");
  await expect(rings(page)).toHaveCount(1);
  // A point lit that names no recording: the evidence chart comes into view.
  await page.evaluate(() => scrollTo(0, 0));
  const steps = page.locator("#steps");
  await steps.focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(steps.locator(".point[data-lit]")).toHaveText("A 150.0 kHz");
  await page.keyboard.press("Enter");
  await expect(page.locator("#e")).toBeInViewport();
  await expect(page.locator('#e svg circle[r="9"]')).toHaveCount(3);
  await expect(page.locator("#v")).not.toHaveAttribute("open", "");
});

test("a click on a listed point opens its recording, and a click on the phrase brings the chart into view; a press elsewhere then clears the rings, and one on the chart doesn't", async ({ page }) => {
  await open(page);
  const steps = page.locator("#steps");
  await steps.hover();
  const first = steps.locator(".point").first();
  await expect(first).toBeVisible();
  // Down into the popover, within the grace a mouse has to cross to it.
  const b = (await first.boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 4 });
  await expect(first).toHaveAttribute("data-lit", "");
  await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2);
  await expect(page.locator("#v")).toHaveAttribute("open", "");
  await page.evaluate(() => scrollTo(0, 0));
  const theirs = page.locator("#theirs");
  await theirs.click();
  await expect(page.locator("#c")).toBeInViewport();
  await expect(rings(page)).toHaveCount(2);
  // The mouse has left the phrase as the page scrolled.
  await page.mouse.move(5, 5);
  await page.waitForTimeout(400);
  await expect(rings(page)).toHaveCount(2);
  const plot = (await page.locator("#c svg.tw-plot").boundingBox())!;
  await page.mouse.click(plot.x + 100, plot.y + 100);
  await expect(rings(page)).toHaveCount(2);
  await page.mouse.click(plot.x + plot.width + 80, plot.y + 10);
  await expect(rings(page)).toHaveCount(1);
});

test("the chart marks its table: the picked setting's cells, another series' while one is picked, and the ringed figures; and adds nothing else", async ({ page }) => {
  await open(page);
  const bare = () =>
    page.locator("#t").evaluate((t) => {
      const copy = t.cloneNode(true) as HTMLElement;
      for (const el of copy.querySelectorAll("*")) for (const m of ["data-picked", "data-dimmed", "data-ringed"]) el.removeAttribute(m);
      return copy.outerHTML;
    });
  const before = await bare();
  const pick = (x: string | null, series: string | null) => page.locator("#c").evaluate((c, [x, s]) => (c as HTMLElement & { pick(x: string | null, s: string | null): void }).pick(x, s), [x, series] as const);
  await pick("20", "stock");
  expect(await marked(page, "data-picked")).toEqual(["@20", "clang@20", "gcc@20", "stock@20"]);
  expect(await marked(page, "data-dimmed")).toEqual(["clang", "gcc", ...["1", "2", "5", "10", "20", "30", "50"].flatMap((x) => [`clang@${x}`, `gcc@${x}`])]);
  expect(await marked(page, "data-ringed")).toEqual(["clang@1"]);
  await pick(null, "gcc");
  expect(await marked(page, "data-picked")).toEqual([]);
  expect(await marked(page, "data-dimmed")).toEqual(["clang", "stock", ...["1", "2", "5", "10", "20", "30", "50"].flatMap((x) => [`clang@${x}`, `stock@${x}`])]);
  await pick(null, null);
  expect(await marked(page, "data-dimmed")).toEqual([]);
  // A highlight the page sets rings its figure in the table too.
  await page.locator("#c").evaluate((c) => c.setAttribute("highlight", "stock@5 limits"));
  await expect.poll(() => marked(page, "data-ringed")).toEqual(["stock@5"]);
  expect(await bare()).toBe(before);
  // Another table takes the marks, and the first is left as the page wrote it.
  await page.locator("#c").evaluate((c) => c.removeAttribute("table"));
  expect(await marked(page, "data-ringed")).toEqual([]);
});

test("pointing at a figure picks its setting and series in the chart, a header its series, a setting's cell its setting; the mouse leaving the table clears", async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const w = window as unknown as { picks: unknown[] };
    w.picks = [];
    document.addEventListener("tickwave-pick", (e) => w.picks.push((e as CustomEvent).detail));
  });
  await page.locator('#t td[data-ref="stock@20"]').hover();
  await expect(readout(page)).toContainText("20 MHz");
  await expect(page.locator('#c g.tw-series[data-series="clang"]')).toHaveAttribute("opacity", "0.2");
  expect(await marked(page, "data-picked")).toEqual(["@20", "clang@20", "gcc@20", "stock@20"]);
  await page.locator('#t th[data-ref="gcc"]').hover();
  // A hidden series draws while it is picked.
  await expect(page.locator('#c g.tw-series[data-series="gcc"]')).toHaveCount(1);
  expect(await marked(page, "data-picked")).toEqual([]);
  await page.locator('#t td[data-ref="@5"]').hover();
  await expect(readout(page)).toContainText("5 MHz");
  await expect(page.locator('#c g.tw-series[data-series="clang"]')).not.toHaveAttribute("opacity", /./);
  // Over the caption, which names nothing, the pick stays.
  await page.locator("#t caption").hover();
  await expect(readout(page)).toContainText("5 MHz");
  await page.mouse.move(5, 5);
  await expect(readout(page)).toBeEmpty();
  expect(await marked(page, "data-picked")).toEqual([]);
  expect(await page.evaluate(() => (window as unknown as { picks: unknown[] }).picks)).toEqual([
    { x: "20", series: "stock" },
    { x: null, series: "gcc" },
    { x: "5", series: null },
    { x: null, series: null },
  ]);
});

test("the table's cells take no tab stops: the focus goes from the chart past them", async ({ page }) => {
  await open(page);
  await page.locator("#t td").first().hover();
  await page.locator("#c").focus();
  await page.keyboard.press("Tab");
  await expect(page.locator("#after")).toBeFocused();
  expect(await page.locator("#t [tabindex]").count()).toBe(0);
});

test("focus on the chart picks the last setting, the arrows step from there, and blur clears it unless `selected` holds a pick", async ({ page }) => {
  await open(page);
  const c = page.locator("#c");
  await page.locator("#before").focus();
  await page.keyboard.press("Tab");
  await expect(c).toBeFocused();
  await expect(readout(page)).toContainText("50 MHz");
  expect(await marked(page, "data-picked")).toEqual(["@50", "clang@50", "gcc@50", "stock@50"]);
  await page.keyboard.press("ArrowLeft");
  await expect(readout(page)).toContainText("30 MHz");
  await page.keyboard.press("Tab");
  await expect(page.locator("#after")).toBeFocused();
  await expect(readout(page)).toBeEmpty();
  expect(await marked(page, "data-picked")).toEqual([]);
  // With `selected`, the focus finds its pick, and blur leaves it.
  await c.evaluate((c) => c.setAttribute("selected", "10"));
  await c.focus();
  await expect(readout(page)).toContainText("10 MHz");
  await page.keyboard.press("ArrowRight");
  await expect(readout(page)).toContainText("20 MHz");
  await page.locator("#after").focus();
  await expect(readout(page)).toContainText("20 MHz");
  expect(await marked(page, "data-picked")).toEqual(["@20", "clang@20", "gcc@20", "stock@20"]);
});

test("without scripts, a reference reads as its text", async ({ browser }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto(`${ORIGIN}${PAGE}`);
  await expect(page.locator("p.claim")).toHaveText("Verge writes at 2.9× the rate of NXP's firmware: 2,257.8 KiB/s at 50 MHz, against 666.7 KiB/s at 20 MHz.");
  await expect(page.locator("#both")).toBeVisible();
  await context.close();
});
