// A decoded view's side panel, on e2e/pages/view.html: SWD over the fixtures scripts/generate.ts
// writes, with a decode record (decoding.record.tickwave) and without (decoding.bundle.tickwave);
// the panel's tabs and keys, the moves its actions make, `selectedItem` set by citation,
// `decoders` and `tickwave-decode`, and the line on the decode record.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";

const VIEW = "/e2e/pages/view.html";
const RECORD = "fixtures/decoding.record.tickwave";
const BUNDLE = "fixtures/decoding.bundle.tickwave";
const LONG = "fixtures/swd-long.tickwave";
const CLI = "../target/release/tickwave";

test.skip(![RECORD, BUNDLE, LONG, CLI].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

/** The capture's first read, the transfer that reads DPIDR, and the next, a write, past it. */
const READ = { start: 377_000_000, end: 377_150_000 };
const READ_LABEL = "Read DP 0x00: OK, 0x6BA02477";

/** Records every `tickwave-item` and `tickwave-decode` the view fires, and what the page copies. */
async function listen(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as { items: unknown[]; decodes: unknown[]; copied: string[] };
    w.items = [];
    w.decodes = [];
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void w.copied.push(t) } });
    document.addEventListener("DOMContentLoaded", () => {
      const v = document.querySelector("#v")!;
      v.addEventListener("tickwave-item", (e) => w.items.push((e as CustomEvent).detail));
      v.addEventListener("tickwave-decode", (e) => w.decodes.push((e as CustomEvent).detail));
    });
  });
}

const seen = <T>(page: Page, what: "items" | "decodes" | "copied") => page.evaluate((k) => (window as unknown as Record<string, unknown[]>)[k], what) as Promise<T[]>;

async function open(page: Page, query: string): Promise<Locator> {
  await listen(page);
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  return view;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const win = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const item = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string; kind: string; start: number; end: number; label: string } | null }).selectedItem);
const active = (view: Locator) => view.evaluate((v) => {
  const a = v.shadowRoot!.activeElement as HTMLElement | null;
  return a ? `${a.getAttribute("role") ?? a.className}:${a.textContent?.trim()}` : null;
});

/** Clicks the first track's first lane at tick `t`: the lane just under the channel rows. */
async function clickTrack(page: Page, view: Locator, t: number): Promise<void> {
  const at = await view.evaluate((v, t) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    const [a, b] = [c.width * 0.4, c.width * 0.6];
    const [ta, tb] = [tickAt(a), tickAt(b)];
    const handles = [...v.shadowRoot!.querySelectorAll<HTMLElement>('[part="row-handle"]')];
    return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + handles.at(-1)!.offsetTop + 16 };
  }, t);
  await page.mouse.click(at.x, at.y);
}

/** The item selected, once the decode has told it. */
async function picked(view: Locator): Promise<{ citation: string; kind: string; start: number; end: number; label: string }> {
  await expect.poll(() => item(view)).not.toBeNull();
  return (await item(view))!;
}

const canvasTop = (view: Locator) => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect().top);

test("a click on a box opens the panel under the rows at the item, which stays put as the view grows; its copies take the citation and the tab", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const panel = view.locator(".panel");
  await expect(panel).toBeHidden();
  const [top, height] = [await canvasTop(view), await view.evaluate((v) => (v as HTMLElement).offsetHeight)];
  await clickTrack(page, view, 377_120_000);
  await expect(panel).toBeVisible();
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Selected");
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  const citation = (await panel.locator(".citation").textContent())!;
  expect(citation).toMatch(/^wire\/transfer\/\d+$/);
  expect(await canvasTop(view)).toBe(top);
  expect(await view.evaluate((v) => (v as HTMLElement).offsetHeight)).toBeGreaterThan(height + 12 * 18);
  expect(await win(view)).toEqual(READ);
  expect(await item(view)).toMatchObject({ citation, label: READ_LABEL });
  await panel.getByRole("button", { name: "copy", exact: true }).click();
  await panel.getByRole("button", { name: "copy item" }).click();
  const copied = await seen<string>(page, "copied");
  expect(copied[0]).toBe(citation);
  expect(copied[1].split("\n")).toContain(citation);
  expect(copied[1].split("\n")[0]).toBe(READ_LABEL);
});

test("Close collapses the panel to its tabs and becomes Open where it was; the selection stays, and a click on a box opens it again", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const control = view.locator(".panel .collapse");
  const word = control.locator(".shown");
  await expect(word).toHaveText("Close");
  await expect(control).toHaveAccessibleName("Close the panel");
  const at = await control.boundingBox();
  await control.click();
  await expect(word).toHaveText("Open");
  await expect(control).toHaveAccessibleName("Open the panel");
  await expect(control).toHaveAttribute("aria-expanded", "false");
  await expect(view.locator(".panel .body")).toBeHidden();
  await expect(view.locator("[role=tablist]")).toBeVisible();
  expect(await control.boundingBox()).toEqual(at);
  expect((await item(view))?.label).toBe(READ_LABEL);
  await control.click();
  await expect(view.locator(".panel .body")).toBeVisible();
  await control.click();
  await clickTrack(page, view, 377_120_000);
  await expect(view.locator(".panel .body")).toBeVisible();
  await expect(word).toHaveText("Close");
});

test("--tickwave-panel-lines sets the panel's lines, read again as the view resizes", async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 900 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("--tickwave-panel-lines: 5")}`);
  await clickTrack(page, view, 377_120_000);
  const body = view.locator(".panel .body");
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBe(5 * 18);
  // A page's rule changing it with the width takes effect on the resize.
  await view.evaluate((v) => (v as HTMLElement).style.setProperty("--tickwave-panel-lines", "8"));
  await page.setViewportSize({ width: 1000, height: 900 });
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBe(8 * 18);
});

/** The Panel button's box, and whether it says the panel is open. */
const panelButton = (view: Locator) => view.locator(".toolbar button.panel-open");

test("the Panel button opens the panel and puts it away, the selection kept and the button where it was; the body takes its content's height up to 24 lines", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  const panel = view.locator(".panel");
  const body = panel.locator(".body");
  const button = panelButton(view);
  await expect(button).toHaveText("Panel");
  await expect(button).toHaveAttribute("aria-expanded", "false");
  const at = await button.boundingBox();
  await button.click();
  await expect(panel).toBeVisible();
  await expect(button).toHaveAttribute("aria-expanded", "true");
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Selected");
  // Nothing selected: a line saying so, the body no taller.
  await expect(body).toContainText("Select an item");
  const short = await body.evaluate((b) => b.getBoundingClientRect().height);
  expect(short).toBeLessThan(3 * 18);
  // An item in full: taller, up to the limit. The panel is in sight, so the plot says nothing.
  await clickTrack(page, view, 377_120_000);
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBeGreaterThan(short);
  expect(await body.evaluate((b) => b.getBoundingClientRect().height)).toBeLessThanOrEqual(24 * 18);
  expect(await view.locator(".hint").textContent()).toBe("");
  // A window of more transfers than the limit holds: 24 lines.
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 379_000_000));
  await settled(view);
  await view.locator("[role=tab][data-tab=list]").click();
  await expect.poll(() => body.evaluate((b) => b.getBoundingClientRect().height)).toBe(24 * 18);
  await view.locator("[role=tab][data-tab=selected]").click();
  await button.click();
  await expect(panel).toBeHidden();
  await expect(button).toHaveAttribute("aria-expanded", "false");
  expect((await item(view))?.label).toBe(READ_LABEL);
  expect(await button.boundingBox()).toEqual(at);
  await button.click();
  await expect(panel.locator(".heading")).toHaveText(READ_LABEL);
});

test("the List's Copy copies the rows it shows as text, a header naming each column and then a row a line, the time a plain number of milliseconds, its columns tab-separated, and says it copied; Download saves the same; a filter leaves rows out of both", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=377000000%20379000000`);
  await clickTrack(page, view, 377_120_000);
  await view.locator("[role=tab][data-tab=list]").click();
  const body = view.locator(".panel .body");
  const picked = body.locator(".row.picked");
  await expect(picked).toBeVisible();
  const copy = body.getByRole("button", { name: "Copy", exact: true });
  await copy.click();
  await expect.poll(async () => (await seen<string>(page, "copied")).length).toBe(1);
  await expect(body.locator("[data-key='copy rows'] .held > span:not(.widest)")).toHaveText("Copied");
  const text = (await seen<string>(page, "copied"))[0];
  const lines = text.split("\n").slice(0, -1);
  expect(lines[0]).toBe("time (ms)\tkind\tlabel\tmarked");
  // Each time a plain ASCII number of milliseconds; a label keeps its own characters, as a WAIT
  // run's "µs" does.
  expect(lines.slice(1).filter((l) => !/^\d+\.\d+\t/.test(l))).toEqual([]);
  expect(lines.slice(1)).toHaveLength(Number(await picked.getAttribute("aria-setsize")));
  // The selected read's row: its start at 1 ns a tick, in milliseconds, then as the List shows it.
  const kind = picked.locator(".kind");
  const columns = [
    "377.094557",
    ...((await kind.count()) > 0 ? [await kind.textContent()] : []),
    await picked.locator(".label").textContent(),
    (await picked.locator(".mark").count()) > 0 ? "!" : "",
  ];
  expect(lines[Number(await picked.getAttribute("aria-posinset"))].split("\t")).toEqual(columns);
  expect(columns[columns.length - 2]).toBe(READ_LABEL);
  const download = page.waitForEvent("download");
  await body.getByRole("button", { name: "Download", exact: true }).click();
  const saved = await download;
  expect(saved.suggestedFilename()).toBe("wire.tsv");
  expect(readFileSync((await saved.path())!, "utf8")).toBe(text);
  // Transfers left out: the copy holds the other kinds' rows alone.
  await body.getByRole("button", { name: "transfer", exact: true }).click();
  await body.getByRole("button", { name: "Copy", exact: true }).click();
  await expect.poll(async () => (await seen<string>(page, "copied")).length).toBe(2);
  const rest = (await seen<string>(page, "copied"))[1].split("\n").slice(0, -1);
  expect(rest.length > 1 && rest.length < lines.length, `${rest.length} of ${lines.length}`).toBe(true);
  expect(rest.filter((l) => l.split("\t")[1] === "transfer")).toEqual([]);
});

test("zoomed out, the List says to zoom in, its Copy and Download disabled; a chip toggled with the keys keeps the focus, and Tab goes on to the next", async ({ page }) => {
  // swd-long's whole recording, whose transfers the window counts.
  const view = await open(page, "src=fixtures/swd-long.record.tickwave");
  await view.locator(".toolbar button.panel-open").click();
  await view.locator("[role=tab][data-tab=list]").click();
  const body = view.locator(".panel .body");
  await expect(body.locator(".note")).toHaveText("Zoom in to list items.");
  await expect(body.getByRole("button", { name: "Copy", exact: true })).toBeDisabled();
  await expect(body.getByRole("button", { name: "Download", exact: true })).toBeDisabled();
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(47_981_626, 48_041_626));
  await settled(view);
  await expect(body.getByRole("button", { name: "Copy", exact: true })).toBeEnabled();
  const chips = body.locator("button[data-key^='chip ']");
  const names = await chips.evaluateAll((bs) => bs.map((b) => (b as HTMLElement).dataset.key!));
  const at = names.indexOf("chip transfer");
  expect(at).toBeGreaterThan(-1);
  await chips.nth(at).focus();
  await page.keyboard.press("Enter");
  await expect(body.locator("button[data-key='chip transfer']")).toHaveAttribute("aria-pressed", "false");
  expect(await view.evaluate((v) => (v.shadowRoot!.activeElement as HTMLElement | null)?.dataset.key)).toBe("chip transfer");
  await page.keyboard.press("Tab");
  expect(await view.evaluate((v) => (v.shadowRoot!.activeElement as HTMLElement | null)?.dataset.key)).toBe(names[at + 1] ?? "chip marked only");
});

test("over a recording with nothing to decode, the Panel button opens the Decoders tab, which adds a decoder; no decode loads before it", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (r) => asked.push(r.url()));
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  expect(asked.filter((u) => u.includes("tickwave-decode"))).toEqual([]);
  await panelButton(view).click();
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Decoders");
  const body = view.locator(".panel .body");
  await expect(body).toContainText("Nothing decoded yet: add a decoder below.");
  await body.locator("button[data-key='add wire 0']").click();
  await body.locator(".adding").getByRole("button", { name: "add", exact: true }).click();
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { decoder: string }[] }).decoders.map((d) => d.decoder))).toEqual(["swd"]);
  await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText("Decoders");
  await expect(body.locator(".analysis .name")).toHaveText(["SWD"]);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("a tap on a box keeps the page where it is and says the details are below; the Panel button brings the panel into sight", async ({ page }) => {
    // Low on the page, as under a page's prose: its tracks on screen, its panel under the foot.
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-top: 480px")}`);
    const scrolled = () => page.evaluate(() => window.scrollY);
    const before = await scrolled();
    // The read's box in SWD's first lane: its track of five rows and the parts' row, 24 px each,
    // last before the axis and the 2 px over it.
    const at = await view.evaluate((v, t) => {
      const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
      const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
      const [a, b] = [c.width * 0.4, c.width * 0.6];
      const [ta, tb] = [tickAt(a), tickAt(b)];
      return { x: c.x + a + ((t - ta) / (tb - ta)) * (b - a), y: c.y + c.height - 26 - 6 * 24 + 12 };
    }, 377_120_000);
    await page.touchscreen.tap(at.x, at.y);
    await expect.poll(async () => (await item(view))?.label).toBe(READ_LABEL);
    const panel = view.locator(".panel");
    await expect(view.locator(".hint")).toHaveText("The item's details are below");
    await expect(view.locator(".hint")).toHaveClass(/shown/);
    expect(await scrolled()).toBe(before);
    expect(await panel.evaluate((p) => p.getBoundingClientRect().top)).toBeGreaterThanOrEqual(844);
    // Put away and opened again from the toolbar: the page scrolls to it.
    await panelButton(view).tap();
    await expect(panel).toBeHidden();
    await panelButton(view).tap();
    await expect.poll(() => panel.evaluate((p) => p.getBoundingClientRect().bottom)).toBeLessThanOrEqual(844);
    expect(await scrolled()).toBeGreaterThan(before);
  });
});

/** The box of the view's part `sel`, in the window. */
const rectOf = (view: Locator, sel: string) => view.evaluate((v, s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().toJSON() as DOMRect, sel);

for (const width of [1280, 390]) {
  test(`at ${width}, the toolbar sticks under the page's offset while the plot is on screen, its height and controls as they were, and goes with the plot once its foot passes the toolbar's`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-bottom: 1500px; --tickwave-toolbar-top: 40px")}`);
    await view.locator(".toolbar button.panel-open").click();
    await expect(view.locator(".panel")).toBeVisible();
    const [bar, fit] = [await rectOf(view, ".toolbar"), await rectOf(view, ".fit")];
    // The view's top 100 px past the offset: the toolbar at the offset, the plot still under it.
    await page.evaluate((y) => window.scrollBy(0, y), bar.top - 40 + 100);
    const stuck = await rectOf(view, ".toolbar");
    expect([stuck.top, stuck.height]).toEqual([40, bar.height]);
    expect((await rectOf(view, ".fit")).top - stuck.top).toBe(fit.top - bar.top);
    expect((await rectOf(view, ".plot")).bottom).toBeGreaterThan(stuck.bottom);
    // The plot's foot 50 px past the toolbar's: the toolbar goes with it, hiding none of its rows.
    await page.evaluate((y) => window.scrollBy(0, y), (await rectOf(view, ".plot")).bottom - stuck.bottom + 50);
    const [gone, plot] = [await rectOf(view, ".toolbar"), await rectOf(view, ".plot")];
    expect(gone.top).toBeLessThan(40);
    expect(gone.bottom).toBeLessThanOrEqual(plot.bottom + 0.5);
  });
}

test("the stuck toolbar has a hairline under it, taking no height: none at rest, there while rows pass under it, gone once the plot's foot carries it up", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const style = "margin-bottom: 1500px; --tickwave-toolbar-top: 40px; --hair: rgb(200, 0, 0)";
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent(style)}`);
  await view.locator(".toolbar button.panel-open").click();
  await expect(view.locator(".panel")).toBeVisible();
  const shadow = () => view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".toolbar")!).boxShadow);
  const bar = await rectOf(view, ".toolbar");
  expect(await shadow()).toBe("none");
  await page.evaluate((y) => window.scrollBy(0, y), bar.top - 40 + 100);
  await expect.poll(shadow).toContain("rgb(200, 0, 0)");
  const stuck = await rectOf(view, ".toolbar");
  expect([stuck.top, stuck.height]).toEqual([40, bar.height]);
  await page.evaluate((y) => window.scrollBy(0, y), (await rectOf(view, ".plot")).bottom - stuck.bottom + 50);
  await expect.poll(async () => (await rectOf(view, ".toolbar")).top).toBeLessThan(40);
  await expect.poll(shadow).toBe("none");
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect.poll(async () => (await rectOf(view, ".toolbar")).top).toBe(bar.top);
  await expect.poll(shadow).toBe("none");
});

test("--tickwave-toolbar-top: none keeps the toolbar in its place, top falling back to auto", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-bottom: 1500px; --tickwave-toolbar-top: none")}`);
  expect(await view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".toolbar")!).top)).toBe("auto");
  const bar = await rectOf(view, ".toolbar");
  await page.evaluate((y) => window.scrollBy(0, y), bar.top + 100);
  expect((await rectOf(view, ".toolbar")).top).toBeCloseTo(-100, 0);
});

test("the stuck toolbar takes the viewer's background, as a page sets it", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}&style=${encodeURIComponent("margin-bottom: 1500px")}`);
  await page.addStyleTag({ content: "body { background: rgb(250, 250, 250); } #v::part(viewer) { background: rgb(10, 20, 30); }" });
  const bar = await rectOf(view, ".toolbar");
  await page.evaluate((y) => window.scrollBy(0, y), bar.top + 100);
  expect((await rectOf(view, ".toolbar")).top).toBe(0);
  expect(await view.evaluate((v) => getComputedStyle(v.shadowRoot!.querySelector(".toolbar")!).backgroundColor)).toBe("rgb(10, 20, 30)");
});

for (const [width, under] of [
  [1280, true],
  [390, false],
] as const) {
  test(`on the Open page at ${width}, the toolbar sticks ${under ? "under the header" : "at the top, as the header scrolls away"}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await page.goto(`/dist/site/open.html?src=fixtures/identify-swd.tickwave`);
    const view = page.locator("tickwave-view");
    await expect.poll(() => view.evaluate((v) => v.shadowRoot!.querySelector("canvas")!.style.height), { timeout: 20_000 }).not.toBe("");
    await settled(view);
    await view.locator(".toolbar button.panel-open").click();
    await page.addStyleTag({ content: "body { padding-bottom: 1500px; }" });
    // The toolbar 20 px past where it sticks: the plot, a short one, still under it.
    const header = await page.locator("header").evaluate((h) => h.getBoundingClientRect().height);
    const bar = await rectOf(view, ".toolbar");
    await page.evaluate((y) => window.scrollBy(0, y), bar.top - (under ? header : 0) + 20);
    const top = (await rectOf(view, ".toolbar")).top;
    expect(top).toBeCloseTo(under ? await page.locator("header").evaluate((h) => h.getBoundingClientRect().bottom) : 0, 0);
    expect((await rectOf(view, ".plot")).bottom).toBeGreaterThan((await rectOf(view, ".toolbar")).bottom);
  });
}

test("the tabs are a tablist the arrows move along; Tab reaches it after the plot, and Escape gives the focus back to the plot", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await view.locator(".plot").focus();
  // Past the plot's own controls, its rows' handles, and before the readout.
  const stops: (string | null)[] = [];
  for (let k = 0; k < 20 && stops.at(-1) !== "tab:Selected"; k++) {
    await page.keyboard.press("Tab");
    stops.push(await active(view));
  }
  expect(stops.at(-1)).toBe("tab:Selected");
  expect(stops.slice(0, -1).every((s) => s?.startsWith("separator:") || s?.startsWith("scale"))).toBe(true);
  for (const [key, tab] of [["ArrowRight", "List"], ["ArrowRight", "Text"], ["ArrowRight", "Decoders"], ["ArrowRight", "Selected"], ["End", "Decoders"], ["ArrowLeft", "Text"], ["Home", "Selected"]]) {
    await page.keyboard.press(key);
    expect(await active(view)).toBe(`tab:${tab}`);
    await expect(view.locator("[role=tab][aria-selected=true]")).toHaveText(tab);
    await expect(view.locator("[role=tabpanel]")).toHaveAttribute("aria-labelledby", `panel-tab-${tab.toLowerCase()}`);
  }
  await page.keyboard.press("Tab");
  expect(await active(view)).toMatch(/^collapse/);
  await page.keyboard.press("Escape");
  expect(await active(view)).toMatch(/^group:/);
  // The Text tab, where no analysis declares its text.
  await view.locator("[role=tab]", { hasText: "Text" }).click();
  await expect(view.locator(".panel .note")).toHaveText("No analysis here reads as text.");
});

test("in List, up and down move along the rows and Enter selects one, the plot moving to it, keeping its span, where it is off screen", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await view.locator("[role=tab]", { hasText: "List" }).click();
  const rows = view.locator("[role=listbox]");
  await expect(rows.locator("[role=option][aria-selected=true]")).toHaveAttribute("aria-label", new RegExp(READ_LABEL.replace(/[()]/g, "\\$&")));
  await rows.focus();
  // The selection's row, then down to the first row past the window: a row's time is its start.
  const startOf = async () => {
    const id = await rows.getAttribute("aria-activedescendant");
    const label = await rows.locator(`#${id}`).getAttribute("aria-label");
    return { label: label!, ms: parseFloat(label!) };
  };
  let row = await startOf();
  while (row.ms * 1e6 < READ.end) {
    await page.keyboard.press("ArrowDown");
    row = await startOf();
  }
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowDown");
  expect((await startOf()).label).toBe(row.label);
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(view))?.start).toBe(Math.round(row.ms * 1e6));
  const w = await win(view);
  const it = (await item(view))!;
  expect(w.end - w.start).toBeCloseTo(READ.end - READ.start, 0);
  expect(it.start).toBeGreaterThanOrEqual(w.start);
  expect(it.end).toBeLessThanOrEqual(w.end);
  expect(row.label).toContain(it.label);
});

test("next and previous step through the kind, moving the plot to an item off screen; a click on a track never moves it", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  expect(await win(view)).toEqual(READ);
  const next = view.locator(".panel .next");
  const place = await next.boundingBox();
  await next.click();
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(READ.end);
  const second = (await item(view))!;
  const w = await win(view);
  expect(w.end - w.start).toBeCloseTo(READ.end - READ.start, 0);
  expect((second.start + second.end) / 2).toBeCloseTo((w.start + w.end) / 2, -1);
  // Previous and next stay where they were pressed.
  expect(await next.boundingBox()).toEqual(place);
  await view.locator(".panel .previous").click();
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
  expect((await win(view)).start).toBeLessThanOrEqual(first.start);
  // A click on a box the window cuts off, as a panel action would bring into view, moves nothing.
  const cut = { start: first.start - 100_000, end: Math.round((first.start + first.end) / 2) };
  await view.evaluate((v, w) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(w.start, w.end), cut);
  await view.evaluate((v) => void ((v as unknown as { selectedItem: string | null }).selectedItem = null));
  await settled(view);
  await clickTrack(page, view, (first.start + cut.end) / 2);
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
  await page.waitForTimeout(300);
  expect(await win(view)).toEqual(cut);
});

test("a reader and a link select the item they name: a transfer's ADIv5 access, and back; the link reads as its item, its citation on hover", async ({ page }) => {
  const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", LONG], { encoding: "utf8" }))![0];
  const sidecar = [
    'format = "tickwave-annotations/1.1"',
    `recording_id = "${id}"`,
    "",
    "[[decode]]",
    'id = "wire"',
    'decoder = "swd"',
    "version = 1",
    'inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }',
    "",
    "[[decode]]",
    'id = "adi"',
    'decoder = "adiv5"',
    "version = 1",
    'inputs = { transfers = { analysis = "wire" } }',
  ].join("\n");
  await page.route("**/fixtures/adi.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: sidecar }));
  const view = await open(page, `src=${LONG}&annotations=fixtures/adi.annotations.toml&window=0%2060000`);
  await clickTrack(page, view, 8_000);
  const transfer = await picked(view);
  expect(transfer.citation).toMatch(/^wire\/transfer\//);
  const reader = view.locator(".panel details.reader");
  await expect(reader).toHaveCount(1);
  await reader.locator("summary").click();
  await reader.getByRole("button", { name: "select it" }).click();
  await expect.poll(async () => (await item(view))?.citation).toMatch(/^adi\//);
  const link = view.locator(".panel .links button.link").filter({ has: page.locator(`[title="${transfer.citation}"]`) });
  await expect(link).toHaveText(`the SWD transfer ${transfer.label}`);
  await expect(link).toHaveText(/^the SWD transfer (Read|Write) (AP|DP) 0x[0-9A-F]{2}: OK/);
  await link.click();
  await expect.poll(async () => (await item(view))?.citation).toBe(transfer.citation);
});

test("selectedItem set to a citation selects it, moving the plot there; one naming nothing, or nothing at its anchor, leaves it null, tells the page, and the panel says why", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  await view.locator(".panel .next").click();
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(READ.end);
  const second = (await item(view))!;
  await view.locator(".panel .previous").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(second.citation);
  await settled(view);
  const items = (await seen(page, "items")).length;
  const set = (c: string | null) => view.evaluate((v, c) => void ((v as unknown as { selectedItem: string | null }).selectedItem = c), c);
  await set(second.citation);
  await expect.poll(async () => (await item(view))?.citation).toBe(second.citation);
  const w = await win(view);
  expect(second.start).toBeGreaterThanOrEqual(w.start);
  expect(second.end).toBeLessThanOrEqual(w.end);
  expect((await seen<{ citation: string }>(page, "items")).at(-1)?.citation).toBe(second.citation);
  // Nothing the decode binds: null, told; and told again while it is already null.
  await set("nowire/transfer/1");
  await expect.poll(async () => (await seen(page, "items")).length).toBe(items + 2);
  expect((await seen(page, "items")).at(-1)).toBeNull();
  expect(await item(view)).toBeNull();
  await expect(view.locator(".panel .note")).toHaveText('nowire/transfer/1: its analysis "nowire" isn\'t decoded');
  await set("wire/transfer/2");
  await expect.poll(async () => (await seen(page, "items")).length, { timeout: 20_000 }).toBe(items + 3);
  expect((await seen(page, "items")).at(-1)).toBeNull();
  await expect(view.locator(".panel .note")).toHaveText(/^wire\/transfer\/2: missing, /);
  await set(null);
  expect(await item(view)).toBeNull();
});

test("selectedItem set before the view's decode binds selects the item once it has", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const citation = (await picked(view)).citation;
  await page.goto("about:blank");
  await listen(page);
  await page.goto(`${VIEW}?src=${RECORD}`);
  const closed = page.locator("#v");
  await closed.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
  expect(await item(closed)).toBeNull();
  await closed.evaluate((v) => ((v as unknown as { open: boolean }).open = true));
  await expect.poll(async () => (await item(closed))?.citation, { timeout: 20_000 }).toBe(citation);
  await expect(closed.locator(".panel")).toBeVisible();
  await expect(closed.locator(".panel .heading")).toHaveText(READ_LABEL);
});

test("decoders says where each analysis's result comes from, and tickwave-decode fires as the view binds and as the pass finishes", async ({ page }) => {
  const view = await open(page, `src=${RECORD}`);
  const decoders = await view.evaluate((v) => (v as unknown as { decoders: unknown }).decoders);
  expect(decoders).toEqual([{ id: "wire", decoder: "swd", settings: expect.any(Object), from: "record", why: null }]);
  await expect.poll(async () => (await seen(page, "decodes")).length).toBe(1);
  expect((await seen(page, "decodes"))[0]).toEqual(decoders);

  await page.goto("about:blank");
  const plain = await open(page, `src=${BUNDLE}`);
  const passed = await plain.evaluate((v) => (v as unknown as { decoders: unknown }).decoders);
  expect(passed).toEqual([{ id: "wire", decoder: "swd", settings: expect.any(Object), from: "pass", why: "decode record: none" }]);
  // Once as it binds, once more as its pass finishes; never as the reader pans.
  await expect.poll(async () => (await seen(page, "decodes")).length, { timeout: 20_000 }).toBe(2);
  await plain.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(377_000_000, 377_150_000));
  await settled(plain);
  await page.waitForTimeout(300);
  expect((await seen(page, "decodes")).length).toBe(2);
});

test("without a record, a line between the toolbar and the plot says so with the pass's progress, from the first frame, and stays as the pass finishes; with one, none", async ({ page }) => {
  const record = await open(page, `src=${RECORD}`);
  await expect(record.locator(".record-line")).toBeHidden();

  await page.goto("about:blank");
  // Every frame from the first drawn: the line, and the view's height.
  await page.addInitScript(() => {
    const frames: [string, number][] = [];
    (window as unknown as { frames: typeof frames }).frames = frames;
    const watch = () => {
      const v = document.querySelector("#v") as HTMLElement | null;
      const root = v?.shadowRoot;
      if (root && root.querySelector("canvas")!.style.height !== "") {
        const line = root.querySelector<HTMLElement>(".record-line")!;
        frames.push([line.hidden ? "" : line.textContent!, v!.offsetHeight]);
      }
      requestAnimationFrame(watch);
    };
    requestAnimationFrame(watch);
  });
  const plain = await open(page, `src=${BUNDLE}`);
  const line = plain.locator(".record-line");
  await expect(line).toHaveText("Decoded from the start, as the recording has no decode record", { timeout: 20_000 });
  await expect(line).toHaveAttribute("title", "decode record: none; decoded");
  await expect(line).not.toHaveAttribute("aria-live");
  const frames = await page.evaluate(() => (window as unknown as { frames: [string, number][] }).frames);
  expect(frames[0][0]).toMatch(/^(Decoding from the start, \d+ %|Decoded from the start), as the recording has no decode record$/);
  expect(new Set(frames.map(([, h]) => h)).size).toBe(1);
  // Between the toolbar and the plot.
  const order = await plain.evaluate((v) => [...v.shadowRoot!.querySelector(".stage")!.children].map((c) => c.className.split(" ")[0]));
  expect(order.indexOf("record-line")).toBe(order.indexOf("toolbar") + 1);
  expect(order.indexOf("plot")).toBe(order.indexOf("record-line") + 1);
});

const setItem = (view: Locator, to: string | { citation: string } | null) =>
  view.evaluate((v, to) => void ((v as unknown as { selectedItem: unknown }).selectedItem = to), to);

test("selectedItem set from the whole recording, without a record, selects a transfer or a part by showing a window the decode derives; an anchor with no item is still missing", async ({ page }) => {
  const cases = [
    [BUNDLE, ["wire/transfer/377095057", "wire/request/377095057"]],
    ["fixtures/swd-long.bundle.tickwave", ["wire/transfer/20020917", "wire/data/113084"]],
  ] as const;
  for (const [src, citations] of cases) {
    for (const citation of citations) {
      await page.goto("about:blank");
      const view = await open(page, `src=${src}`);
      const whole = await win(view);
      await setItem(view, citation);
      await expect.poll(async () => (await item(view))?.citation, { timeout: 20_000, message: `${src} ${citation}` }).toBe(citation);
      const w = await win(view);
      const it = (await item(view))!;
      expect(w.end - w.start, `${src} ${citation}`).toBeLessThan(whole.end - whole.start);
      expect(it.start).toBeGreaterThanOrEqual(w.start);
      expect(it.end).toBeLessThanOrEqual(w.end);
    }
  }
  await page.goto("about:blank");
  const view = await open(page, `src=${BUNDLE}`);
  await setItem(view, "wire/transfer/2");
  await expect.poll(async () => (await seen(page, "items")).length, { timeout: 20_000 }).toBe(1);
  expect(await item(view)).toBeNull();
  await expect(view.locator(".panel .note")).toHaveText(/^wire\/transfer\/2: missing, /);
});

/** `citation` set as the view's selectedItem as the page loads, before the decode binds. Every
 * window the view asks of the decode worker waits until the first citation asked is answered, as
 * where the citation reaches the worker first; each citation asked is recorded with the width it
 * carried. With `strip`, the first goes without the view's window, as a worker would answer it
 * for 1000 points. */
async function citeFirst(page: Page, citation: string, strip: boolean): Promise<void> {
  await page.addInitScript(
    ([citation, strip]) => {
      const w = window as unknown as { cites: (number | null)[] };
      w.cites = [];
      const post = Worker.prototype.postMessage;
      let first: number | null = null;
      let answered = false;
      const held: (() => void)[] = [];
      Worker.prototype.postMessage = function (this: Worker, m: unknown, ...rest: unknown[]) {
        const msg = m as { op?: string; id?: number; window?: { width: number } };
        const send = (x: unknown) => (post as (...a: unknown[]) => void).call(this, x, ...rest);
        if (msg?.op === "window" && !answered) {
          held.push(() => send(m));
          return;
        }
        if (msg?.op === "cite") {
          w.cites.push(strip && first === null ? null : (msg.window?.width ?? null));
          if (first === null) {
            first = msg.id!;
            const done = (e: MessageEvent) => {
              if ((e.data as { id?: number } | null)?.id !== first) return;
              this.removeEventListener("message", done);
              answered = true;
              for (const f of held.splice(0)) f();
            };
            this.addEventListener("message", done);
            if (strip) {
              const { window: _, ...without } = msg;
              send(without);
              return;
            }
          }
        }
        send(m);
      };
      document.addEventListener("DOMContentLoaded", () => void ((document.querySelector("#v") as unknown as { selectedItem: string }).selectedItem = citation));
    },
    [citation, strip] as const,
  );
}

/** The item selected once the citation settles, or the panel's note on why none is. */
const citedOrWhy = async (view: Locator) => (await item(view))?.citation ?? (await view.locator(".panel .note").textContent());

// swd-long's record draws a window of 12 ms, which a citation from the whole recording answers for
// 1000 points, at the plot's 257 points: the decode derives none of it.
test.describe("a citation on a view about 240 px wide", () => {
  test.use({ viewport: { width: 390, height: 900 } });
  const CITATION = "wire/transfer/20020917";

  test("set as the view opens, and reaching the decode before the view's window, selects its item, asked with the view's width", async ({ page }) => {
    await citeFirst(page, CITATION, false);
    const view = await open(page, "src=fixtures/swd-long.record.tickwave");
    await expect.poll(() => citedOrWhy(view), { timeout: 20_000 }).toBe(CITATION);
    const cites = await page.evaluate(() => (window as unknown as { cites: (number | null)[] }).cites);
    // The plot's width, a little under the view's 374 px less its names column.
    expect(cites[0]).toBeGreaterThan(200);
    expect(cites[0]).toBeLessThan(300);
    // Answered for that width at once: the item is in the first window the view shows for it.
    expect(cites).toHaveLength(2);
  });

  test("answered first for 1000 points, the view follows the narrower window the decode answers then, and selects the item", async ({ page }) => {
    await citeFirst(page, CITATION, true);
    const view = await open(page, "src=fixtures/swd-long.record.tickwave");
    await expect.poll(() => citedOrWhy(view), { timeout: 20_000 }).toBe(CITATION);
    const cites = await page.evaluate(() => (window as unknown as { cites: (number | null)[] }).cites);
    expect(cites[0]).toBeNull();
    expect(cites).toHaveLength(3);
  });

  test("an anchor with no item is missing once the window the decode answers stops changing", async ({ page }) => {
    await citeFirst(page, "wire/transfer/2", false);
    const view = await open(page, "src=fixtures/swd-long.record.tickwave");
    await expect(view.locator(".panel .note")).toHaveText(/^wire\/transfer\/2: missing, /, { timeout: 20_000 });
    await settled(view);
    // The first answer's window, shown and decoded, then the same window again: no third.
    expect(await page.evaluate(() => (window as unknown as { cites: unknown[] }).cites)).toHaveLength(2);
  });
});

test("selectedItem takes another view's selectedItem, and keeps its value while a set is under way", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  await view.locator(".panel .next").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(first.citation);
  const second = (await item(view))!;
  // The previous one back, as the object the getter gave: until it is found, the getter gives the
  // one selected.
  const during = await view.evaluate((v, to) => {
    const e = v as unknown as { selectedItem: unknown };
    e.selectedItem = to;
    return (e.selectedItem as { citation: string } | null)?.citation ?? null;
  }, first);
  expect(during).toBe(second.citation);
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
});

test("Enter on previous back to the first item, and again there, where it looks past the window and finds none: previous is disabled, the plot says so, the window is as it was, and the focus is on the Selected tab", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  await view.locator(".panel .next").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(first.citation);
  const there = await win(view);
  await view.locator(".panel .previous").focus();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(view))?.citation).toBe(first.citation);
  await settled(view);
  // Its row holds a line reset and a select before it, so previous may find one.
  await expect(view.locator(".panel .previous")).toBeEnabled();
  const back = await win(view);
  await page.keyboard.press("Enter");
  await expect(view.locator(".panel .previous")).toBeDisabled({ timeout: 20_000 });
  await expect(view.locator(".hint")).toHaveText("No previous transfer found past this one");
  expect(await win(view)).toEqual(back);
  expect(there).not.toEqual(back);
  expect((await item(view))?.citation).toBe(first.citation);
  expect(await active(view)).toBe("tab:Selected");
});

test.describe("at 390", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("in the Decoders tab, an analysis's decoder and record lines wrap rather than lose their ends", async ({ page }) => {
    const recipe =
      '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
      '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n\n' +
      '[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adi" } }\n';
    const view = await open(page, "src=fixtures/identify-swd.tickwave");
    await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), recipe);
    await view.locator(".toolbar button.panel-open").click();
    await view.locator("[role=tab][data-tab=decoders]").click();
    const lines = view.locator(".panel .analysis .quiet.line");
    await expect(lines.filter({ hasText: "From the pass" })).toHaveCount(3, { timeout: 20_000 });
    const cut = await lines.evaluateAll((ls) => ls.filter((l) => l.scrollWidth > l.clientWidth + 1).map((l) => l.textContent));
    expect(cut).toEqual([]);
  });

  test("the Text tab wraps a long line onto the rows under it, which carry no time, and no row runs past the panel's edge", async ({ page }) => {
    const recipe =
      '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
      '[[decode]]\nid = "adi"\ndecoder = "adiv5"\nversion = 1\ninputs = { transfers = { analysis = "wire" } }\n\n' +
      '[[decode]]\nid = "mem"\ndecoder = "mem-ap"\nversion = 1\ninputs = { accesses = { analysis = "adi" } }\n';
    const view = await open(page, `src=${RECORD}`);
    await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), recipe);
    await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length)).toBe(3);
    await settled(view);
    await view.locator(".toolbar button.panel-open").click();
    await view.locator("[role=tab][data-tab=text]").click();
    const rows = view.locator(".panel .rows.text .row");
    await expect(rows.first()).toBeVisible({ timeout: 20_000 });
    const laid = await view.locator(".panel .rows.text").evaluate((box) => {
      const edge = box.getBoundingClientRect().right;
      return [...box.querySelectorAll(".row")].map((r) => ({
        time: r.querySelector(".time")!.textContent,
        right: r.querySelector(".label")!.getBoundingClientRect().left + (r.querySelector(".label") as HTMLElement).scrollWidth,
        edge,
      }));
    });
    expect(laid.filter((r) => r.right > r.edge + 1), JSON.stringify(laid.slice(0, 3))).toEqual([]);
    expect(laid.some((r) => r.time === ""), "a line wraps onto a row of its own").toBe(true);
  });
});

test("the Text tab's time column is as wide as the recording's length reads, so a 641 µs recording's times fill it", async ({ page }) => {
  const recipe = readFileSync("fixtures/jtag-dap.recipe.toml", "utf8");
  const view = await open(page, "src=fixtures/jtag-dap.record.tickwave");
  // No tables: the Panel button binds a decode of none, which the recipe then sets.
  await view.locator(".toolbar button.panel-open").click();
  await expect(view.locator(".panel .body")).toContainText("Nothing decoded yet");
  await view.evaluate((v, r) => void ((v as unknown as { recipe: string }).recipe = r), recipe);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length), { timeout: 20_000 }).toBe(4);
  await settled(view);
  await view.locator("[role=tab][data-tab=text]").click();
  await expect(view.locator(".panel .rows.text .row").first()).toBeVisible({ timeout: 20_000 });
  // The column, and the widest time drawn in it, by its text's own box.
  const [column, widest] = await view.locator(".panel .rows.text").evaluate((box) => {
    const range = document.createRange();
    const widths = [...box.querySelectorAll(".row .time")].filter((t) => t.textContent).map((t) => {
      range.selectNodeContents(t);
      return range.getBoundingClientRect().width;
    });
    return [parseFloat((box as HTMLElement).style.getPropertyValue("--time-width")), Math.max(...widths)];
  });
  // Times in µs to the nanosecond, as the length's "641.200 µs" reads, not "000.000000 ms".
  expect(column - widest, `${column} for ${widest}`).toBeGreaterThanOrEqual(0);
  expect(column - widest, `${column} for ${widest}`).toBeLessThan(2);
});

test("the stepper goes on from the selected item where an annotation of its kind names it: with the second of three selected, › goes to the third", async ({ page }) => {
  const reads = ["wire/transfer/377095057", "wire/transfer/377230978", "wire/transfer/377278181"];
  const text =
    '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n' +
    reads.map((r, i) => `\n[[annotation]]\nid = "read-${i + 1}"\nref = "${r}"\nkind = "read"\nlabel = "Read ${i + 1}"\n`).join("");
  // identify-swd's own sidecar's head, at the version that holds decode tables.
  const head = readFileSync("fixtures/identify-swd.annotations.toml", "utf8").split("\n").slice(0, 3).join("\n").replace('"tickwave-annotations/1"', '"tickwave-annotations/1.1"');
  const view = await open(page, "src=fixtures/identify-swd.tickwave");
  await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), `${head}\n\n${text}`);
  await expect(view.locator("select.kind")).toHaveValue("read");
  await settled(view);
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), reads[1]);
  await expect.poll(() => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation)).toBe(reads[1]);
  await expect(view.locator(".steps .count")).toHaveText("2 of 3");
  await view.locator(".steps .next").click();
  await expect(view.locator(".steps .count")).toHaveText("3 of 3");
  const w = await view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  expect(w.start <= 377_277_681 && 377_323_683 <= w.end, JSON.stringify(w)).toBe(true);
});

test("previous and next reach past a narrow window's items: next finds the following WAIT, previous comes back", async ({ page }) => {
  // The first WAIT, the window round it no wider than it, so the window's items hold no other.
  const wait = { citation: "wire/wait/379057159", start: 379_057_159, end: 379_068_160 };
  const view = await open(page, `src=${RECORD}&window=${wait.start - 2_000}%20${wait.end + 2_000}`);
  const selected = () => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string; kind: string; start: number } | null }).selectedItem);
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), wait.citation);
  await expect.poll(async () => (await selected())?.citation).toBe(wait.citation);
  const next = view.locator(".panel button[data-key=next]");
  await expect(next).toBeEnabled();
  await next.click();
  await expect.poll(async () => (await selected())?.start ?? 0, { timeout: 20_000 }).toBeGreaterThan(wait.start);
  expect((await selected())?.kind).toBe("wait");
  await settled(view);
  const previous = view.locator(".panel button[data-key=previous]");
  await expect(previous).toBeEnabled();
  await previous.click();
  await expect.poll(async () => (await selected())?.citation, { timeout: 20_000 }).toBe(wait.citation);
});

/** Counts the view's moves of its window from here on: `setWindow` calls, as previous and next
 * make them. */
async function countMoves(view: Locator): Promise<() => Promise<number>> {
  await view.evaluate((v) => {
    const w = v as unknown as { moves: number; setWindow(a: number, b: number): void };
    const set = Object.getPrototypeOf(w).setWindow as (a: number, b: number) => void;
    w.moves = 0;
    w.setWindow = function (this: typeof w, a: number, b: number) {
      this.moves++;
      set.call(this, a, b);
    };
  });
  return () => view.evaluate((v) => (v as unknown as { moves: number }).moves);
}

/** Previous and next past the window, on `src`, its pass finished where `pass`: the window moves
 * each makes for a WAIT 180 µs on, one 3.25 ms on, none before the first transfer, and a
 * transfer just past the window that the decode holds already. */
async function seekMoves(page: Page, src: string, pass: boolean): Promise<Record<string, number>> {
  const selected = (view: Locator) => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation ?? null);
  const at = async (window: string, citation: string) => {
    await page.goto("about:blank");
    const view = await open(page, `src=${src}&window=${window}`);
    if (pass) await expect.poll(async () => (await seen(page, "decodes")).length, { timeout: 20_000 }).toBe(2);
    await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), citation);
    await expect.poll(() => selected(view)).toBe(citation);
    await settled(view);
    return { view, moves: await countMoves(view) };
  };
  const counts: Record<string, number> = {};
  let { view, moves } = await at(`${READ.start}%20${READ.end}`, "wire/transfer/377095057");
  await view.locator(".panel button[data-key=next]").click();
  await expect.poll(() => selected(view)).toBe("wire/transfer/377230978");
  counts.held = await moves();
  ({ view, moves } = await at("380382000%20380397000", "wire/wait/380384379"));
  await view.locator(".panel button[data-key=next]").click();
  await expect.poll(() => selected(view), { timeout: 20_000 }).toBe("wire/wait/380563955");
  counts.neighbour = await moves();
  ({ view, moves } = await at("384291000%20384306000", "wire/wait/384293088"));
  await view.locator(".panel button[data-key=next]").click();
  await expect.poll(() => selected(view), { timeout: 20_000 }).toBe("wire/wait/387544040");
  counts.wait = await moves();
  ({ view, moves } = await at(`${READ.start}%20${READ.end}`, "wire/transfer/377095057"));
  const back = await win(view);
  await view.locator(".panel button[data-key=previous]").click();
  await expect(view.locator(".panel button[data-key=previous]")).toBeDisabled({ timeout: 20_000 });
  await expect(view.locator(".hint")).toHaveText("No previous transfer found past this one");
  expect(await win(view)).toEqual(back);
  counts.first = await moves();
  return counts;
}

test("previous and next jump to the nearest stretch the pass's counts say holds items: a WAIT 180 µs on and one 3.25 ms on take a move to it and one to centre it, and none before the first transfer one move back", async ({ page }) => {
  const counts = await seekMoves(page, BUNDLE, true);
  console.log("MOVES pass", JSON.stringify(counts));
  // The pass counts the transfers' row's every start, so it knows none lies before the first.
  expect(counts).toEqual({ held: 0, neighbour: 2, wait: 2, first: 1 });
});

test("over a record whose counts are coarser than the window, previous and next widen their windows as they go, finding a WAIT 180 µs on, one 3.25 ms on, and none before the first transfer", async ({ page }) => {
  const counts = await seekMoves(page, RECORD, false);
  console.log("MOVES record", JSON.stringify(counts));
  expect(counts.held).toBe(0);
});

test("Enter on the plot selects the decoded item under cursor A, placing A at the middle first, and opens the panel, whose next goes on from it; zoomed out, it zooms in on the items there first", async ({ page }) => {
  // The first read spans the window's middle, 377.12 ms.
  const view = await open(page, `src=${RECORD}&window=377080000%20377160000`);
  const plot = view.locator(".plot");
  await plot.focus();
  await page.keyboard.press("Enter");
  await expect(view.locator(".readout")).toContainText("A 377.120000 ms");
  const first = await picked(view);
  expect(first.label).toBe(READ_LABEL);
  await expect(view.locator(".panel .heading")).toHaveText(READ_LABEL);
  // Shift+Enter places cursor B there, the selection kept.
  await plot.focus();
  await page.keyboard.press("Shift+Enter");
  await expect(view.locator(".readout")).toContainText("B 377.120000 ms");
  expect((await item(view))?.label).toBe(READ_LABEL);
  await view.locator(".panel .next").click();
  await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(first.start);
  // The whole capture: cursor A at its middle, where nothing is decoded.
  await page.goto("about:blank");
  const whole = await open(page, `src=${RECORD}`);
  const plot2 = whole.locator(".plot");
  await plot2.focus();
  await page.keyboard.press("Enter");
  await expect(whole.locator(".hint")).toHaveText("No decoded item at cursor A");
  expect(await item(whole)).toBeNull();
  // Cursor A on the first read, by a click on the first row; then Enter.
  // Escape takes cursor A away again.
  await page.keyboard.press("Escape");
  const at = await whole.evaluate((v) => {
    const c = v.shadowRoot!.querySelector("canvas")!.getBoundingClientRect();
    const tickAt = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(c.x + x);
    const [a, b] = [c.width * 0.4, c.width * 0.6];
    const [ta, tb] = [tickAt(a), tickAt(b)];
    const handle = v.shadowRoot!.querySelector<HTMLElement>('[part="row-handle"]')!;
    return { x: c.x + a + ((377_120_000 - ta) / (tb - ta)) * (b - a), y: c.y + handle.offsetTop - 10 };
  });
  await page.mouse.click(at.x, at.y);
  await plot2.focus();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await item(whole))?.label ?? null, { timeout: 20_000 }).toBe(READ_LABEL);
  const w = await win(whole);
  expect(w.end - w.start < 523_583_100 && w.start <= 377_120_000 && 377_120_000 < w.end, JSON.stringify(w)).toBe(true);
});

test("Enter on next steps item to item, the focus staying on next; an answer equal to the one shown leaves an opened part open", async ({ page }) => {
  const view = await open(page, `src=fixtures/swd-long.record.tickwave&window=20000000%2020060000`);
  await clickTrack(page, view, 20_030_000);
  const starts = [(await picked(view)).start];
  await view.locator(".panel .next").focus();
  for (let k = 0; k < 3; k++) {
    await page.keyboard.press("Enter");
    await expect.poll(async () => (await item(view))?.start).toBeGreaterThan(starts.at(-1)!);
    starts.push((await item(view))!.start);
    await settled(view);
    expect(await active(view)).toMatch(/^next:/);
  }
  // The same item again: its answer equal, Selected stays as it is, the part opened open.
  const part = view.locator(".panel details.part").first();
  await part.locator("summary").click();
  await expect(part).toHaveAttribute("open", "");
  await view.evaluate((v) => ((window as unknown as { shown: unknown }).shown = v.shadowRoot!.querySelector(".panel .heading")));
  await setItem(view, (await item(view))!.citation);
  await expect.poll(async () => (await seen(page, "items")).length).toBe(5);
  await settled(view);
  await page.waitForTimeout(300);
  await expect(part).toHaveAttribute("open", "");
  expect(await view.evaluate((v) => v.shadowRoot!.querySelector(".panel .heading") === (window as unknown as { shown: unknown }).shown)).toBe(true);
});

test("an item longer than the window is fitted with a quarter of its length either side", async ({ page }) => {
  const view = await open(page, `src=${RECORD}&window=${READ.start}%20${READ.end}`);
  await clickTrack(page, view, 377_120_000);
  const first = await picked(view);
  // A window a tenth of the transfer, on its start: next's transfer is longer than it.
  const short = Math.round((first.end - first.start) / 10);
  await view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [first.start, first.start + short]);
  await settled(view);
  await view.locator(".panel .next").click();
  await expect.poll(async () => (await item(view))?.citation).not.toBe(first.citation);
  const next = (await item(view))!;
  const quarter = (next.end - next.start) / 4;
  const w = await win(view);
  expect(w.start).toBeCloseTo(next.start - quarter, -1);
  expect(w.end).toBeCloseTo(next.end + quarter, -1);
});

test("zoom to it fits the window to the selected item, a quarter of its length either side, where its box shows its fullest label", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { drawn: Set<string> };
    w.drawn = new Set();
    const fill = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (this: CanvasRenderingContext2D, text: string, ...rest: number[]) {
      w.drawn.add(text);
      return (fill as (...a: unknown[]) => void).call(this, text, ...rest);
    };
  });
  // 16 ms of the capture: the read's box is under a pixel wide, with no label.
  const view = await open(page, `src=${RECORD}&window=376000000%20392000000`);
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), "wire/transfer/377095057");
  await expect(view.locator(".panel .heading")).toHaveText(READ_LABEL);
  await settled(view);
  const drawn = () => page.evaluate(() => [...(window as unknown as { drawn: Set<string> }).drawn]);
  expect(await drawn()).not.toContain(READ_LABEL);
  const it = (await item(view))!;
  await view.locator(".panel").getByRole("button", { name: "zoom to it" }).click();
  await settled(view);
  const quarter = (it.end - it.start) / 4;
  const w = await win(view);
  expect(w.start).toBeCloseTo(it.start - quarter, -1);
  expect(w.end).toBeCloseTo(it.end + quarter, -1);
  await expect.poll(drawn).toContain(READ_LABEL);
});

test("the List follows a pan, its kinds' column one width whatever the kind, and PageDown, PageUp, Home and End move along it", async ({ page }) => {
  const view = await open(page, `src=fixtures/swd-long.record.tickwave&window=20000000%2020060000`);
  await clickTrack(page, view, 20_030_000);
  await picked(view);
  await view.locator("[role=tab]", { hasText: "List" }).click();
  const rows = view.locator("[role=listbox]");
  const firstRow = () => rows.locator("[role=option]").first().getAttribute("aria-label");
  await expect.poll(firstRow).not.toBeNull();
  const before = await firstRow();
  // Each row's kind and label: the labels all start at one x.
  const columns = await rows.evaluate((r) =>
    [...r.querySelectorAll<HTMLElement>("[role=option]")].map((o) => [o.querySelector(".kind")!.textContent, o.querySelector<HTMLElement>(".kind")!.getBoundingClientRect().width, o.querySelector<HTMLElement>(".label")!.getBoundingClientRect().left] as const),
  );
  expect(new Set(columns.map(([kind]) => kind)).size).toBeGreaterThan(1);
  expect(new Set(columns.map(([, w]) => w)).size).toBe(1);
  expect(new Set(columns.map(([, , x]) => x)).size).toBe(1);
  // The keys: from the selection's row.
  await rows.focus();
  const at = async () => Number((await rows.getAttribute("aria-activedescendant"))!.replace("panel-row-", ""));
  const total = Number(await rows.locator("[role=option]").first().getAttribute("aria-setsize"));
  const page_ = Math.floor((await rows.evaluate((r) => r.clientHeight)) / 18) - 1;
  await page.keyboard.press("Home");
  expect(await at()).toBe(0);
  await page.keyboard.press("PageDown");
  expect(await at()).toBe(page_);
  await page.keyboard.press("PageDown");
  expect(await at()).toBe(2 * page_);
  await page.keyboard.press("PageUp");
  expect(await at()).toBe(page_);
  await page.keyboard.press("End");
  expect(await at()).toBe(total - 1);
  // A pan far away, the List at its top: it reads what the decode holds there.
  await page.keyboard.press("Home");
  expect(await firstRow()).toBe(before);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(40_000_000, 40_060_000));
  await settled(view);
  await expect.poll(firstRow, { timeout: 5_000 }).not.toBe(before);
  expect(parseFloat((await firstRow())!)).toBeGreaterThan(39);
});

test("previous and next keep their places across kinds, and the record line's figures are tabular", async ({ page }) => {
  const view = await open(page, `src=${BUNDLE}&window=${READ.start}%20${READ.end}`);
  expect(await view.locator(".record-line").evaluate((l) => getComputedStyle(l).fontVariantNumeric)).toBe("tabular-nums");
  await clickTrack(page, view, 377_120_000);
  await picked(view);
  const boxes = () => Promise.all([view.locator(".panel .previous").boundingBox(), view.locator(".panel .next").boundingBox()]);
  const transfer = await boxes();
  // A part of another kind, from the List.
  await view.locator("[role=tab]", { hasText: "List" }).click();
  await view.locator("[role=option]").filter({ has: page.locator(".kind", { hasText: /^ack$/ }) }).first().click();
  await expect.poll(async () => (await item(view))?.kind).toBe("ack");
  await view.locator("[role=tab]", { hasText: "Selected" }).click();
  await expect(view.locator(".panel .next .held > span").first()).toHaveText("next ack ▸");
  expect(await boxes()).toEqual(transfer);
});
