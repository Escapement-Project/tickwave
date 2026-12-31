// A view for reading, as in a page's article, on e2e/pages/view.html without `editor`: what it is
// spared, how high it stands, the line of its axis, its card with a pressed part's bits, and its way
// to the Open page. shelf.spec.ts, card.spec.ts and strip.spec.ts have the view with the full tools.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { details, risen, shelf } from "./shelf.ts";
import { rowMiddle, rowNames } from "./rows.ts";

const VIEW = "/e2e/pages/view.html";
const RECORD = "fixtures/decoding.record.tickwave";
const NAKS = "fixtures/naks.tickwave";
const OCTAL = "fixtures/octal.tickwave";
const SESSIONS = "fixtures/sessions.record.tickwave";
const CLI = "../target/release/tickwave";
const IDENTIFY = "fixtures/identify-swd.tickwave";
const NOTES = "annotations=fixtures/identify-swd.annotations.toml";
test.skip(![RECORD, NAKS, OCTAL, SESSIONS].every(existsSync), "scripts/generate.ts writes the recordings with a release build of the CLI");

const TRANSFER = "wire/transfer/377095057";
const READ = "window=377000000%20377150000";
const BUS = '[[decode]]\nid = "bus"\ndecoder = "i2c"\nversion = 1\ninputs = { SCL = "SCL", SDA = "SDA" }\n';

type Viewer = {
  settled(): Promise<void>;
  setWindow(start: number, end: number): void;
  show(id: string): Promise<void>;
  recipe: string;
  annotationsText: string | null;
  window: { start: number; end: number };
  decoders: unknown[];
  selectedItem: { citation: string } | null;
  openPage: string;
};

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).settled());
const show = (view: Locator, id: string) => view.evaluate((v, id) => (v as unknown as Viewer).show(id), id);
const setWindow = (view: Locator, start: number, end: number) => view.evaluate((v, [a, b]) => (v as unknown as Viewer).setWindow(a, b), [start, end]);
const windowOf = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).window);
const picked = (view: Locator) => view.evaluate((v) => (v as unknown as Viewer).selectedItem?.citation ?? null);

async function open(page: Page, query: string): Promise<Locator> {
  await page.goto(`${VIEW}?open&${query}`);
  const view = page.locator("#v");
  await page.waitForFunction(() => customElements.get("tickwave-view") !== undefined);
  await settled(view);
  return view;
}

/** The view at the capture's first read, selected, its card in place. */
async function atRead(page: Page, query = ""): Promise<Locator> {
  const view = await open(page, `src=${RECORD}&${READ}${query}`);
  await show(view, TRANSFER);
  await expect(details(view)).toBeVisible();
  await risen(view);
  await settled(view);
  return view;
}

/** Where the view's parts are on screen, and how far its rows scroll in it. */
const laid = (view: Locator) =>
  view.evaluate((v) => {
    const r = (s: string) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect();
    const scroll = v.shadowRoot!.querySelector(".scroll")!;
    return { height: v.getBoundingClientRect().height, rows: r(".plot").top, below: r(".viewer").bottom, card: r(".shelf").height, scrolls: scroll.scrollHeight - scroll.clientHeight };
  });

test("a view for reading makes none of the tools and has the decode count nothing for them", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { asked: string[] };
    w.asked = [];
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, m: { op?: string }, ...rest: []) {
      if (m.op) w.asked.push(m.op);
      return post.call(this, m, ...rest);
    };
  });
  const TOOLS = '.strip, .foot, .list, .pull, .add-row, .row-grip, .row-handle, .stepper, .moment, .acts:not(.corner *), [part~="corner-menu-button"], [part~="note-button"], [part~="decoder-dialog"]';
  const has = (view: Locator) => view.evaluate((v, tools) => v.shadowRoot!.querySelectorAll(tools).length, TOOLS);
  const asked = () => page.evaluate(() => (window as unknown as { asked: string[] }).asked);
  // The full tools' own, or this says nothing.
  let view = await atRead(page, "&editor");
  expect(await has(view)).toBeGreaterThan(10);
  expect(await asked()).toContain("foot");
  view = await atRead(page);
  expect(await has(view)).toBe(0);
  expect(await asked()).not.toContain("foot");
  // A decoder's name is text: no settings stand behind it.
  await expect(view.locator('[part~="row-name"] button.name:visible')).toHaveCount(0);
});

test("the keys that move the window work, and those that open a tool go to the page", async ({ page }) => {
  const view = await atRead(page);
  await page.evaluate(() => {
    const w = window as unknown as { left: string[] };
    w.left = [];
    document.addEventListener("keydown", (e) => !e.defaultPrevented && w.left.push(e.key));
  });
  // A window is one to go back to once it has rested.
  await page.waitForTimeout(700);
  const [was, high] = [await windowOf(view), (await laid(view)).height];
  await view.locator(".plot").focus();
  await page.keyboard.press("Home");
  await expect.poll(async () => (await windowOf(view)).start).toBe(0);
  await page.keyboard.press("Backspace");
  await expect.poll(() => windowOf(view)).toEqual(was);
  // Last, as Firefox's own find, which "/" opens, takes the keys after it.
  const tools = ["m", "n", "p", "e", "?", "/"];
  for (const key of tools) await page.keyboard.press(key);
  expect(await page.evaluate(() => (window as unknown as { left: string[] }).left)).toEqual(tools);
  expect((await laid(view)).height).toBe(high);
  expect(await picked(view)).toBe(TRANSFER);
});

test("the menus of an item and of A to B have only what a reader takes away", async ({ page }) => {
  const view = await atRead(page);
  await details(view).click({ button: "right", position: { x: 40, y: 20 } });
  const items = view.locator('[part~="context-menu"]:visible [role=menuitem]');
  await expect(items.first()).toBeVisible();
  const words = await items.allTextContents();
  expect(words.length).toBeGreaterThan(1);
  for (const w of words) expect(w).toMatch(/^(Copy|Zoom)/);
  await page.keyboard.press("Escape");
  const plot = (await view.locator(".drawing").boundingBox())!;
  await page.mouse.move(plot.x + 500, plot.y + 10);
  await page.mouse.down();
  await page.mouse.move(plot.x + 700, plot.y + 10, { steps: 5 });
  await page.mouse.up();
  const tools = view.locator('[part="cursor-tools"] button:visible');
  await expect(tools).toHaveCount(1);
  await expect(tools).toHaveAccessibleName("Take A and B away");
});

test.describe("its height", () => {
  test("is that of its rows and its card: the card comes and goes with its own, and the rows stand still", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 760 });
    const view = await atRead(page);
    const on = await laid(view);
    expect(on.card).toBeGreaterThan(70);
    expect(on.scrolls).toBe(0);
    // Its wires, its row and its bits, whole.
    expect(await rowNames(view)).toHaveLength(4);
    expect(on.below - on.card - on.rows).toBeGreaterThan(await rowMiddle(view, "bits"));
    await details(view).getByRole("button", { name: "Shut" }).click();
    await expect(shelf(view)).toBeHidden();
    const off = await laid(view);
    // Without it the last row keeps 6 px off the view's round corners.
    expect(on.height - off.height).toBeCloseTo(on.card - 6, 0);
    expect(off.rows).toBeCloseTo(on.rows, 0);
    expect(off.scrolls).toBe(0);
  });

  test("is the page's where it gives one, and then the rows scroll in it, the axis staying over them", async ({ page }) => {
    const view = await atRead(page, "&style=height:260px");
    const on = await laid(view);
    expect(on.height).toBe(260);
    expect(on.scrolls).toBeGreaterThan(20);
    expect(on.card).toBeGreaterThan(70);
    await view.evaluate((v) => (v.shadowRoot!.querySelector(".scroll")!.scrollTop = 20));
    await expect(view.locator(".kept-axis")).toBeVisible();
  });

  test("a persistence view leaves no room under its rows, and is no higher than the timeline it stands for", async ({ page }) => {
    const view = await open(page, `src=${IDENTIFY}&annotations=fixtures/persistence.annotations.toml`);
    const high = (s: string) => view.locator(s).evaluate((e) => e.getBoundingClientRect().height);
    const timeline = (await view.boundingBox())!.height;
    // The key's row and the readout take 70 px of it: what is left is lower than a box of scrolling rows is made.
    expect(await high(".scroll")).toBeLessThan(210);
    await view.evaluate((v) => v.setAttribute("persistence", "times"));
    await settled(view);
    await expect.poll(async () => (await view.boundingBox())!.height).toBe(timeline);
    expect(await high(".scroll")).toBe(await high(".persistence > canvas"));
  });
});

test.describe("what a citation or an error brings up", () => {
  const FAR = `style=${encodeURIComponent("margin-block: 1500px; --tickwave-toolbar-top: 60px")}`;
  const reveal = (view: Locator, id: string) => view.evaluate((v, id) => (v as unknown as { reveal(id: string): Promise<void> }).reveal(id), id);
  /** The top of the rows' box and the foot of the card from the window's top, and the window's height. */
  const stands = (view: Locator) => view.evaluate((v) => ({ top: v.shadowRoot!.querySelector(".viewer")!.getBoundingClientRect().top, foot: v.getBoundingClientRect().bottom, window: innerHeight, view: v.getBoundingClientRect().top }));
  /** Has come to rest in sight, under the page's own header. */
  const inSight = (view: Locator) => expect(async () => {
    const at = await stands(view);
    expect(at.top).toBeGreaterThanOrEqual(59);
    expect(at.foot).toBeLessThanOrEqual(at.window + 1);
  }).toPass({ timeout: 5000 });

  for (const width of [1280, 390]) {
    test(`at ${width}, a cited item's whole card is in sight with the rows, over the title where the window doesn't hold that too`, async ({ page }) => {
      await page.setViewportSize({ width, height: 1000 });
      const view = await open(page, `src=${RECORD}&${FAR}`);
      await reveal(view, TRANSFER);
      await inSight(view);
      const all = await stands(view);
      for (const height of [all.foot - all.view + 70, all.foot - all.top + 70]) {
        await page.setViewportSize({ width, height: Math.ceil(height) });
        for (const from of [1500 - height * 0.8, 1500 + height / 2]) {
          // From below, without the time an ease takes.
          await page.emulateMedia({ reducedMotion: from < 1500 ? "no-preference" : "reduce" });
          await view.evaluate((v) => void ((v as unknown as { open: boolean }).open = false));
          await page.evaluate((y) => scrollTo(0, y), from);
          await reveal(view, TRANSFER);
          await inSight(view);
        }
      }
    });
  }

  test("the page's header counts once where the page keeps its own scrolling under it too", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 1000 });
    const view = await open(page, `src=${RECORD}&${FAR}`);
    await page.addStyleTag({ content: "html { scroll-padding-top: 60px }" });
    await reveal(view, TRANSFER);
    await inSight(view);
    const all = await stands(view);
    // The window holds the header and the view, with less to spare than another header.
    await page.setViewportSize({ width: 1280, height: Math.ceil(all.foot - all.view + 60 + 10) });
    for (const reducedMotion of ["no-preference", "reduce"] as const) {
      await page.emulateMedia({ reducedMotion });
      for (const from of [0, 3000]) {
        await view.evaluate((v) => void ((v as unknown as { open: boolean }).open = false));
        await page.evaluate((y) => scrollTo(0, y), from);
        await reveal(view, TRANSFER);
        await inSight(view);
      }
    }
    expect(await view.getAttribute("style")).not.toContain("scroll-margin");
  });

  test("a header that goes away as the page scrolls down to a view leaves its room to the card", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 1000 });
    const view = await open(page, `src=${RECORD}&${FAR}`);
    await reveal(view, TRANSFER);
    await inSight(view);
    const all = await stands(view);
    // The window holds the rows and the card, and not the header over them.
    await page.setViewportSize({ width: 1280, height: Math.ceil(all.foot - all.top + 10) });
    await view.evaluate((v) => addEventListener("scroll", () => v.style.setProperty("--tickwave-toolbar-top", scrollY > 300 ? "0px" : "60px")));
    for (const reducedMotion of ["no-preference", "reduce"] as const) {
      await page.emulateMedia({ reducedMotion });
      await page.evaluate(() => scrollTo({ top: 0, behavior: "instant" }));
      await expect.poll(() => view.evaluate((v) => v.style.getPropertyValue("--tickwave-toolbar-top"))).toBe("60px");
      await reveal(view, TRANSFER);
      await expect(async () => {
        const at = await stands(view);
        expect(at.foot).toBeLessThanOrEqual(at.window + 1);
        expect(at.top).toBeGreaterThanOrEqual(-1);
      }).toPass({ timeout: 5000 });
    }
  });

  /** Ten rows, with a note on one of the last, whose card is as tall as `lines` has it. */
  const noted = async (page: Page, query: string, lines: number): Promise<Locator> => {
    const view = await open(page, `src=${OCTAL}&${query}`);
    const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(CLI, ["info", OCTAL], { encoding: "utf8" }))![0];
    const note = `[[annotation]]\nid = "late"\nstart = 10000\nend = 12000\nchannels = ["IO5"]\nlabel = "Late"\ntext = "${Array(lines).fill("A line of it.").join("\\n\\n")}"\n`;
    await view.evaluate((v, text) => void ((v as unknown as Viewer).annotationsText = text), `format = "tickwave-annotations/1"\nrecording_id = "${id}"\n\n${note}`);
    await settled(view);
    return view;
  };

  test.describe("where the window doesn't hold the rows and the card", () => {
    const parts = async (view: Locator) => {
      const middle = await rowMiddle(view, "IO5");
      return view.evaluate((v, middle) => {
        const r = (s: string) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect();
        const narrow = v.shadowRoot!.querySelector(".narrow") !== null;
        // Its name over it, or beside it.
        const [over, under] = narrow ? [10, 36] : [12, 12];
        const row = r(".plot").top + middle;
        return { row: [row - over, row + under], axis: r(".over").bottom, over: r(".over").top, card: r(".shelf").top, foot: r(".shelf").bottom, heading: r(".card .heading").bottom, end: r(".viewer").bottom, window: innerHeight };
      }, middle);
    };
    /** Both are in sight, once the page has come to rest. */
    const both = (view: Locator) => expect(async () => {
      const at = await parts(view);
      await view.page().waitForTimeout(50);
      expect(await parts(view)).toEqual(at);
      expect(at.over).toBeGreaterThanOrEqual(-1);
      expect(at.row[0]).toBeGreaterThanOrEqual(at.axis - 1);
      expect(at.row[1]).toBeLessThanOrEqual(at.card + 1);
      expect(at.heading).toBeLessThanOrEqual(at.window);
    }).toPass({ timeout: 5000 });

    for (const [width, height] of [[390, 640], [844, 390], [1280, 360]]) {
      test(`at ${width} by ${height}, a cited row is in sight over its card's head, and the rest of the card comes with the page's scroll`, async ({ page }) => {
        await page.setViewportSize({ width, height });
        const view = await noted(page, FAR, 12);
        await reveal(view, "late");
        await risen(view);
        await both(view);
        expect((await parts(view)).foot).toBeGreaterThan(height + 40);
        await page.evaluate((by) => scrollBy({ top: by, behavior: "instant" }), (await parts(view)).end - height + 20);
        const at = await parts(view);
        expect(Math.abs(at.foot - at.end)).toBeLessThanOrEqual(1.5);
        expect(at.foot).toBeLessThanOrEqual(height);
        await view.locator('.card [data-key="shut"]').click();
        await expect(shelf(view)).toBeHidden();
      });
    }

    test("a short card stands whole at the window's foot; the rows under it are where they were once it is shut", async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 640 });
      const view = await noted(page, FAR, 1);
      await reveal(view, "late");
      await risen(view);
      await both(view);
      const at = await parts(view);
      expect(at.end).toBeGreaterThan(640 + 40);
      expect(at.foot).toBeLessThanOrEqual(640 + 11);
      await view.locator('.card [data-key="shut"]').click();
      await expect(shelf(view)).toBeHidden();
      expect(Math.abs((await view.evaluate((v) => v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect().top)) + (await rowMiddle(view, "IO5")) - at.row[0] - 10)).toBeLessThanOrEqual(1);
      // Not one that the page didn't ask to have in sight.
      await show(view, "late");
      await expect(shelf(view)).toBeVisible();
      await risen(view);
      const { foot, end } = await parts(view);
      expect(Math.abs(foot - end)).toBeLessThanOrEqual(1.5);
    });

    for (const [width, high, given] of [[390, 700, 440], [844, 700, 440], [844, 390, 490]]) {
      test(`at ${width} by ${high}, in a view the page gives a height the whole of a cited row is over the card, and the axis over that`, async ({ page }) => {
        await page.setViewportSize({ width, height: high });
        const view = await noted(page, `style=${encodeURIComponent(`height: ${given}px; margin-block: 600px`)}`, 2);
        // The card's edge cuts it at another place each time.
        for (const height of [given, given - 10, given - 20, given - 30]) {
          await view.evaluate((v, height) => void (v.style.height = `${height}px`), height);
          await reveal(view, "late");
          await risen(view);
          await both(view);
        }
      });
    }
  });

  test.describe("what is pressed has its card in sight at once", () => {
    /** Where the row named `row` ends, the card and the window's height, from the window's top. */
    const at = async (view: Locator, row: string) => {
      const middle = await rowMiddle(view, row);
      return view.evaluate((v, middle) => {
        const r = (s: string) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect();
        const under = v.shadowRoot!.querySelector(".narrow") !== null ? 36 : 12;
        return { row: r(".plot").top + middle + under, axis: r(".over").bottom, card: r(".shelf").top, foot: r(".shelf").bottom, end: r(".viewer").bottom, window: innerHeight };
      }, middle);
    };
    const scrolled = (view: Locator) => view.page().evaluate(() => scrollY);
    /** Presses the plot at `tick`, `y` px down the window. */
    const press = async (view: Locator, tick: number, y: number) => {
      const x = await view.evaluate((v, tick) => {
        let [lo, hi] = [0, innerWidth];
        for (let i = 0; i < 30; i++) (v as unknown as { tickAt(x: number): number }).tickAt((lo + hi) / 2) < tick ? (lo = (lo + hi) / 2) : (hi = (lo + hi) / 2);
        return lo;
      }, tick);
      await view.page().mouse.click(x, y);
      await expect(details(view)).toBeVisible();
      await risen(view);
      await rested(view);
    };
    const rested = (view: Locator) => expect(async () => {
      const y = await scrolled(view);
      await view.page().waitForTimeout(80);
      expect(await scrolled(view)).toBe(y);
    }).toPass({ timeout: 5000 });

    for (const [width, height] of [[390, 844], [844, 390], [1280, 720]]) {
      test(`at ${width} by ${height}, an item's lies over the rows under its own, and the page moves by what it would cover of that, no more`, async ({ page }) => {
        await page.setViewportSize({ width, height });
        const view = await open(page, `src=${SESSIONS}&${READ}&${FAR}`);
        /** Has the row end at `foot` and presses it. */
        const pressed = async (foot: number) => {
          await page.evaluate((by) => scrollBy({ top: by, behavior: "instant" }), (await at(view, "SWD")).row - foot);
          const was = await at(view, "SWD");
          await press(view, 377_120_000, foot - 6);
          expect(await picked(view)).toBe("swd/transfer/377095057");
          const now = await at(view, "SWD");
          return { was, now, by: was.row - now.row };
        };
        const { now: all } = await pressed(height / 2);
        const card = all.foot - all.card;
        for (const covered of [0, 40]) {
          await details(view).getByRole("button", { name: "Shut" }).click();
          await expect(shelf(view)).toBeHidden();
          const { was, now, by } = await pressed(height - card + covered);
          expect(now.end).toBeGreaterThan(height + 15);
          expect(now.foot).toBeLessThanOrEqual(height + 11);
          expect(now.row).toBeLessThanOrEqual(now.card + 1);
          // Its lower edge is within 8 px of `row`.
          expect(Math.abs(by - Math.max(0, was.row - now.card))).toBeLessThanOrEqual(8);
          expect(by > 8).toBe(covered > 0);
        }
      });
    }

    test("a note's does, and the lane stays where it was pressed", async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 500 });
      const view = await noted(page, FAR, 1);
      await page.evaluate((by) => scrollBy({ top: by, behavior: "instant" }), (await view.locator(".over").boundingBox())!.y - 60);
      const [plot, was] = [(await view.locator(".plot").boundingBox())!, await at(view, "SCK")];
      await press(view, 11_000, plot.y + (await rowMiddle(view, null)) - 25);
      const now = await at(view, "SCK");
      expect(now.end).toBeGreaterThan(500 + 30);
      expect(now.foot).toBeLessThanOrEqual(500 + 11);
      // The page's scroll makes up for the line that Back comes in, over the axis.
      expect(Math.abs(now.row - was.row)).toBeLessThanOrEqual(1);
    });

    test("a pressed note stays over its card as what comes later has that grow", async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 700 });
      const view = await noted(page, FAR, 1);
      const lane = async () => (await view.locator(".plot").boundingBox())!.y + (await rowMiddle(view, null)) - 25;
      await page.evaluate((by) => scrollBy({ top: by, behavior: "instant" }), (await lane()) - 540);
      await press(view, 11_000, await lane());
      const { card } = await at(view, "SCK");
      await view.locator(".card .heading").evaluate((e: HTMLElement) => void (e.style.paddingTop = "80px"));
      await rested(view);
      const now = await at(view, "SCK");
      expect(now.card).toBeLessThan(card - 40);
      expect(await lane()).toBeLessThan(now.card - 8);
    });
  });

  test("in a view the page gives a height, a card taller than that leaves rows over it and scrolls, and nothing stands past the view's end", async ({ page }) => {
    await page.setViewportSize({ width: 844, height: 700 });
    const view = await noted(page, `style=${encodeURIComponent("height: 440px")}`, 14);
    await show(view, "late");
    await risen(view);
    const at = await view.evaluate((v) => {
      const r = (s: string) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect();
      const card = v.shadowRoot!.querySelector(".card > .what")!;
      return { end: r(".viewer").bottom, card: r(".shelf").bottom, gap: r(".shelf").top - r(".scroll").bottom, rows: r(".scroll").bottom - r(".over").bottom, more: card.scrollHeight - card.clientHeight };
    });
    expect(at.card).toBeLessThanOrEqual(at.end + 0.5);
    expect(Math.abs(at.gap)).toBeLessThanOrEqual(1);
    expect(at.rows).toBeGreaterThan(80);
    expect(at.more).toBeGreaterThan(100);
  });

  test("a press on the errors has the first one's wires and its row, the decoder's readers left out, and its card in sight; an item of one of those takes its place", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 1000 });
    const view = await open(page, `src=${NAKS}&${FAR}`);
    await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), `${BUS}\n[[decode]]\nid = "sm"\ndecoder = "smbus"\nversion = 1\ninputs = { transfers = { analysis = "bus" } }\n`);
    const errors = view.locator('[part~="errors-button"]');
    await expect(errors).toBeVisible({ timeout: 20_000 });
    await settled(view);
    const names = async () => (await rowNames(view)).join("; ");
    expect(await names()).not.toContain("more");
    await page.setViewportSize({ width: 390, height: 660 });
    await view.evaluate((v) => scrollTo(0, scrollY + v.shadowRoot!.querySelector(".corner")!.getBoundingClientRect().top - 500));
    await errors.click();
    await expect(details(view).locator(".heading")).toHaveText("No answer from 0x48");
    await inSight(view);
    expect(await names()).toBe("SCL; SDA; I2C, notes; bits; 1 more, SMBus; TX");
    await view.evaluate((v) => void ((v as unknown as { selectedItem: string }).selectedItem = "sm/message/100000"));
    await expect.poll(() => picked(view)).toBe("sm/message/100000");
    await settled(view);
    expect(await names()).toBe("SCL; SDA; SMBus, messages; 1 more, I2C; TX");
  });

  test("the card is whole in sight though errors come, and rows with them, while the page is on its way to it", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 700 });
    const view = await open(page, `src=${NAKS}&${FAR}`);
    const clock = '[[decode]]\nid = "beat"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "TX" }\n';
    await view.evaluate((v, r) => Object.assign(v, { recipe: r, selectedItem: "beat/session/2034722" }), clock);
    await expect(details(view)).toBeVisible();
    await risen(view);
    await settled(view);
    await view.evaluate((v) => scrollTo({ top: scrollY + v.getBoundingClientRect().top - 560, behavior: "instant" }));
    await view.evaluate(async (v, r) => {
      // An annotation the view doesn't have leaves the card as it is.
      void (v as unknown as { reveal(id: string): Promise<void> }).reveal("none");
      await new Promise((f) => setTimeout(f, 60));
      (v as unknown as Viewer).recipe = r;
    }, `${clock}\n${BUS}`);
    await expect(view.locator('[part~="errors-button"]')).toBeVisible({ timeout: 20_000 });
    await expect(details(view)).toBeVisible();
    await inSight(view);
  });

  test("its heading is whole, however long", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 900 });
    const view = await open(page, `src=${IDENTIFY}`);
    const id = /^recording_id = "(.*)"$/m.exec(readFileSync("fixtures/identify-swd.annotations.toml", "utf8"))![1];
    const label = "Bursts at 33 ns: 33 ns 84%, 53 ns 9%, 93 ns 2% of their 10,572,860 periods";
    await view.evaluate((v, text) => void ((v as unknown as Viewer).annotationsText = text), `format = "tickwave-annotations/1"\nrecording_id = "${id}"\n\n[[annotation]]\nid = "a"\nstart = 377095057\nend = 377100000\nlabel = "${label}"\n`);
    await settled(view);
    await show(view, "a");
    const heading = details(view).locator(".heading");
    await expect(heading).toHaveText(label);
    expect(await heading.evaluate((h) => h.scrollHeight - h.clientHeight)).toBeLessThanOrEqual(1);
  });
});

test.describe("the notes' lane", () => {
  /** How far under the axis the first row begins. */
  const lane = (view: Locator) => view.evaluate((v) => {
    const c = v.shadowRoot!.querySelector<HTMLElement>('[part~="row-name"]')!;
    return parseFloat(c.style.top) - parseFloat(c.style.height || "28") / 2;
  });
  const ID = /^recording_id = "(.*)"$/m.exec(readFileSync("fixtures/identify-swd.annotations.toml", "utf8"))![1];
  const note = (id: string, start: number, end: number, channel = "SWCLK") => `[[annotation]]\nid = "${id}"\nstart = ${start}\nend = ${end}\nchannels = ["${channel}"]\nlabel = "${id}"\n`;
  const written = async (view: Locator, ...notes: string[]) => {
    await view.evaluate((v, text) => void ((v as unknown as Viewer).annotationsText = text), `format = "tickwave-annotations/1"\nrecording_id = "${ID}"\n\n${notes.join("\n")}`);
    await settled(view);
    return lane(view);
  };

  test("is there only for notes on the channels shown, a line high, or two where notes overlap", async ({ page }) => {
    const view = await open(page, `src=${IDENTIFY}&channels=SWCLK`);
    const without = await lane(view);
    expect(without).toBeLessThan(36);
    const one = await written(view, note("a", 100_000_000, 110_000_000), note("b", 400_000_000, 410_000_000));
    expect(one).toBeCloseTo(without + 22, 0);
    const two = await written(view, note("a", 100_000_000, 300_000_000), note("b", 200_000_000, 410_000_000), note("c", 250_000_000, 420_000_000));
    expect(two).toBeCloseTo(without + 40, 0);
    // Overlapping, too short to show it with the whole recording in sight.
    expect(await written(view, note("a", 100_000_000, 100_002_000), note("b", 100_001_000, 100_003_000))).toBe(two);
    // None is on a channel shown: no room, and nothing said of it.
    expect(await written(view, note("a", 100_000_000, 110_000_000, "SWDIO"))).toBe(without);
    await expect(view.locator(".lane-says")).toHaveCount(0);
  });

  test("has as many lines wherever the window is", async ({ page }) => {
    const view = await open(page, `src=${IDENTIFY}&channels=SWCLK`);
    // Two moments 0.1 ms apart: on one another with all of it in sight, and far apart in a short window.
    const two = await written(view, ...["a", "b"].map((id, i) => note(id, 100_000_000 + 100_000 * i, 0).replace("end = 0\n", "")));
    await setWindow(view, 99_900_000, 100_200_000);
    await settled(view);
    // Laid out anew there, too.
    await page.setViewportSize({ width: 1000, height: 700 });
    await expect.poll(() => view.evaluate((v) => v.getBoundingClientRect().width)).toBeLessThan(1000);
    await settled(view);
    expect(await lane(view)).toBe(two);
    expect(two).toBeCloseTo((await written(view)) + 40, 0);
  });

  test("a press on a note opens its card, with or without a text, unless the page takes the press for itself", async ({ page }) => {
    const view = await open(page, `src=${IDENTIFY}&channels=SWCLK`);
    const texted = `${note("b", 400_000_000, 410_000_000)}text = "What b says."\n`;
    const lines = (await lane(view)) + 12;
    await written(view, note("a", 100_000_000, 110_000_000), texted);
    const whole = await windowOf(view);
    /** Presses the note over `tick`, the whole recording in the window: a press on a note goes to it. */
    const press = async (tick: number) => {
      await setWindow(view, whole.start, whole.end);
      await settled(view);
      await page.evaluate(() => scrollTo(0, 0));
      const plot = (await view.locator(".plot").boundingBox())!;
      const x = await view.evaluate((v, [tick, left, right]) => {
        const at = (x: number) => (v as unknown as { tickAt(x: number): number }).tickAt(x);
        return left + ((tick - at(left)) / (at(right) - at(left))) * (right - left);
      }, [tick, plot.x + 300, plot.x + plot.width - 100]);
      await page.mouse.click(x, plot.y + lines);
    };
    const heading = details(view).locator(".heading");
    await press(105_000_000);
    await expect(heading).toHaveText("a");
    await expect(details(view).locator(".prose .text")).toHaveCount(0);
    await press(405_000_000);
    await expect(heading).toHaveText("b");
    await expect(details(view).locator(".prose .text")).toHaveText("What b says.");
    await details(view).getByRole("button", { name: "Shut" }).click();
    await expect(details(view)).toBeHidden();
    await view.evaluate((v) => v.addEventListener("tickwave-annotation", (e) => {
      e.preventDefault();
      v.dataset.pressed = (e as CustomEvent<{ id: string }>).detail.id;
    }));
    await press(105_000_000);
    await expect(view).toHaveAttribute("data-pressed", "a");
    await settled(view);
    await expect(details(view)).toBeHidden();
  });
});

test.describe("the line of its axis", () => {
  const moves = (view: Locator) => view.locator(".corner");
  const errors = (view: Locator) => view.locator('[part~="errors-button"]');
  const decoded = async (view: Locator) => {
    await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), BUS);
    await expect(errors(view)).toBeVisible({ timeout: 20_000 });
    await settled(view);
  };

  test("says how many errors there are, and a press goes to the first and opens its card", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 760 });
    const view = await open(page, `src=${NAKS}`);
    await expect(errors(view)).toHaveCount(0);
    await decoded(view);
    await expect(errors(view)).toHaveText("100errors");
    // On the axis's own line: over the names, and no higher than the axis.
    const [line, axis] = await view.evaluate((v) => [".corner", ".plot"].map((s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().top));
    expect(line).toBeCloseTo(axis, 0);
    await errors(view).click();
    await expect(details(view).locator(".named")).toHaveClass(/wrong/);
    const first = Number((await picked(view))!.split("/").at(-1));
    const { start, end } = await windowOf(view);
    expect(first).toBeGreaterThanOrEqual(start);
    expect(first).toBeLessThan(end);
    // As a citation shows it, over a good part of the plot: it lasts 22.5 us.
    expect(end - start).toBeLessThan(60_000);
    // Nobody answers the capture's first address; its next is asked for at 143.75 us.
    expect(first).toBeLessThan(143_750);
  });

  test("goes with the plot past its foot, as the axis does, and never over the card", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 400 });
    const view = await atRead(page, `&style=${encodeURIComponent("margin-bottom: 1500px; --tickwave-toolbar-top: 60px")}`);
    for (const past of [30, 5, -40]) {
      await view.evaluate((v, past) => scrollBy({ top: v.shadowRoot!.querySelector(".stage")!.getBoundingClientRect().bottom - 60 - past, behavior: "instant" }), past);
      await expect(async () => {
        const [line, foot] = await view.evaluate((v) => [".corner", ".stage"].map((s) => v.shadowRoot!.querySelector(s)!.getBoundingClientRect().bottom));
        expect(line).toBeLessThanOrEqual(foot + 0.5);
      }).toPass({ timeout: 2000 });
    }
  });

  test("on a phone stands over the axis once there is anything in it, and the rows stay where they are as it comes", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 700 });
    const view = await open(page, `src=${IDENTIFY}`);
    await expect(moves(view)).toBeHidden();
    await page.evaluate(() => scrollTo(0, 60));
    const was = await laid(view);
    await setWindow(view, 100_000_000, 200_000_000);
    await expect(moves(view)).toBeVisible();
    const now = await laid(view);
    expect(now.height - was.height).toBeCloseTo(34, 0);
    expect(now.rows).toBeCloseTo(was.rows, 0);
    // Over the axis, and none of it on it.
    const [low, axis] = await view.evaluate((v) => [v.shadowRoot!.querySelector(".corner")!.getBoundingClientRect().bottom, v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect().top]);
    expect(low).toBeLessThanOrEqual(axis + 0.5);
  });

  test("on a phone, errors found while a card is open leave its rows and the card where they are", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 700 });
    const view = await open(page, `src=${NAKS}&style=${encodeURIComponent("margin-block: 200px 1500px")}`);
    const clock = '[[decode]]\nid = "beat"\ndecoder = "clock"\nversion = 1\ninputs = { clock = "TX" }\n';
    await view.evaluate((v, r) => Object.assign(v, { recipe: r, selectedItem: "beat/session/2034722" }), clock);
    await expect(details(view)).toBeVisible();
    await risen(view);
    await settled(view);
    await expect(moves(view)).toBeHidden();
    const was = await laid(view);
    await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), `${clock}\n${BUS}`);
    await expect(errors(view)).toBeVisible({ timeout: 20_000 });
    await settled(view);
    expect((await laid(view)).rows).toBeCloseTo(was.rows, 0);
  });

  test("on a phone, errors found bring it without scrolling the page, unless it comes in past the screen's top", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 700 });
    const tops = (view: Locator) => view.evaluate((v) => ({ view: v.getBoundingClientRect().top, plot: v.shadowRoot!.querySelector(".plot")!.getBoundingClientRect().top }));
    for (const past of [false, true]) {
      const view = await open(page, `src=${NAKS}`);
      const { plot } = await tops(view);
      await page.evaluate((y) => scrollTo(0, y), past ? plot + 30 : 10);
      const was = await tops(view);
      await decoded(view);
      const now = await tops(view);
      expect(now.plot - now.view - (was.plot - was.view)).toBeCloseTo(34, 0);
      if (past) expect(now.plot).toBeCloseTo(was.plot, 0);
      else expect(now.view).toBeCloseTo(was.view, 0);
    }
  });
});

test("the cells fill their box from the first's start to the last's end, though the item lasts longer", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 760 });
  const view = await open(page, "src=fixtures/cjtag.record.tickwave");
  await view.evaluate((v, r) => void ((v as unknown as Viewer).recipe = r), readFileSync("fixtures/cjtag.recipe.toml", "utf8"));
  // Its first bit is read a clock before it, and its last ends 76 of its 451 ns before it does.
  const id = "cjtag/frame/12225";
  await view.evaluate((v, id) => void ((v as unknown as { selectedItem: string }).selectedItem = id), id);
  await expect.poll(() => picked(view)).toBe(id);
  await risen(view);
  await settled(view);
  const spare = await details(view).evaluate((d) => {
    const box = d.querySelector(".cells .across")!.getBoundingClientRect();
    const cells = [...d.querySelectorAll(".cells .cell")].map((c) => c.getBoundingClientRect());
    return [Math.min(...cells.map((c) => c.left)) - box.left, box.right - Math.max(...cells.map((c) => c.right))];
  });
  for (const px of spare) expect(px).toBeLessThanOrEqual(1);
});

test.describe("a pressed part's bits", () => {
  const cell = (view: Locator, name: string) => details(view).locator(".cells").getByRole("button", { name: new RegExp(`^${name}`) });
  /** The shape's ends where it leaves the cell, the cell's own and the cells' box's, from that. */
  const shape = (view: Locator) =>
    details(view).evaluate((d) => {
      const box = d.querySelector(".cells .across")!.getBoundingClientRect();
      const lit = [...d.querySelectorAll('.cells .cell[aria-expanded="true"]')].map((c) => c.getBoundingClientRect());
      const paths = [...d.querySelectorAll(".cells .joint path")].map((p) => (p.getAttribute("d")!.match(/-?[\d.]+/g) ?? []).map(Number));
      const bits = d.querySelector(".cells .elements")?.getBoundingClientRect() ?? null;
      const last = paths[0] ?? [];
      return { shapes: paths.length, from: [last[0], last.at(-3)!], wide: last[9], cells: lit.map((c) => [c.left - box.left, c.right - box.left]), room: box.width, bits: bits?.width ?? 0 };
    });

  test("hang from it by a shape as wide as it is at its foot and as the bits at theirs, and another part's take its place", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 760 });
    const view = await atRead(page);
    const hangs = async () => {
      const s = await shape(view);
      expect([s.shapes, s.cells.length]).toEqual([1, 1]);
      expect(s.from[0]).toBeCloseTo(s.cells[0][0], 0);
      expect(s.from[1]).toBeCloseTo(s.cells[0][1], 0);
      expect(s.wide).toBeCloseTo(s.bits, 0);
      return s.from;
    };
    await cell(view, "request").click();
    const request = await hangs();
    await cell(view, "data").click();
    const data = await hangs();
    expect(data[0]).toBeGreaterThan(request[1]);
    await expect(cell(view, "request")).toHaveAttribute("aria-expanded", "false");
    await cell(view, "data").click();
    expect(await shape(view)).toMatchObject({ shapes: 0, cells: [], bits: 0 });
  });

  test("keep to it as the cells scroll, and to the box's edge once it is out of sight", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 700 });
    const view = await atRead(page);
    const across = details(view).locator(".cells .across");
    const scroll = async (to: number) => {
      await across.evaluate((a, to) => (a.scrollLeft = to), to);
      await expect.poll(() => across.evaluate((a) => a.scrollLeft)).toBeGreaterThan(to === 0 ? -1 : 10);
    };
    await expect(across).toHaveClass(/\bafter\b/);
    await expect(across).not.toHaveClass(/\bbefore\b/);
    await cell(view, "request").click();
    await scroll(20);
    await expect.poll(async () => Math.round((await shape(view)).from[1] - (await shape(view)).cells[0][1])).toBe(0);
    expect((await shape(view)).from[0]).toBe(0);
    await scroll(9999);
    await expect(across).toHaveClass(/\bbefore\b/);
    await expect(across).not.toHaveClass(/\bafter\b/);
    await expect.poll(async () => (await shape(view)).from).toEqual([0, 0]);
    // The last cell went with the others: none lies over another.
    const at = await across.locator(".cell").evaluateAll((all) => all.map((c) => c.getBoundingClientRect()).map((r) => [r.left, r.right]));
    for (let i = 1; i < at.length; i++) expect(at[i][0]).toBeGreaterThanOrEqual(at[i - 1][1] - 0.5);
  });
});

test("a citation of a note opens its card, as an item's does", async ({ page }) => {
  const view = await open(page, `src=${IDENTIFY}&${NOTES}`);
  await show(view, "dpidr-read");
  await expect(details(view)).toBeVisible();
  await expect(details(view)).toContainText("Reading the debug port's ID register");
  await expect(details(view)).toContainText("A DP read of DPIDR.");
});

test.describe("Open in tickwave", () => {
  const link = (view: Locator) => view.getByRole("link", { name: / in tickwave$/ });
  const PAGE = "https://escapement-project.github.io/tickwave/open.html";
  /** Has this page's own recordings served as ones that others can read. */
  async function publish(page: Page): Promise<string> {
    await page.route("https://example.org/**", async (route) => {
      const { pathname } = new URL(route.request().url());
      const from = await route.fetch({ url: `${new URL(page.url()).origin}${pathname}` });
      await route.fulfill({ response: from, headers: { ...from.headers(), "access-control-allow-origin": "*", "access-control-expose-headers": "*" } });
    });
    return `site=https://example.org&src=${RECORD}`;
  }
  const published = async (page: Page, query: string) => open(page, `${await publish(page)}&${query}`);
  const names = async (view: Locator) => {
    const url = new URL((await link(view).getAttribute("href"))!);
    return { page: `${url.origin}${url.pathname}`, ...Object.fromEntries(url.searchParams) };
  };

  test("names the recording, the stretch on screen, the cursors and the item selected, as they are when it's pressed", async ({ page }) => {
    const view = await published(page, READ);
    await expect(link(view)).toHaveAttribute("target", "_blank");
    expect(await names(view)).toEqual({ page: PAGE, src: `https://example.org/${RECORD}` });
    await show(view, TRANSFER);
    await setWindow(view, 377_090_000, 377_150_000);
    await settled(view);
    // Pressed with any button, or come to by key.
    for (const come of [() => link(view).dispatchEvent("pointerdown", { button: 1 }), () => link(view).focus()]) {
      await come();
      expect(await names(view)).toEqual({ page: PAGE, src: `https://example.org/${RECORD}`, annotation: TRANSFER, window: "377090000 377150000" });
      await details(view).getByRole("button", { name: "Shut" }).click();
      await view.evaluate((v) => void ((v as unknown as { cursors: object }).cursors = { a: 377_100_000, b: 377_120_000 }));
      await link(view).dispatchEvent("pointerdown");
      expect(await names(view)).toEqual({ page: PAGE, src: `https://example.org/${RECORD}`, window: "377090000 377150000", cursors: "377100000 377120000" });
      await view.evaluate((v) => void ((v as unknown as { cursors: null }).cursors = null));
      await show(view, TRANSFER);
      await setWindow(view, 377_090_000, 377_150_000);
    }
  });

  test("is there on a view that is shut, and names what it opens with, or what it showed as it was shut", async ({ page }) => {
    await page.goto(`${VIEW}?${await publish(page)}&${READ}`);
    const view = page.locator("#v");
    const toggle = view.locator(".toggle");
    await expect(view.locator(".facts")).toContainText("KiB");
    const was = await link(view).boundingBox();
    await link(view).focus();
    expect(await names(view)).toEqual({ page: PAGE, src: `https://example.org/${RECORD}`, window: new URLSearchParams(READ).get("window") });
    await toggle.click();
    await settled(view);
    expect(await link(view).boundingBox()).toEqual(was);
    await setWindow(view, 377_090_000, 377_150_000);
    await settled(view);
    await toggle.click();
    await link(view).dispatchEvent("pointerdown");
    expect(await names(view)).toEqual({ page: PAGE, src: `https://example.org/${RECORD}`, window: "377090000 377150000" });
  });

  test("isn't there for a recording of the reader's own machine, nor on a view that has the full tools", async ({ page }) => {
    const local = await open(page, `src=${RECORD}`);
    await expect(link(local)).toBeHidden();
    // Its own site's Open page reads what that site serves.
    await local.evaluate((v) => void ((v as unknown as Viewer).openPage = "/open.html"));
    await expect(link(local)).toBeVisible();
    expect((await names(local)).page).toBe(`${new URL(page.url()).origin}/open.html`);
    await expect(link(await published(page, "editor"))).toBeHidden();
  });
});

test.describe("opening", () => {
  /** Each animation of the view's own that began, and whether there were rows to see. */
  const watch = (page: Page) =>
    page.addInitScript(() => {
      const w = window as unknown as { rose: boolean[] };
      w.rose = [];
      const see = () => {
        const viewer = document.querySelector("#v")?.shadowRoot?.querySelector(".viewer");
        if (!viewer) return void requestAnimationFrame(see);
        viewer.addEventListener("animationstart", (e) => e.target === viewer && w.rose.push(viewer.querySelector('[part~="row-name"]') !== null));
      };
      see();
    });
  const rose = (page: Page) => page.evaluate(() => (window as unknown as { rose: boolean[] }).rose);

  test("a view rises as its rows come, each time it's opened, and not where the page has it open", async ({ page }) => {
    await watch(page);
    await open(page, `src=${RECORD}`);
    expect(await rose(page)).toEqual([]);
    // Its rows come some frames after it is opened.
    await page.route(`**/${RECORD}`, async (route) => {
      await new Promise((r) => setTimeout(r, 200));
      await route.continue();
    });
    await page.goto(`${VIEW}?src=${RECORD}`);
    const view = page.locator("#v");
    const toggle = view.locator(".toggle");
    await toggle.click();
    await settled(view);
    await expect.poll(() => rose(page)).toEqual([true]);
    await toggle.click();
    await expect(view.locator(".viewer")).toBeHidden();
    await toggle.click();
    await expect.poll(() => rose(page)).toEqual([true, true]);
  });

  test("it only comes in sight where the reader asks for less motion", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await watch(page);
    await page.goto(`${VIEW}?src=${RECORD}`);
    const view = page.locator("#v");
    await view.locator(".toggle").click();
    await settled(view);
    await expect(view.locator(".viewer")).toHaveClass(/\brises\b/);
    await page.waitForTimeout(100);
    expect(await rose(page)).toEqual([]);
  });
});

test("the keys are said to a reader who comes by them, not on a phone", async ({ browser, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium can be a phone");
  for (const isMobile of [false, true]) {
    const context = await browser.newContext({ hasTouch: isMobile, isMobile, viewport: { width: 390, height: 700 } });
    const page = await context.newPage();
    const view = await open(page, `src=${IDENTIFY}`);
    await view.evaluate((v) => (v as HTMLElement).focus());
    await expect(view.locator(".hint.shown")).toHaveCount(isMobile ? 0 : 1);
    await context.close();
  }
});

test("on the narrowest phone each button's words are on one line, and all are in the view", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 568 });
  await page.route("https://example.org/**", async (route) => {
    const from = await route.fetch({ url: `${new URL(page.url()).origin}${new URL(route.request().url()).pathname}` });
    await route.fulfill({ response: from, headers: { ...from.headers(), "access-control-allow-origin": "*", "access-control-expose-headers": "*" } });
  });
  const padding = "--tickwave-open-button-padding: 8px 14px; --tickwave-open-button-size: 14px";
  const view = await open(page, `site=https://example.org&src=${RECORD}&download&style=${encodeURIComponent(padding)}`);
  const [box, ...buttons] = await view.evaluate((v) => [v, ...v.shadowRoot!.querySelectorAll(".actions > :not([hidden])")].map((e) => e.getBoundingClientRect().toJSON() as DOMRect));
  expect(buttons).toHaveLength(3);
  for (const b of buttons) {
    expect(b.height).toBeCloseTo(buttons.at(-1)!.height, 0);
    expect(b.left).toBeGreaterThanOrEqual(box.left);
    expect(b.right).toBeLessThanOrEqual(box.right);
  }
});

test("on a phone the name and the facts have the whole width, and the buttons a line under them, where Open stands as Close does", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 700 });
  await page.goto(`${VIEW}?src=${RECORD}&download`);
  const view = page.locator("#v");
  const toggle = view.locator(".toggle");
  await expect(toggle).toHaveText("Open");
  const [facts, box] = [(await view.locator(".facts").boundingBox())!, (await view.locator(".summary").boundingBox())!];
  expect(facts.width).toBeGreaterThan(box.width - 30);
  const was = (await toggle.boundingBox())!;
  expect(was.y).toBeGreaterThanOrEqual(facts.y + facts.height);
  await view.evaluate((v) => void ((v as unknown as Viewer).openPage = "/open.html"));
  await toggle.click();
  await settled(view);
  await expect(toggle).toHaveText("Close");
  expect(await toggle.boundingBox()).toEqual(was);
});
