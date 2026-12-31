// The Open page's settings: the sheet that has them, what each does to the recording that is open, and
// what this browser keeps of them. swd-long has 2,000 pairs of a MEM-AP read and the DP read of its data
// after it, swd-longer 32,003 transfers, more than the least memory holds.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import { entry as about, fromName } from "./corner.ts";
import { watchKeys } from "./rows.ts";
import { answered, hold, holdable, letGo } from "./held-decode.ts";
import { count, details, find, inHead, kept as pinned, openList, rows, says } from "./shelf.ts";

const LONG = "fixtures/swd-long.record.tickwave";
/** The same without a decode record: its items come as its pass goes on. */
const PLAIN = "fixtures/swd-long.bundle.tickwave";
const LONGER = "fixtures/swd-longer.record.tickwave";
/** An SWD connection with notes, one of them on its first read, and that read. */
const NOTED = "fixtures/decoding.record.tickwave";
const READ = "wire/transfer/377095057";
/** Its V is analog, and moves by little in most windows. */
const ENERGY = "fixtures/energy.tickwave";
/** Eight channels, more than a low window shows. */
const OCTAL = "fixtures/octal.tickwave";
/** Data one DP read of swd-long gives, at 98 µs, and no other. */
const [HEX, DECIMAL, BINARY] = ["0x3C6EF362", "1013904226", "0b00111100011011101111001101100010"];
const KEPT = "tickwave-settings";

test.skip(![LONG, PLAIN, LONGER, NOTED, ENERGY, OCTAL].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it");

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
const win = (view: Locator) => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
const go = (view: Locator, start: number, end: number) => view.evaluate((v, [a, b]) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(a, b), [start, end]);
const sheet = (page: Page) => page.locator("#settings");
/** The choice named `name`, and the slider. */
const choice = (page: Page, name: string) => sheet(page).getByRole("radio", { name, exact: true });
const memory = (page: Page) => sheet(page).getByRole("slider", { name: "Memory for decoded items" });
const kept = (page: Page) => page.evaluate((k) => JSON.parse(localStorage.getItem(k) ?? "null") as unknown, KEPT);

async function open(page: Page, src: string, query = ""): Promise<Locator> {
  await page.goto(`/dist/site/open.html?src=../../${src}${query}`);
  return shown(page);
}

async function shown(page: Page): Promise<Locator> {
  const view = page.locator("tickwave-view");
  await expect.poll(() => view.evaluate((v) => v.shadowRoot?.querySelector<HTMLCanvasElement>(".drawing")?.style.height ?? ""), { timeout: 20_000 }).not.toBe("");
  await settled(view);
  return view;
}

async function settings(page: Page): Promise<void> {
  await page.keyboard.press("Control+Comma");
  await expect(sheet(page)).toBeVisible();
}

/** Presses the card of the choice named `name`: the radio in it isn't seen. */
const choose = (page: Page, name: string) => sheet(page).locator("label").filter({ has: page.getByRole("radio", { name, exact: true }) }).click();

/** Which element has the focus, in whatever shadow root. */
const focused = (page: Page) =>
  page.evaluate(() => {
    let a = document.activeElement;
    while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
    return a?.id || a?.getAttribute("value") || a?.className || a?.tagName;
  });

test("how values are written, chosen by the keyboard alone, reaches the plot, the list, the card, a copy and the find", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await watchKeys(page);
  await page.addInitScript(() => {
    const copied: string[] = [];
    (window as unknown as { copied: string[] }).copied = copied;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void copied.push(t) } });
  });
  const view = await open(page, LONG, `&window=${encodeURIComponent("94 us 106 us")}`);
  const drawn = () => view.evaluate((v) => (window as unknown as { drawn: WeakMap<HTMLCanvasElement, { text: string }[]> }).drawn.get(v.shadowRoot!.querySelector<HTMLCanvasElement>("canvas.drawing")!)!.map((d) => d.text).join(" "));
  const box = view.getByRole("textbox", { name: "Find", exact: true });
  await find(view, HEX);
  await expect(count(view)).toHaveText("all 1");
  await rows(view).first().click();
  await expect(details(view)).toContainText(HEX);
  await settled(view);
  await expect.poll(drawn).toContain(HEX);
  await box.focus();

  await settings(page);
  expect(await focused(page)).toBe("zoom");
  await page.keyboard.press("Tab");
  expect(await focused(page)).toBe("hex");
  await page.keyboard.press("ArrowRight");
  await expect(choice(page, "decimal")).toBeChecked();
  // What it looked for is nowhere in those words: the find is run again.
  await expect(count(view)).not.toHaveText("all 1");
  await expect(rows(view)).toHaveCount(0);
  await settled(view);
  expect(await drawn()).toContain(DECIMAL);
  expect(await drawn()).not.toContain("0x");
  await expect(details(view)).toContainText(DECIMAL);
  await expect(details(view)).not.toContainText(HEX);
  await page.keyboard.press("Escape");
  await expect(sheet(page)).toBeHidden();
  await expect(box).toBeFocused();
  await box.fill(DECIMAL);
  await expect(count(view)).toHaveText("all 1");

  // A list that is open has the same rows, in other words.
  await openList(view, "wire");
  await expect(rows(view).first()).toContainText(/DP|AP/);
  await expect(rows(view).first()).not.toContainText("0b");
  await settings(page);
  await choose(page, "binary");
  await expect(rows(view).first()).toContainText("0b");
  await find(view, BINARY);
  await expect(count(view)).toHaveText("all 1");
  await inHead(view, "copy").click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { copied: string[] }).copied.at(-1))).toContain(BINARY);
});

test("values are written otherwise in what the window doesn't hold: a card kept beside another, and what a note's card has of the decoders", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await holdable(page);
  const read = `&window=${encodeURIComponent("377 ms 377.15 ms")}`;
  const [was, now] = ["Read DP 0x00: OK, 0x6BA02477", "Read DP 0: OK, 1805657207"];
  const view = await open(page, NOTED, read);
  const heading = (card: Locator) => card.locator(".heading");
  await view.evaluate((v, c) => void ((v as unknown as { selectedItem: string }).selectedItem = c), READ);
  await expect(heading(details(view))).toHaveText(was);
  await details(view).getByRole("button", { name: "Keep it beside the next one" }).click();
  await details(view).getByRole("button", { name: "Next", exact: true }).click();
  await expect(heading(pinned(view))).toHaveText(was);
  await go(view, 390_000_000, 390_100_000);
  await answered(page);
  await settings(page);
  await choose(page, "decimal");
  await answered(page);
  await go(view, 377_000_000, 377_150_000);
  await expect(heading(pinned(view))).toHaveText(now);

  await page.keyboard.press("Escape");
  await openList(view, "notes");
  await rows(view).filter({ hasText: "ID register" }).first().click();
  const decoded = details(view).locator('.moment [data-key="decoder 0"]');
  await expect(decoded).toContainText("DP 0:");
  await settled(view);
  await settings(page);
  await choose(page, "hex");
  await expect(decoded).toContainText("DP 0x00:");
});

test("the memory, at its least and its most, holds some or all of a list longer than the least, and says how much with nothing in the sheet moving", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const view = await open(page, LONGER);
  await openList(view, "wire");
  await expect.poll(() => says(view)).toBe("all 32,003");
  await settings(page);
  const said = sheet(page).locator(".said");
  await expect(said).toHaveText("All 32,003 items of SWD stay decoded");
  await expect(memory(page)).toHaveAttribute("aria-valuetext", "150 MB");
  const places = () => sheet(page).evaluate((s) => [s, ...s.querySelectorAll("label, legend, input, .keeps")].map((e) => { const r = e.getBoundingClientRect(); return [r.x, r.y, r.height].map(Math.round).join(" "); }));
  /** How wide the frame round what is held is, of all of it. */
  const framed = () => sheet(page).locator(".keeps").evaluate((k) => k.querySelector("i")!.getBoundingClientRect().width / k.getBoundingClientRect().width);
  const before = await places();
  expect(await framed()).toBeCloseTo(1, 2);
  await memory(page).focus();
  await page.keyboard.press("Home");
  await expect(memory(page)).toHaveAttribute("aria-valuetext", "40 MB");
  await expect(said).toHaveText(/^1\d,\d{3} of the 32,003 items of SWD stay decoded around the window\. The rest is decoded again when you go there$/);
  expect(await framed()).toBeLessThan(0.9);
  expect(await places()).toEqual(before);
  // The list still has every row, those it doesn't hold decoded as they are gone to.
  const last = () => rows(view).last().locator(".words").textContent();
  await view.locator('[part~="list-rows"]').evaluate((r) => (r.scrollTop = r.scrollHeight));
  await expect.poll(last).toMatch(/^Read (AP|DP) 0x0C: OK/);
  await page.keyboard.press("End");
  await expect(memory(page)).toHaveAttribute("aria-valuetext", "2.4 GB");
  await expect(said).toHaveText("All 32,003 items of SWD stay decoded");
  expect(await places()).toEqual(before);
});

test("a list that had all its rows and is held in part has those the reader goes to", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await holdable(page);
  const view = await open(page, LONGER);
  await openList(view, "wire");
  await expect.poll(() => says(view)).toBe("all 32,003");
  const scroll = (to: number) => view.locator('[part~="list-rows"]').evaluate((r, to) => (r.scrollTop = to * r.scrollHeight), to);
  // Whole, read again whole where the reader scrolled it, and then in part.
  await scroll(0.01);
  await settings(page);
  for (const to of ["4", "5", "0"]) {
    await memory(page).fill(to);
    await page.waitForTimeout(400);
    await answered(page);
  }
  await scroll(1);
  await expect(rows(view).last()).toHaveAttribute("aria-posinset", "32003");
  await expect(rows(view).last()).toContainText(/Read (AP|DP) 0x0C: OK/);
});

test("a list held in part comes to have rows far past those in sight, round wherever the reader rests", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await holdable(page);
  await page.addInitScript((k) => localStorage.setItem(k, '{"memory":40}'), KEPT);
  const view = await open(page, LONGER);
  await openList(view, "wire");
  await expect(rows(view).first()).toBeVisible();
  const scroll = (to: number) => view.locator('[part~="list-rows"]').evaluate((r, y) => (r.scrollTop = y), to * 27);
  for (const from of [0, 16_000]) {
    await scroll(from);
    // Those near come first, and the others are asked for once they have.
    for (let i = 0; i < 3; i++) {
      await page.waitForTimeout(300);
      await answered(page);
    }
    await hold(page, "listOn");
    await scroll(from + 4000);
    await expect(rows(view).and(page.locator(`[aria-posinset="${from + 4005}"]`))).toContainText(/(Read|Write) (AP|DP) 0x/);
    await letGo(page);
  }
});

test("a list of what the window has, too long before, has all its rows once the memory holds them: those of another window with nothing more decoded", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await holdable(page);
  await page.addInitScript((k) => localStorage.setItem(k, '{"memory":40}'), KEPT);
  const view = await open(page, LONGER, `&window=${encodeURIComponent("10 ms 11 ms")}`);
  await openList(view, "wire");
  await inHead(view, "window").click();
  await expect(count(view)).toContainText("in this window");
  await settings(page);
  await memory(page).fill("6");
  await page.keyboard.press("Escape");
  // It is decoded in steps, each asked about as it is there.
  for (let i = 0; i < 3; i++) {
    await page.waitForTimeout(300);
    await answered(page);
  }
  await hold(page, "listOn");
  await go(view, 300_000_000, 301_000_000);
  await expect(rows(view).first()).toContainText("299.997300 ms");
  await letGo(page);
});

test("what stays decoded is drawn round the window, which the wheel over the plot moves with the sheet open", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.addInitScript((k) => localStorage.setItem(k, '{"memory":40}'), KEPT);
  const view = await open(page, LONGER);
  await settings(page);
  await expect(sheet(page).locator(".said")).toHaveText(/of the 32,003 items of SWD stay decoded around the window/);
  const middle = () => sheet(page).locator(".keeps i").evaluate((i) => { const r = i.getBoundingClientRect(); return (r.left + r.right) / 2; });
  const first = await middle();
  const plot = (await view.locator(".plot").boundingBox())!;
  await page.mouse.move(plot.x + plot.width * 0.8, plot.y + 100);
  for (let i = 0; i < 4; i++) await page.mouse.wheel(0, -400);
  await expect.poll(middle).toBeGreaterThan(first + 20);
});

test("what stays decoded is said again as more is, with the sheet open", async ({ page }) => {
  await page.goto(`/dist/site/open.html?src=${encodeURIComponent(`../../${PLAIN}?after=4&stall=25`)}`);
  await expect(page.locator("#name")).toBeVisible();
  await settings(page);
  const said = sheet(page).locator(".said");
  await expect(said).not.toHaveText(/4,003/);
  await expect(said).toHaveText("All 4,003 items of SWD stay decoded", { timeout: 20_000 });
});

test("a choice is there after a reload and in the next recording, only what differs from how the page comes is kept, and what can't be read is as if nothing were", async ({ page }) => {
  await open(page, LONG);
  expect(await kept(page)).toBeNull();
  await settings(page);
  await choose(page, "scrolls the rows");
  await memory(page).fill("0");
  expect(await kept(page)).toEqual({ wheel: "scroll", memory: 40 });
  await open(page, ENERGY);
  await settings(page);
  await expect(choice(page, "scrolls the rows")).toBeChecked();
  await expect(memory(page)).toHaveAttribute("aria-valuetext", "40 MB");
  await expect(sheet(page).locator(".said")).toHaveText("A decoder's list holds 40,000 items at most. The rest is decoded again when you go there");
  // Another tab has changed one meanwhile, and another version of the page kept something of its own.
  await page.evaluate((k) => localStorage.setItem(k, JSON.stringify({ wheel: "scroll", memory: 40, values: "decimal", later: 1 })), KEPT);
  await choose(page, "zooms in time");
  expect(await kept(page)).toEqual({ memory: 40, values: "decimal", later: 1 });
  for (const [broken, wheel, values] of [
    ["{", "zooms in time", "hex"],
    ["null", "zooms in time", "hex"],
    ['["scroll"]', "zooms in time", "hex"],
    ['{"wheel":"sideways","memory":1e9,"values":"binary"}', "zooms in time", "binary"],
  ] as const) {
    await page.evaluate(([k, broken]) => localStorage.setItem(k, broken), [KEPT, broken] as const);
    const view = await open(page, LONG);
    await settings(page);
    await expect(choice(page, wheel), broken).toBeChecked();
    await expect(choice(page, values), broken).toBeChecked();
    await expect(memory(page), broken).toHaveAttribute("aria-valuetext", "150 MB");
    await openList(view, "wire");
    await expect(rows(view).first(), broken).toContainText(values === "hex" ? "0x" : "0b");
  }
});

test("the wheel that scrolls the rows scrolls those over the plot and never the page behind them, moves along with Shift and zooms with Ctrl", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 485 });
  const view = await open(page, OCTAL);
  await settings(page);
  await choose(page, "scrolls the rows");
  await page.keyboard.press("Escape");
  // A page longer than its window, as another of its parts may make it.
  await page.evaluate(() => document.body.append(Object.assign(document.createElement("div"), { style: "height: 3000px" })));
  const scrolled = () => view.evaluate((v) => v.shadowRoot!.querySelector(".scroll")!.scrollTop);
  const plot = (await view.locator(".plot").boundingBox())!;
  // Pressed there first, a wheel that isn't told otherwise zooms.
  await page.mouse.click(plot.x + 600, plot.y + 120);
  const whole = await win(view);
  expect(await scrolled()).toBe(0);
  await page.mouse.wheel(0, 30);
  await expect.poll(scrolled).toBeGreaterThan(20);
  const end = await view.evaluate((v) => { const s = v.shadowRoot!.querySelector(".scroll")!; return s.scrollHeight - s.clientHeight; });
  // Each a gesture of its own: the browser holds those of one to what the first of them scrolled.
  for (let i = 0; i < 4; i++) {
    await page.mouse.wheel(0, 200);
    await page.waitForTimeout(700);
  }
  expect(end - (await scrolled())).toBeLessThan(1);
  expect(await page.evaluate(() => scrollY)).toBe(0);
  expect(await win(view)).toEqual(whole);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -300);
  await page.keyboard.up("Control");
  await expect.poll(async () => { const w = await win(view); return w.end - w.start; }).toBeLessThan(whole.end - whole.start);
  await settled(view);
  const zoomed = await win(view);
  await page.keyboard.down("Shift");
  await page.mouse.wheel(0, 60);
  await page.keyboard.up("Shift");
  await expect.poll(async () => (await win(view)).start).toBeGreaterThan(zoomed.start);
  await settled(view);
  const along = await win(view);
  expect(along.end - along.start).toBeCloseTo(zoomed.end - zoomed.start, 0);
});

test("a turn of the wheel scrolls the rows where the view is laid out right after it", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 485 });
  const view = await open(page, OCTAL);
  await settings(page);
  await choose(page, "scrolls the rows");
  await page.keyboard.press("Escape");
  const box = view.locator(".scroll");
  const plot = (await view.locator(".plot").boundingBox())!;
  await page.mouse.move(plot.x + 600, plot.y + 120);
  await view.evaluate((v) => {
    let narrower = 0;
    addEventListener("wheel", () => requestAnimationFrame(() => (v.style.marginRight = `${++narrower}px`)), { capture: true, passive: true });
  });
  // From their top, and from further down, where the box has a place to lose.
  for (const from of [0, 15]) {
    await box.evaluate((s, from) => (s.scrollTop = from), from);
    // A gesture of its own, as above.
    await page.waitForTimeout(700);
    const width = await view.evaluate((v) => v.clientWidth);
    await page.mouse.wheel(0, 15);
    await expect.poll(() => view.evaluate((v) => v.clientWidth)).toBe(width - 1);
    await expect.poll(() => box.evaluate((s) => s.scrollTop), `from ${from}`).toBeGreaterThan(from + 5);
  }
});

test("analog rows fit the window as that is chosen, and have their whole scale again as it is let go", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const view = await open(page, ENERGY, `&window=${encodeURIComponent("50 us 450 us")}`);
  const scale = view.locator(".scale").first();
  const whole = await scale.getAttribute("aria-label");
  await settings(page);
  await choose(page, "always fit to the window");
  await expect(scale).toHaveClass(/fitted/);
  const range = (label: string | null) => label!.replace(/\. .*$/, "");
  await expect.poll(async () => range(await scale.getAttribute("aria-label"))).not.toBe(range(whole));
  await choose(page, "their whole scale");
  await expect(scale).toHaveAttribute("aria-label", whole!);
});

test("the settings open from the recording's name and with Ctrl and a comma, which shuts them again, and the keys' list names that and what the wheel does", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const view = await open(page, LONG);
  // With the focus on nothing before, the name has it after.
  await view.locator(".plot").blur();
  expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);
  await settings(page);
  await page.keyboard.press("Escape");
  await expect(sheet(page)).toBeHidden();
  await expect(page.locator("#name")).toBeFocused();
  await fromName(page, "Settings…");
  await expect(sheet(page)).toBeVisible();
  await expect(page.locator("#about")).toBeHidden();
  await expect(choice(page, "zooms in time")).toBeFocused();
  await page.keyboard.press("Control+Comma");
  await expect(sheet(page)).toBeHidden();
  await expect(page.locator("#name")).toBeFocused();
  await settings(page);
  // The name drops its own down in their place.
  await page.locator("#name").click();
  await expect(sheet(page)).toBeHidden();
  await expect(about(page, "Settings…").locator("kbd")).toHaveText("Ctrl ,");
  await page.keyboard.press("Escape");
  const keys = view.locator('[part~="keys-dialog"]');
  const line = (key: string) => keys.locator("dt").filter({ hasText: key }).locator("+ dd");
  await view.locator(".plot").focus();
  await page.keyboard.press("?");
  await expect(line("Ctrl ,")).toHaveText("The settings");
  await expect(line("Wheel")).toHaveText("Zoom at the pointer, with Shift move along");
  // Under the list, whose dialog has the page.
  await page.keyboard.press("Control+Comma");
  await expect(sheet(page)).toBeHidden();
  await page.keyboard.press("Escape");
  await settings(page);
  await choose(page, "scrolls the rows");
  await page.keyboard.press("Escape");
  await view.locator(".plot").focus();
  await page.keyboard.press("?");
  await expect(line("Ctrl wheel")).toHaveText("Zoom at the pointer; the wheel alone scrolls the rows");
});

for (const width of [1440, 640, 390, 320]) {
  test(`at ${width} px the settings are whole on screen, their words within their cards${width > 640 ? "" : ", with no wheel"}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page, LONG);
    await fromName(page, "Settings…");
    await expect(sheet(page).getByText("The wheel", { exact: true })).toBeVisible({ visible: width > 640 });
    await expect(choice(page, width > 640 ? "zooms in time" : "hex")).toBeFocused();
    await expect(sheet(page).locator(".said")).toHaveText(/stay decoded/);
    await page.evaluate(() => document.fonts.ready);
    const [box, out] = await sheet(page).evaluate((s) => {
      const b = s.getBoundingClientRect();
      const text = (e: Element) => { const r = document.createRange(); r.selectNodeContents(e); return r.getBoundingClientRect(); };
      const cards = [...s.querySelectorAll(".picks label")].filter((c) => c.getClientRects().length > 0);
      const out = cards.flatMap((c) => [...c.querySelectorAll("b, span, svg")].map((e) => [e.textContent, text(e), c.getBoundingClientRect()] as const)).filter(([, t, c]) => t.width > 0 && (t.left < c.left + 2 || t.right > c.right - 2));
      return [{ left: b.left, right: b.right, bottom: b.bottom, over: s.scrollWidth - s.clientWidth }, out.map(([words]) => words)] as const;
    });
    expect(out).toEqual([]);
    expect(box.over).toBe(0);
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(width);
    expect(box.bottom).toBeLessThanOrEqual(800);
  });
}
