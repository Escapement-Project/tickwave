// The Open page's side of the notes: what a reader writes on the view's card goes into the sidecar,
// which the page lists, checks and saves; and the view's parts that stands on: the cursor and
// annotation events, and a sidecar handed in as text. Expected files are written out by hand from
// ANNOTATIONS.md's layout, not taken from the editor. writing.spec.ts has the form itself.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { facts, sendFile } from "./corner.ts";
import { holdable } from "./held.ts";
import { notesBeside } from "./lists.ts";
import { asks, channel, editNote, ends, figureIs, figureName, figures, form, id, kind, label, looks, newRole, noteButton, press, put, spread, text, typeEnd, wrong } from "./note.ts";
import { flag } from "./measures.ts";
import { fromPageMenu } from "./menus.ts";
import { watchKeys, wireKey } from "./rows.ts";
import { details, entry, noted } from "./shelf.ts";

const SITE = "/dist/site/";
const IDENTIFY = `${SITE}open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml`;
const SIDECAR = readFileSync("fixtures/identify-swd.annotations.toml", "utf8");

async function viewReady(page: Page): Promise<Locator> {
  const view = page.locator("tickwave-view");
  await view.evaluate(
    (v) => new Promise<void>((resolve) => (v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!.width > 0 ? resolve() : v.addEventListener("tickwave-ready", () => resolve(), { once: true }))),
  );
  return view;
}

/** Drags along the time axis from `from` to `to`, as fractions of the plot's width. */
async function select(page: Page, view: Locator, from: number, to: number): Promise<void> {
  const box = (await view.locator(".plot .drawing").boundingBox())!;
  const y = box.y + 12;
  await page.mouse.move(box.x + box.width * from, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * to, y, { steps: 6 });
  await page.mouse.up();
}

/** A time as a reading of identify-swd has it: its ticks are nanoseconds. */
const ms = (t: number) => `${(t / 1e6).toFixed(6)} ms`;

/** The view's hand-written sidecar text, as the editor last handed it in. */
const handed = (view: Locator) => view.evaluate((v) => (v as unknown as { annotationsText: string | null }).annotationsText);

/** Where `el` is on the page, to check it did not move. A scroll is not a move. */
const at = (el: Locator) =>
  el.evaluate((e) => {
    const b = e.getBoundingClientRect();
    return { x: Math.round(b.x + scrollX), y: Math.round(b.y + scrollY) };
  });

/** The pointer on a label of the lane at the plot's top, halfway along it: where it is on screen. */
async function laneLabel(page: Page, view: Locator): Promise<[number, number]> {
  const box = (await view.locator(".plot").boundingBox())!;
  const x = box.x + box.width / 2;
  let y = box.y + 2;
  for (; y < box.y + 40; y += 2) {
    await page.mouse.move(x, y);
    if ((await view.locator(".plot").evaluate((p) => (p as HTMLElement).style.cursor)) === "pointer") break;
  }
  expect(y).toBeLessThan(box.y + 40);
  return [x, y];
}

/** Whether the plot has a pixel of `[r, g, b]`. */
const drawn = (view: Locator, rgb: readonly number[]) =>
  view.evaluate((v, rgb) => {
    const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
    const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
    for (let o = 0; o < data.length; o += 4) if (rgb.every((c, i) => data[o + i] === c)) return true;
    return false;
  }, rgb);

/** The sidecar as Save gives it, for a recording by its address. */
async function download(page: Page): Promise<{ name: string; text: string }> {
  const [d] = await Promise.all([page.waitForEvent("download"), page.locator("#save").click()]);
  return { name: d.suggestedFilename(), text: readFileSync((await d.path())!, "utf8") };
}

/** Opens IDENTIFY with its sidecar held back, and the view not ready until the function given back
 * is called: it resolves once the view is, with where the page is scrolled then. */
async function arriving(page: Page): Promise<() => Promise<number>> {
  let letIn = () => {};
  const held = new Promise<void>((resolve) => (letIn = resolve));
  await page.route((url) => url.pathname.endsWith("/identify-swd.annotations.toml"), async (route) => {
    await held;
    await route.continue();
  });
  await page.goto(IDENTIFY);
  await expect(page.locator("#name")).toBeVisible();
  // After the page's own listener, which it adds with the view.
  await page.locator("tickwave-view").evaluate((v) => {
    const w = window as unknown as { arrived: Promise<number> };
    w.arrived = new Promise((resolve) => v.addEventListener("tickwave-ready", () => resolve(scrollY), { once: true }));
  });
  return () => {
    letIn();
    return page.evaluate(() => (window as unknown as { arrived: Promise<number> }).arrived);
  };
}

/** Longer than a smooth scroll into sight takes in either browser. */
const SCROLLED = 800;

test("a press held on the recording's name as the recording arrives is taken: the page holds still under it", async ({ page }) => {
  const arrive = await arriving(page);
  await page.locator("#name").hover();
  await page.mouse.down();
  await arrive();
  await page.waitForTimeout(SCROLLED);
  await page.mouse.up();
  await expect(page.locator("#about")).toBeVisible();
});

test("a new annotation covers the span between the cursors, whichever is first", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await notesBeside(page);
  await expect(page.locator("#notes .pick").first()).toBeVisible();
  const cursors = () => view.evaluate((v) => (v as unknown as { cursors: { a: number | null; b: number | null } }).cursors);
  const box = (await view.locator(".plot").boundingBox())!;
  const y = box.y + box.height * 0.6;
  await page.mouse.click(box.x + box.width * 0.7, y);
  await expect.poll(async () => (await cursors()).a).not.toBeNull();
  await page.mouse.click(box.x + box.width * 0.5, y);
  await expect.poll(async () => (await cursors()).b).not.toBeNull();
  const { a, b } = await cursors();
  expect(b!).toBeLessThan(a!);
  await noteButton(view).click();
  await expect(ends(view)).toHaveText(`${ms(b!)} to ${ms(a!)}`);
});

test("a new annotation from A to B goes at the end of the sidecar, which keeps every byte it had", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  const name = page.locator("#name");
  const where = await at(name);
  await notesBeside(page);
  expect(await at(name)).toEqual(where);
  // The sidecar's own annotations, in its order: the hand-written file's first.
  await expect(page.locator("#notes .pick .what").first()).toHaveText(/^first-wait/);

  await select(page, view, 0.3, 0.6);
  const span = await view.evaluate((v) => (v as unknown as { selection: { start: number; end: number } }).selection);
  await noteButton(view).click();
  await expect(ends(view)).toHaveText(`${ms(span.start)} to ${ms(span.end)}`);
  await label(view).fill("A burst of clocks");
  await press(view, "more").click();
  await expect(id(view)).toHaveAttribute("placeholder", "a-burst-of-clocks");
  await put(view);
  await expect(details(view).locator(".heading")).toHaveText("A burst of clocks");
  await expect(page.locator("#notes .pick .what", { hasText: "a-burst-of-clocks" })).toHaveCount(1);
  await expect(page.locator("#save")).toHaveAttribute("title", "Save the notes, the decoders, the persistence views and how it opens as identify-swd.annotations.toml");
  await expect(page.locator("#edit-state")).toHaveText("");

  const table = `\n[[annotation]]\nid = "a-burst-of-clocks"\nstart = "${ms(span.start)}"\nend = "${ms(span.end)}"\nlabel = "A burst of clocks"\n`;
  expect(await handed(view)).toBe(SIDECAR + table);
  const saved = await download(page);
  expect(saved).toEqual({ name: "identify-swd.annotations.toml", text: SIDECAR + table });
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Downloaded identify-swd.annotations.toml");
  await expect(page.locator("#save")).toBeHidden();
  // The next change brings Save back.
  await editNote(page, view, "a-burst-of-clocks");
  await label(view).fill("A burst of clocks, then");
  await put(view);
  await expect(page.locator("#save")).toBeVisible();
  await expect(page.locator("#edit-state")).toHaveText("");
});

test("a note that goes in the second time takes back why it couldn't the first", async ({ page }) => {
  await page.route("**/tickwave-convert.wasm", (route) => route.fulfill({ status: 404 }), { times: 1 });
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await noteButton(view).click();
  await spread(view);
  await label(view).fill("Twice");
  await press(view, "add").click();
  await expect(page.locator("#problem")).toContainText("The sidecar can't be edited here");
  await put(view);
  await expect(page.locator("#problem")).toBeHidden();
});

for (const width of [1440, 700])
  test(`at ${width} px, what the reader goes on to while a note is on its way into the file stays as they have it: the find they type in, and cursors they place`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const { hold, release } = await holdable(page);
    await page.goto(IDENTIFY);
    const view = await viewReady(page);
    const cursors = (to?: { a: number; b: number }) =>
      view.evaluate((v, to) => {
        const at = v as unknown as { cursors: { a: number | null; b: number | null } };
        if (to) at.cursors = to;
        return at.cursors;
      }, to);
    const field = view.locator('[part~="list-find"]');
    await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("attach"));
    await expect(details(view)).toBeVisible();
    await expect(noted(view)).toHaveText(/^[1-9]/);
    const notes = Number(await noted(view).textContent());
    await noteButton(view).click();
    await spread(view);
    await label(view).fill("On its way");
    await hold();
    await press(view, "add").click();
    await entry(view, "find").click();
    await field.pressSequentially("0x");
    const its = (await ends(view).textContent())!;
    await cursors({ a: 377_000_000, b: 377_100_000 });
    // It has the ends it was sent with.
    await expect(ends(view)).toHaveText(its);
    await release();
    await expect(noted(view)).toHaveText(`${notes + 1}`);
    await expect(form(view)).toHaveCount(0);
    await expect(field).toBeFocused();
    await page.keyboard.type("1A");
    await expect(field).toHaveValue("0x1A");
    expect(await cursors()).toEqual({ a: 377_000_000, b: 377_100_000 });
  });

test("a note the page takes after the reader has moved on leaves the focus where they went; one taken while they stay on the card focuses that", async ({ page }) => {
  const { hold, release } = await holdable(page);
  const focused = () => view.evaluate((v) => (document.activeElement === v ? (v.shadowRoot!.activeElement as HTMLElement).className : null));
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await notesBeside(page);
  await expect(page.locator("#notes .pick").first()).toBeVisible();
  await select(page, view, 0.3, 0.6);
  await noteButton(view).click();
  await label(view).fill("A burst of clocks");
  // Add, then on to the plot before the page has taken the note.
  await hold();
  await press(view, "add").click();
  await expect(press(view, "add")).toHaveAttribute("aria-disabled", "true");
  await view.locator(".plot").focus();
  await release();
  await expect(form(view)).toBeHidden();
  expect(await focused()).toMatch(/\bplot\b/);
  // Change, staying on the card: its heading's card takes the focus once the change lands.
  await details(view).getByRole("button", { name: "Change the note" }).click();
  await label(view).fill("A burst of clocks, then");
  await hold();
  await press(view, "add").click();
  await expect(label(view)).not.toBeFocused();
  await release();
  await expect(form(view)).toBeHidden();
  await expect(details(view).locator(".heading")).toHaveText("A burst of clocks, then");
  expect(await focused()).toMatch(/\bcard\b/);
  expect(await handed(view)).toContain('label = "A burst of clocks, then"');
});

test("changes pressed one straight after another are all made, each to the note it was pressed on", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await editNote(page, view, "attach");
  await label(view).fill("Attaching, in short");
  // first-wait goes past attach, which the form is on, then line-reset.
  await press(view, "add").evaluate((add) => {
    (add as HTMLElement).click();
    const down = document.querySelector<HTMLElement>('[aria-label="Move down: first-wait"]')!;
    down.click();
    down.click();
  });
  const ids = async () => [...((await handed(view)) ?? "").matchAll(/^id = "(.*)"$/gm)].slice(0, 4).map((m) => m[1]);
  await expect.poll(ids).toEqual(["attach", "line-reset", "first-wait", "jtag-to-swd"]);
  const attach = async () => (await handed(view))!.split("[[annotation]]").find((t) => t.includes('id = "attach"'));
  expect(await attach()).toContain('label = "Attaching, in short"');
  await expect(form(view)).toBeHidden();
  await expect(details(view).locator(".heading")).toHaveText("Attaching, in short");
});

test("Add pressed twice adds one annotation, and refuses nothing", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await notesBeside(page);
  await select(page, view, 0.3, 0.6);
  await expect(page.locator("#notes li")).not.toHaveCount(0);
  const notes = await page.locator("#notes li").count();
  await noteButton(view).click();
  await label(view).fill("Pressed twice");
  await press(view, "add").evaluate((b) => {
    (b as HTMLElement).click();
    (b as HTMLElement).click();
    // Another change after them: once it's made, so are they.
    document.querySelector<HTMLElement>('[aria-label="Move down: first-wait"]')!.click();
  });
  await expect.poll(async () => (await handed(view))!.indexOf('"first-wait"') > (await handed(view))!.indexOf('"attach"')).toBe(true);
  await expect(page.locator("#notes li")).toHaveCount(notes + 1);
  await expect(form(view)).toBeHidden();
  await expect(details(view).locator(".heading")).toHaveText("Pressed twice");
});

test("a note added comes on the card where another change to the file overtakes its reading", async ({ page }) => {
  // Each text names a file of its own, which holds that text's reading back until it's let go.
  const letGo = new Map<string, () => void>();
  await page.route("**/fixtures/held-*.jsonl", async (route) => {
    const name = /held-(\w+)/.exec(route.request().url())![1];
    await new Promise<void>((go) => letGo.set(name, go));
    await route.fulfill({ contentType: "text/plain", body: readFileSync("fixtures/identify-swd.swd.jsonl", "utf8") });
  });
  const own = SIDECAR.replace(/^include = .*\n/m, "");
  const holding = (held: string) => `${own.replace("\n\n", `\ninclude = ["held-${held}.jsonl"]\n\n`)}\n[[annotation]]\nid = "added"\nstart = 377_100_000\nlabel = "Just added"\n`;
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml");
  const view = page.locator("#v");
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  // The page's half of writing a note: it gives the view the text that has it.
  await view.evaluate((v, first) => {
    const at = v as unknown as { annotationsText: string } & Record<symbol, (w: object) => void>;
    at[Symbol.for("tickwave-view/writing/1")]({ measure: () => null, added: () => true, removes: () => false, remove: async () => null, put: async () => ((at.annotationsText = first), null) });
  }, holding("first"));
  await select(page, view, 0.3, 0.6);
  await noteButton(view).click();
  await label(view).fill("Just added");
  await press(view, "more").click();
  await id(view).fill("added");
  await press(view, "add").click();
  await expect.poll(() => letGo.has("first")).toBe(true);
  await view.evaluate((v, second) => void ((v as unknown as { annotationsText: string }).annotationsText = second), holding("second"));
  await expect.poll(() => letGo.has("second")).toBe(true);
  letGo.get("first")!();
  await page.waitForTimeout(300);
  letGo.get("second")!();
  await expect(form(view)).toBeHidden();
  await expect(details(view)).toBeVisible();
  await expect(details(view).locator(".heading")).toHaveText("Just added");
  // Gone from the file, it takes its card with it.
  await view.evaluate((v, without) => void ((v as unknown as { annotationsText: string }).annotationsText = without), own);
  await expect(details(view)).toBeHidden();
});

test("the note on the card stays where its view changes while its decode is bound again, as for one back on its page after a while", async ({ page }) => {
  await page.clock.install();
  const tables = '\n\n[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n[[annotation]]\nid = "named"\nref = "wire/transfer/377095057"\nlabel = "A name"\n\n';
  await page.route("**/fixtures/own.annotations.toml", (r) => r.fulfill({ contentType: "text/plain", body: SIDECAR.replace('annotations/1"', 'annotations/1.1"').replace("\n\n", tables) }));
  await page.goto("/e2e/pages/view.html?open&editor&src=fixtures/identify-swd.tickwave&annotations=fixtures/own.annotations.toml");
  const view = page.locator("#v");
  const show = (id: string) => view.evaluate((v, id) => (v as unknown as { show(id: string): Promise<unknown> }).show(id).then(() => {}), id);
  // Once a decoded item's name is in, the decode is bound, and the notes shown have it among them.
  await show("named");
  await expect(details(view).locator(".heading")).toHaveText(/^A name/);
  await show("first-wait");
  await expect(details(view).locator(".heading")).toHaveText("The target answers WAIT");
  const kept = await view.evaluateHandle((v) => ({ v, at: v.parentElement! }));
  await kept.evaluate(({ v }) => v.remove());
  await page.clock.fastForward(11_000);
  await page.clock.resume();
  // Back, and changed by its page all the while the decode binds, each an update of its own.
  await kept.evaluate(async ({ v, at }) => {
    at.append(v);
    for (let i = 0; i < 40; i++) {
      await new Promise((r) => setTimeout(r, 0));
      v.toggleAttribute("download");
    }
  });
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await expect(details(view)).toBeVisible();
  await expect(details(view).locator(".heading")).toHaveText("The target answers WAIT");
});

test("on a recording with no sidecar, the lane a note adds takes a click as a row does, placing cursor A, and what holds nothing is nothing to save", async ({ page }) => {
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave`);
  const view = await viewReady(page);
  await noteButton(view).click();
  await expect(form(view)).toBeVisible();
  await spread(view);
  await expect(page.locator("#save")).toBeHidden();
  // The lane under the axis, empty: a click there places cursor A.
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + 30);
  await expect(flag(view, "a")).toBeVisible();
  await select(page, view, 0.3, 0.6);
  await label(view).fill("A burst of clocks");
  await put(view);
  await expect(page.locator("#save")).toBeVisible();
  await download(page);
  await expect(page.locator("#save")).toBeHidden();
  await editNote(page, view, "a-burst-of-clocks");
  await label(view).fill("Clocks");
  await put(view);
  await expect(page.locator("#save")).toBeVisible();
});

test("the form offers the roles the sidecar declares; an id that breaks a rule is refused on the card, the sidecar staying as it was", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await editNote(page, view, "attach");
  await press(view, "more").click();
  // The SWD generator's file declares probe and target, in that order.
  await expect(form(view).locator('[data-key^="paint "]')).toHaveText(["probe drives", "target drives"]);
  await id(view).fill("dpidr-read");
  await press(view, "add").click();
  await expect(wrong(view)).toContainText("dpidr-read");
  await expect(wrong(view).locator("div").first()).toHaveText(/^(The sidecar wouldn't check with that change:|That change can't be made: )/);
  await expect(label(view)).toBeFocused();
  expect(await handed(view)).toBe(SIDECAR);
  await expect(page.locator("#save")).toBeHidden();
  await id(view).fill("attach");
  await press(view, "paint target").click();
  await expect(press(view, "paint target")).toHaveAttribute("aria-pressed", "true");
  await put(view);
  await expect.poll(() => handed(view)).toContain('paint = "target"');
});

test("a role named on the form draws the wire as the note is written, and is in the file with the note it paints; Discard takes both", async ({ page }) => {
  await watchKeys(page);
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await select(page, view, 0.3, 0.5);
  await noteButton(view).click();
  await label(view).fill("The bootloader answers");
  await channel(view, "SWCLK").check();
  await press(view, "more").click();
  await press(view, "paint target").click();
  await press(view, "new-role").click();
  // It takes the place of the one pressed.
  await expect(press(view, "paint target")).toHaveAttribute("aria-pressed", "false");
  await expect(newRole(view)).toBeFocused();
  await newRole(view).fill("The bootloader");
  const [green, blue] = [[0x0f, 0x8a, 0x6c], [0x2a, 0x78, 0xd6]];
  await expect.poll(() => drawn(view, green)).toBe(true);
  await looks(view).and(view.getByLabel("blue, dashed 6 3")).check();
  await expect.poll(() => drawn(view, blue)).toBe(true);
  expect(await drawn(view, green)).toBe(false);
  await put(view);
  const file = (await handed(view))!;
  const role = '\n[[role]]\nname = "the_bootloader"\nlabel = "The bootloader"\ncolour = ["#2a78d6", "#3987e5"]\ndash = [6, 3]\n';
  expect(file).toContain(role);
  expect(file).toMatch(/channels = \["SWCLK"\]\nlabel = "The bootloader answers"\npaint = "the_bootloader"\n/);
  await expect.poll(() => drawn(view, blue)).toBe(true);
  await expect.poll(() => wireKey(view, "SWCLK")).toEqual([{ label: "The bootloader", stroke: "#2a78d6", width: 1.5, dash: [9, 4.5] }]);
  // The next note has it to choose, and its look comes last of those a new one can have.
  await noteButton(view).click();
  await press(view, "more").click();
  await expect(press(view, "paint the_bootloader")).toHaveText("The bootloader");
  await press(view, "new-role").click();
  await expect(looks(view).last()).toHaveAccessibleName(/, dashed 6 3$/);
  await newRole(view).press("Escape");
  await asks(view).getByRole("button", { name: "Drop it" }).click();
  page.once("dialog", (d) => void d.accept());
  await fromPageMenu(page, "stage", "Discard the changes");
  await expect.poll(() => handed(view)).toBe(SIDECAR);
  await expect.poll(() => wireKey(view, "SWCLK")).toEqual([]);
});

test("a role with no name, or one there already, is refused at its name; + pressed again adds none, and the role pressed before is back", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await editNote(page, view, "attach");
  await press(view, "more").click();
  await press(view, "paint target").click();
  await press(view, "new-role").click();
  const said = form(view).locator(".new-role .wrong");
  for (const [typed, why] of [["  ", "Say who it is"], ["Probe Drives", "probe drives is there already"]]) {
    await newRole(view).fill(typed);
    await expect(said).toBeEmpty();
    await press(view, "add").focus();
    await press(view, "add").click();
    await expect(newRole(view)).toBeFocused();
    await expect(said).toHaveText(why);
  }
  expect(await handed(view)).toBe(SIDECAR);
  await press(view, "new-role").click();
  await expect(newRole(view)).toBeHidden();
  await expect(press(view, "paint target")).toHaveAttribute("aria-pressed", "true");
  await put(view);
  await expect.poll(() => handed(view)).toContain('paint = "target"');
  expect(await handed(view)).not.toContain("[[role]]");
});

// Every field an annotation has, as a hand might write it, in a file of a later minor version, and
// changes made to it one after another, which the native editor is held to as well.
const EDITS = JSON.parse(readFileSync("../testdata/view/edits.json", "utf8")) as {
  hand: string[];
  generated: string[];
  changes: { note: string; field?: string; value?: string; was?: string; is?: string }[];
};
const EVERY = EDITS.hand.map((l) => `${l}\n`).join("");
const EVERY_GENERATED = EDITS.generated.map((l) => `${l}\n`).join("");

/** Opens EVERY in the editor, or `hand` with what a program wrote, `count` notes between them. */
async function openEvery(page: Page, hand = EVERY, generated = EVERY_GENERATED, count = 4): Promise<Locator> {
  await page.route("**/fixtures/every.annotations.toml", (route) => route.fulfill({ body: hand, contentType: "application/toml" }));
  await page.route("**/fixtures/every.gen.jsonl", (route) => route.fulfill({ body: generated, contentType: "application/jsonl" }));
  await page.goto(`${SITE}open.html?src=../../fixtures/unavailable.tickwave&annotations=fixtures/every.annotations.toml`);
  const view = await viewReady(page);
  await notesBeside(page);
  await expect(page.locator("#notes li")).toHaveCount(count);
  return view;
}

test("a change to one field of an annotation leaves every other as the file has it, those the form can't show or offer too", async ({ page }) => {
  const view = await openEvery(page);
  /** What the form shows of each note, as it opens on it. */
  const shows: Record<string, () => Promise<void>> = {
    alias: async () => {
      // Its channels and its empty text are its own, not the generator's.
      await expect(channel(view, "D")).toBeChecked();
      await expect(channel(view, "I")).not.toBeChecked();
      await expect(text(view)).toHaveAttribute("placeholder", "More, if it needs more");
      await expect(kind(view)).toHaveAttribute("placeholder", "transfer");
    },
    "of-e": () => expect(press(view, "figure rate")).toHaveAttribute("aria-pressed", "true"),
    own: () => expect(press(view, "figure jitter")).toHaveAttribute("aria-pressed", "true"),
  };
  const fields = { label, kind, id, text } as Record<string, (view: Locator) => Locator>;
  /** The two times as a flag takes them, which has no ticks, and as they are then written. */
  const times: Record<string, readonly [typed: string, is: string]> = { start: ["20 us", '"20 µs"'], end: ["80 us", 'end = "80 µs"\nchannels'] };
  let file = EVERY;
  let on: string | null = null;
  for (const { note, field, value = "", was, is } of EDITS.changes) {
    await editNote(page, view, on === "own" && note === "own" && !file.includes('id = "own"') ? "mine" : note);
    if (note !== on) await shows[note]();
    on = note;
    if (field === "channels") await channel(view, value).uncheck();
    else if (field === "measure") await press(view, "figure jitter").click();
    else if (field === "paint") await press(view, "paint probe").click();
    else if (field === "start" || field === "end") await typeEnd(view, field === "start" ? "A" : "B", times[field][0]);
    else if (field) await fields[field](view).fill(value);
    await put(view);
    if (field) {
      expect(file.split(was!).length, `${was} is in the file once`).toBe(2);
      file = file.replace(was!, () => times[field]?.[1] ?? is!);
    }
    await expect.poll(() => handed(view), `${note}'s ${field}`).toBe(file);
  }
  // A label it no longer gives is the generator's, and the measure the file no longer has isn't
  // offered.
  await editNote(page, view, "alias");
  await expect(label(view)).toHaveAttribute("placeholder", "A read");
  await press(view, "cancel").click();
  // Its own figure has More open.
  await editNote(page, view, "mine");
  await expect(press(view, "figure duration")).toBeVisible();
  await expect(press(view, "figure jitter")).toHaveCount(0);
});

/** Two notes with figures: one's own, and a program's that the second names. */
const STATES = `format = "tickwave-annotations/1"
${EDITS.hand[1]}
include = ["every.gen.jsonl"]

[[annotation]]
id = "own"
start = 10000
end = 90000
label = "Own"
values = { read_data = "37.5 MHz", asked = "50 MHz" }   # as the scope gave them

[[annotation]]
id = "alias"
ref = "gen/read"
label = "Mine"
`;

test("the figures a note states are a line each under More, and one that breaks a rule is refused there", async ({ page }) => {
  const read = EDITS.generated.map((l) => (l.includes('"label"') ? l.replace(/}$/, ', "values": {"clock": "10 MHz"}}') : l));
  const view = await openEvery(page, STATES, read.map((l) => `${l}\n`).join(""), 3);
  const lines = () => figures(view).evaluateAll((ls) => ls.map((l) => [...l.querySelectorAll("input")].map((i) => i.value).join(" ").trim()));
  const said = () => figures(view).locator(".wrong:visible").allTextContents();
  const save = () => press(view, "add").click();
  let file = STATES;
  const becomes = (was: string, is: string) => {
    expect(file.split(was).length, was).toBe(2);
    file = file.replace(was, is);
    return expect.poll(() => handed(view)).toBe(file);
  };

  await editNote(page, view, "own");
  expect(await lines()).toEqual(["asked 50 MHz", "read_data 37.5 MHz", ""]);
  await figureIs(figures(view).first()).fill("48 MHz");
  await put(view);
  await becomes('asked = "50 MHz"', 'asked = "48 MHz"');

  await editNote(page, view, "own");
  const [first, third] = [figures(view).first(), figures(view).nth(2)];
  await expect(third.getByRole("button")).toBeHidden();
  await figureName(third).fill("Write data");
  await figureIs(third).fill("49.9MHz");
  // The next one's line is there, and the one filled in can go.
  expect((await lines()).length).toBe(4);
  await expect(third.getByRole("button")).toBeVisible();
  // Said there though it was put away.
  await press(view, "more").click();
  await save();
  await expect(figureName(third)).toBeFocused();
  expect(await said()).toEqual([`name "Write data" is not lower-case letters, digits and '_', starting with a letter`]);
  await expect(third.locator(".wrong")).toBeVisible();
  await expect(wrong(view)).toBeEmpty();
  await figureName(third).fill("write_data");
  expect(await said()).toEqual([]);
  await save();
  await expect(figureIs(third)).toBeFocused();
  expect(await said()).toEqual(['write_data = "49.9MHz" is not a decimal with one space and a unit where it has one, as "37.5 MHz" or "17"']);
  await figureIs(third).fill("49.9 MHz");
  // Of two of one name, the file would take one alone.
  await figureName(figures(view).nth(3)).fill("asked");
  await figureIs(figures(view).nth(3)).fill("17");
  await save();
  await expect(figureName(figures(view).nth(3))).toBeFocused();
  expect(await said()).toEqual(["asked is there already"]);
  expect(await handed(view)).toBe(file);
  await figures(view).nth(3).getByRole("button", { name: "Take the figure out" }).click();
  expect(await lines()).toEqual(["asked 48 MHz", "read_data 37.5 MHz", "write_data 49.9 MHz", ""]);
  await put(view);
  await becomes('asked = "48 MHz" }', 'asked = "48 MHz", write_data = "49.9 MHz" }');

  await editNote(page, view, "own");
  for (const left of [3, 2, 1]) {
    await first.getByRole("button").click();
    await expect(figures(view)).toHaveCount(left);
    await expect(figureName(first)).toBeFocused();
  }
  await put(view);
  await becomes('values = { read_data = "37.5 MHz", asked = "48 MHz", write_data = "49.9 MHz" }   # as the scope gave them\n', "");

  // The figure of the one it names isn't its own.
  await editNote(page, view, "alias");
  expect(await lines()).toEqual([""]);
  await label(view).fill("Still mine");
  await put(view);
  await becomes('"Mine"', '"Still mine"');
});

test("a new note's figures go into the file with it, and are on its card", async ({ page }) => {
  const view = await openEvery(page, STATES, EVERY_GENERATED, 3);
  await noteButton(view).click();
  await spread(view);
  await label(view).fill("The clock");
  await press(view, "more").click();
  // One line is empty, however often a name is begun.
  for (const [typed, lines] of [["a", 2], ["", 1], ["asked", 2]] as const) {
    await figureName(figures(view).first()).fill(typed);
    await expect(figures(view)).toHaveCount(lines);
  }
  await figureIs(figures(view).first()).fill("50 MHz");
  await put(view);
  expect(await handed(view)).toContain('label = "The clock"\nvalues = { asked = "50 MHz" }\n');
  await expect(details(view)).toContainText(/asked\s*50 MHz/);
});

test("a generator's annotation is read, not edited, and a note on it adds a hand-written one that refers to it", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await notesBeside(page);
  const pick = page.locator("#notes .pick", { hasText: "from swd" }).first();
  const [of, , says] = (await pick.locator(".what").textContent())!.split(" · ");
  await pick.click();
  const card = details(view);
  await expect(card.locator(".heading")).toHaveText(says);
  await expect(card.getByRole("button", { name: "Change the note" })).toBeHidden();
  await expect(card.getByRole("button", { name: "Remove the note" })).toBeHidden();
  await card.getByRole("button", { name: "Note", exact: true }).click();
  await expect(press(view, "names")).toHaveText(of);
  await expect(press(view, "names")).toHaveAttribute("aria-pressed", "true");
  await expect(label(view)).toHaveAttribute("placeholder", says);
  // It is where the one it names is.
  await expect(channel(view, "all")).toBeDisabled();
  await label(view).fill("The probe's first request");
  await put(view);
  await expect(card.locator(".heading")).toHaveText("The probe's first request");
  expect(await handed(view)).toBe(`${SIDECAR}\n[[annotation]]\nid = "the-probe-s-first-request"\nref = "${of}"\nlabel = "The probe's first request"\n`);
});

test("a recording with no sidecar starts one, and its annotation lane is there before the first annotation", async ({ page }) => {
  await page.goto(`${SITE}open.html?src=fixtures/session50-cut.tickwave`);
  const view = await viewReady(page);
  const plot = view.locator(".plot");
  // The lane goes in over the rows.
  const rows = async () => (await view.locator(".plot > .scale").first().boundingBox())!.y;
  const before = await rows();
  // A point at cursor A, which Enter places at the middle of the view.
  await plot.focus();
  await page.keyboard.press("Enter");
  await noteButton(view).click();
  await expect(form(view)).toBeVisible();
  await expect.poll(rows).toBeGreaterThan(before);
  const withLane = await rows();
  const start = (await ends(view).textContent())!;
  expect(start).toMatch(/^\d+(\.\d+)?\s(s|ms|µs|ns)$/);
  await label(view).fill("A write");
  // Where the rows lie in each frame until the note is in.
  const moved = view.evaluateHandle((v) => {
    const [seen, scale] = [new Set<number>(), v.shadowRoot!.querySelector(".plot > .scale")!];
    const look = () => (seen.add(Math.round(scale.getBoundingClientRect().y)), requestAnimationFrame(look));
    look();
    return seen;
  });
  const seen = await moved;
  await put(view);
  await expect(page.locator("#notes li")).toHaveCount(1);
  expect(await seen.evaluate((s) => [...s])).toEqual([Math.round(withLane)]);
  // Firefox's box can be off by 2^-15 px from one measure to the next; a lane is whole pixels.
  expect(await rows()).toBeCloseTo(withLane, 2);

  const contentId = (await facts(page))["Content id"];
  expect(await download(page)).toEqual({
    name: "session50-cut.annotations.toml",
    text: `format = "tickwave-annotations/1"\nrecording = "session50-cut.tickwave"\nrecording_id = "${contentId}"\n\n[[annotation]]\nid = "a-write"\nstart = "${start.replace("\u00a0", " ")}"\nlabel = "A write"\n`,
  });
});

test("the view says where its cursors are, in ticks and as times, and which annotation's label was clicked", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  const next = (type: string) =>
    view.evaluate((v, type) => {
      (v as unknown as { e2eNext: Promise<unknown> }).e2eNext = new Promise((resolve) => v.addEventListener(type, (e) => resolve((e as CustomEvent).detail), { once: true }));
    }, type);
  const detail = () => view.evaluate((v) => (v as unknown as { e2eNext: Promise<unknown> }).e2eNext);

  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(376719436, 377140560));
  await next("tickwave-cursor");
  await view.locator(".plot").focus();
  await page.keyboard.press("Enter");
  // The middle of the window: 376,929,998 ticks of 1 ns.
  expect(await detail()).toEqual({ a: 376929998, b: null, aTime: "376.929998 ms", bTime: null });
  await next("tickwave-cursor");
  await page.keyboard.press("Escape");
  expect(await detail()).toEqual({ a: null, b: null, aTime: null, bTime: null });

  // A label in the lane at the plot's top: where the pointer turns to a hand.
  const [x, y] = await laneLabel(page, view);
  await next("tickwave-annotation");
  await page.mouse.click(x, y);
  const named = (await detail()) as { id: string };
  // Its card opens, as the page leaves the event alone.
  await expect(details(view)).toContainText(named.id);
});

test("a note changed before the page has read the sidecar goes in once it has", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  // The page's own read of the sidecar, held: the view has its annotations already.
  let asked!: () => void;
  const reading = new Promise<void>((r) => (asked = r));
  let release!: () => void;
  const held = new Promise<void>((r) => (release = r));
  await page.route("**/fixtures/identify-swd.annotations.toml", async (route) => {
    asked();
    await held;
    await route.continue();
  });
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("attach"));
  const [x, y] = await laneLabel(page, view);
  await page.mouse.click(x, y);
  await details(view).getByRole("button", { name: "Change the note" }).click();
  await label(view).fill("While it reads");
  await press(view, "add").click();
  await reading;
  await expect(press(view, "add")).toHaveAttribute("aria-disabled", "true");
  release();
  await expect(form(view)).toBeHidden();
  await expect(details(view).locator(".heading")).toHaveText("While it reads");
  const file = (await handed(view))!.split("\n");
  const was = SIDECAR.split("\n");
  // One line of the file is another, and no other.
  expect(file.filter((l, i) => l !== was[i])).toEqual(['label = "While it reads"']);
  expect(file).toHaveLength(was.length);
});

test("a sidecar's text handed in before the view has loaded is the one it shows", async ({ page }) => {
  await page.goto(`${SITE}open.html`);
  const count = await page.evaluate(async (id) => {
    const view = document.createElement("tickwave-view") as HTMLElement & { annotationsText: string | null; editor: boolean };
    view.editor = true;
    view.annotationsText = `format = "tickwave-annotations/1"\nrecording_id = "${id}"\n\n[[annotation]]\nid = "one"\nstart = "1 ms"\nkind = "mark"\n`;
    view.setAttribute("src", "fixtures/identify-swd.tickwave");
    view.setAttribute("annotations", "fixtures/identify-swd.annotations.toml");
    view.setAttribute("open", "");
    document.body.append(view);
    await new Promise((resolve) => view.addEventListener("tickwave-ready", resolve, { once: true }));
    return view.shadowRoot!.querySelector(".foot [data-key=notes] b")!.textContent;
  }, "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697");
  // The text's one annotation, not the file's own.
  expect(count).toBe("1");
});

test("served by tickwave open, the sidecar is saved in place, over the version read and no other", async ({ page }) => {
  const puts: { headers: Record<string, string>; body: string }[] = [];
  await page.route("**/fixtures/identify-swd.annotations.toml", async (route) => {
    const r = route.request();
    if (r.method() === "GET") return route.fulfill({ body: SIDECAR, headers: { ETag: '"read"', "Content-Type": "application/toml" } });
    puts.push({ headers: r.headers(), body: r.postData() ?? "" });
    return puts.length === 1 ? route.fulfill({ status: 200, headers: { ETag: '"first"' } }) : route.fulfill({ status: 412, body: "the file changed on disk" });
  });
  await page.goto(`${IDENTIFY}&local&save=fixtures/identify-swd.annotations.toml`);
  const view = await viewReady(page);
  const save = page.locator("#save");
  await editNote(page, view, "attach");
  await label(view).fill("Attaching");
  await put(view);
  await expect(save).toHaveAttribute("title", "Save the notes, the decoders, the persistence views and how it opens to identify-swd.annotations.toml, beside the recording");
  await save.click();
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  // The form brought the note into sight, so it opens there.
  await expect(page.locator("#edit-state")).toHaveAttribute("title", "Saved identify-swd.annotations.toml. It opens on the window shown.");
  await expect(save).toBeHidden();
  expect(puts[0].headers["content-type"]).toBe("application/toml");
  expect(puts[0].headers["if-match"]).toBe('"read"');
  expect(puts[0].body).toBe(await handed(view));
  expect(puts[0].body).toContain('label = "Attaching"\n');

  await editNote(page, view, "attach");
  await label(view).fill("Attaching again");
  await put(view);
  await save.click();
  await expect(page.locator("#problem")).toContainText("identify-swd.annotations.toml changed on disk since this page read it, so it wasn't saved over.");
  expect(puts[1].headers["if-match"]).toBe('"first"');
  await expect(save).toBeVisible();
});

test("served by tickwave open, a second press of Save goes over what the first wrote, and a Save that works takes back what one before it said", async ({ page }) => {
  let [version, busy] = [0, true];
  const etag = () => `"v${version}"`;
  await page.route("**/fixtures/identify-swd.annotations.toml", async (route) => {
    const r = route.request();
    if (r.method() === "GET") return route.fulfill({ body: SIDECAR, headers: { ETag: etag(), "Content-Type": "application/toml" } });
    if (busy) return route.fulfill({ status: 500, body: "the disk is full" });
    if (r.headers()["if-match"] !== etag()) return route.fulfill({ status: 412, body: "the file changed on disk" });
    version++;
    return route.fulfill({ status: 200, headers: { ETag: etag() } });
  });
  await page.goto(`${IDENTIFY}&local&save=fixtures/identify-swd.annotations.toml`);
  const view = await viewReady(page);
  await editNote(page, view, "attach");
  await label(view).fill("Attaching");
  await put(view);
  const [save, problem] = [page.locator("#save"), page.locator("#problem")];
  await save.click();
  await expect(problem).toContainText("the disk is full");
  busy = false;
  await save.evaluate((b: HTMLButtonElement) => (b.click(), b.click(), b.click()));
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  await expect.poll(() => version).toBe(3);
  await expect(save).toBeHidden();
  await expect(problem).toBeHidden();
});

test("served by tickwave open, a file sent has what isn't saved, which stays to save beside the recording", async ({ page }) => {
  await page.goto(`${IDENTIFY}&local&save=fixtures/identify-swd.annotations.toml`);
  const view = await viewReady(page);
  await editNote(page, view, "attach");
  await label(view).fill("Attaching");
  await put(view);
  await expect(page.locator("#save")).toBeVisible();
  const [d] = await Promise.all([page.waitForEvent("download"), sendFile(page)]);
  const sent = join(test.info().outputDir, "sent.tickwave");
  await d.saveAs(sent);
  expect(execFileSync(process.execPath, ["scripts/bundled.ts", sent, "identify-swd.annotations.toml"], { encoding: "utf8" })).toContain('label = "Attaching"\n');
  await expect(page.locator("#save")).toBeVisible();
});

// decoding.bundle.tickwave bundles identify-swd's sidecar, which includes its decoder's
// annotations (identify-swd.swd.jsonl, in the bundle and its parts), with an SWD table and an
// alias, first-read, added.
const BUNDLED = "fixtures/decoding.bundle.tickwave";

test("a recording's bundled sidecar reads as text, and that text, handed in with no address, reads its includes from the bundle; one the bundle doesn't hold is reported", async ({ page }) => {
  await page.goto(`${SITE}open.html?src=../../${BUNDLED}`);
  const view = await viewReady(page);
  const read = await page.evaluate(async (src) => {
    // A path the page resolves, not one the compiler can.
    const at = "/dist/tickwave.js";
    const tw = (await import(at)) as unknown as {
      bundledSidecar(src: string): Promise<{ name: string; text: string } | null>;
      readSidecar(src: string, text: string, annotations: string | null): Promise<{ annotations: { id: string }[]; pending: { alias: { id: string } }[] }>;
    };
    const none = await tw.bundledSidecar("../../fixtures/identify-swd.tickwave");
    const b = (await tw.bundledSidecar(src))!;
    const whole = await tw.readSidecar(src, b.text, null);
    const missing = await tw.readSidecar(src, b.text.replace('include = ["identify-swd.swd.jsonl"]', 'include = ["nope.jsonl"]'), null).then(
      () => "read",
      (e: unknown) => (e instanceof Error ? e.message : String(e)),
    );
    return { none, name: b.name, text: b.text, ids: whole.annotations.map((a) => a.id), aliases: whole.pending.map((w) => w.alias.id), missing };
  }, new URL(`/${BUNDLED}`, page.url()).href);
  expect(read.none).toBeNull();
  expect(read.name).toBe("identify-swd.annotations.toml");
  expect(read.text).toContain('include = ["identify-swd.swd.jsonl"]');
  // The hand-written file's own, the included file's lines, and the alias of a decoded item,
  // which waits for the decode.
  expect(read.ids).toContain("attach");
  expect(read.aliases).toEqual(["first-read"]);
  expect(read.ids.filter((id) => id.startsWith("swd/")).length).toBeGreaterThan(600);
  expect(read.missing).toMatch(/nope\.jsonl/);
  // The view handed it the same way says so too.
  const text = read.text.replace('include = ["identify-swd.swd.jsonl"]', 'include = ["nope.jsonl"]');
  await view.evaluate((v, t) => void ((v as unknown as { annotationsText: string }).annotationsText = t), text);
  await expect(view.locator('[part="notice"]')).toContainText("nope.jsonl");
});

for (const width of [390, 1280]) {
  test(`at ${width} px a note's name in the list keeps room for its words, and its times go under it`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(IDENTIFY);
    await viewReady(page);
    await notesBeside(page);
    await expect(page.locator("#notes .move").nth(1)).toBeVisible();
    const cramped = await page.locator("#notes li").evaluateAll((all) =>
      all.filter((li) => {
        const box = (of: string) => li.querySelector(of)?.getBoundingClientRect();
        const [pick, what, when, move] = [box(".pick")!, box(".what")!, box(".when")!, box(".move")];
        const row = li.getBoundingClientRect();
        return what.width < 120 || when.right > pick.right + 0.5 || row.height > pick.height + 1 || (move && move.width < 24);
      }).length,
    );
    expect(cramped).toBe(0);
  });
}
