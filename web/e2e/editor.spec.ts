// The Open page's annotation editor, and the view's parts it stands on: the cursor and annotation
// events, and a sidecar handed in as text. Expected files are written out by hand from
// ANNOTATIONS.md's layout, not taken from the editor.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fromPageMenu, menuButton, menuItems, pick as pickFrom, pickerButton, pickerField, pickerOptions } from "./menus.ts";
import { details, entry } from "./shelf.ts";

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
  const box = (await view.locator(".plot canvas").boundingBox())!;
  const y = box.y + 12;
  await page.mouse.move(box.x + box.width * from, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * to, y, { steps: 6 });
  await page.mouse.up();
}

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

async function download(page: Page): Promise<{ name: string; text: string }> {
  const [d] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Download the sidecar" }).click()]);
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
  await expect(page.locator("#edit")).toBeVisible();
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

test("a press held on Edit annotations as the recording arrives is taken: the page holds still under it", async ({ page }) => {
  const arrive = await arriving(page);
  const edit = page.locator("#edit");
  await edit.hover();
  await page.mouse.down();
  await arrive();
  await page.waitForTimeout(SCROLLED);
  await page.mouse.up();
  await expect(edit).toHaveAccessibleName("Stop editing");
});

test("a recording comes into sight in one step as it arrives, so a press after it lands where it was aimed", async ({ page }) => {
  // Low enough that the recording comes in under the window's foot.
  await page.setViewportSize({ width: 390, height: 300 });
  const arrive = await arriving(page);
  const at = await arrive();
  expect(at).toBeGreaterThan(0);
  await page.waitForTimeout(SCROLLED);
  expect(await page.evaluate(() => scrollY)).toBe(at);
});

test("a new annotation covers the span between the cursors, whichever is first", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await page.locator("#edit").click();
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
  await page.getByRole("button", { name: "New annotation" }).click();
  const ms = (t: number) => `${(t / 1e6).toFixed(6)} ms`;
  await expect(page.locator("#note-start")).toHaveValue(ms(b!));
  await expect(page.locator("#note-end")).toHaveValue(ms(a!));
});

test("a new annotation over the selection goes at the end of the sidecar, which keeps every byte it had", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  const edit = page.locator("#edit");
  const where = await at(edit);
  await edit.click();
  await expect(edit).toHaveAccessibleName("Stop editing");
  await expect(page.locator("#editor")).toBeVisible();
  expect(await at(edit)).toEqual(where);
  // The sidecar's own annotations, in its order: the hand-written file's first.
  await expect(page.locator("#notes .pick .what").first()).toHaveText(/^first-wait/);

  await select(page, view, 0.3, 0.6);
  const span = await view.evaluate((v) => (v as unknown as { selection: { start: number; end: number } }).selection);
  await page.getByRole("button", { name: "New annotation" }).click();
  await expect(page.locator("#note-title")).toHaveText("New annotation");
  // The selection's ticks at 1 ns: nanoseconds, written in milliseconds to the nanosecond.
  const ms = (t: number) => `${(t / 1e6).toFixed(6)} ms`;
  await expect(page.locator("#note-start")).toHaveValue(ms(span.start));
  await expect(page.locator("#note-end")).toHaveValue(ms(span.end));
  await page.locator("#note-label").fill("A burst of clocks");
  await expect(page.locator("#note-id")).toHaveValue("a-burst-of-clocks");

  const add = page.locator("#note-apply");
  const addAt = await at(add);
  await add.click();
  await expect(page.locator("#note-title")).toHaveText("a-burst-of-clocks");
  await expect(add).toHaveAccessibleName("Apply");
  expect(await at(add)).toEqual(addAt);
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");

  const table = `\n[[annotation]]\nid = "a-burst-of-clocks"\nstart = "${ms(span.start)}"\nend = "${ms(span.end)}"\nlabel = "A burst of clocks"\n`;
  expect(await handed(view)).toBe(SIDECAR + table);
  const saved = await download(page);
  expect(saved).toEqual({ name: "identify-swd.annotations.toml", text: SIDECAR + table });
  await expect(page.locator("#edit-state")).toHaveText("Downloaded identify-swd.annotations.toml");
  // The next change says so again.
  await page.locator("#note-label").fill("A burst of clocks, then");
  await page.locator("#note-apply").click();
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
});

test("a note the editor takes after the reader has moved on leaves the focus where they went; one taken while they stay in the form focuses its label", async ({ page }) => {
  // Each message to a worker waits while the page holds them, so the editor's change lands only
  // when the test lets it.
  await page.addInitScript(() => {
    const w = window as unknown as { hold: Promise<void> | null; release: () => void };
    w.hold = null;
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, ...args: unknown[]) {
      const held = w.hold;
      const post = () => (send as (...a: unknown[]) => void).apply(this, args);
      if (held) void held.then(post);
      else post();
    } as Worker["postMessage"];
  });
  const hold = () =>
    page.evaluate(() => {
      const w = window as unknown as { hold: Promise<void> | null; release: () => void };
      w.hold = new Promise<void>((r) => (w.release = () => ((w.hold = null), r())));
    });
  const release = () => page.evaluate(() => (window as unknown as { release: () => void }).release());
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  await select(page, view, 0.3, 0.6);
  await page.getByRole("button", { name: "New annotation" }).click();
  await page.locator("#note-label").fill("A burst of clocks");
  const apply = page.locator("#note-apply");
  // Add, then on to the plot before the editor has taken the note.
  await hold();
  await apply.click();
  await view.locator(".plot").focus();
  await release();
  await expect(apply).toHaveAccessibleName("Apply");
  expect(await view.evaluate((v) => document.activeElement === v && v.shadowRoot!.activeElement?.classList.contains("plot"))).toBe(true);
  // Apply, staying in the form: the label takes the focus once the change lands.
  await page.locator("#note-label").fill("A burst of clocks, then");
  await hold();
  await apply.click();
  await expect(page.locator("#note-label")).not.toBeFocused();
  await release();
  await expect(page.locator("#note-label")).toBeFocused();
  expect(await handed(view)).toContain('label = "A burst of clocks, then"');
});

test("changes pressed one straight after another are all made, each to the note it was pressed on", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  await page.locator("#notes .pick").filter({ hasText: /^attach / }).click();
  await page.locator("#note-label").fill("Attaching, in short");
  // first-wait goes past attach, which the form is on, then line-reset.
  await page.evaluate(() => {
    document.getElementById("note-apply")!.click();
    const down = document.querySelector<HTMLElement>('[aria-label="Move down: first-wait"]')!;
    down.click();
    down.click();
  });
  const ids = async () => [...((await handed(view)) ?? "").matchAll(/^id = "(.*)"$/gm)].slice(0, 4).map((m) => m[1]);
  await expect.poll(ids).toEqual(["attach", "line-reset", "first-wait", "jtag-to-swd"]);
  const attach = async () => (await handed(view))!.split("[[annotation]]").find((t) => t.includes('id = "attach"'));
  expect(await attach()).toContain('label = "Attaching, in short"');
  // The form is still on its note.
  await page.locator("#note-label").fill("Attaching");
  await page.locator("#note-apply").click();
  await expect.poll(attach).toContain('label = "Attaching"\n');
  await expect(page.locator("#note-problem")).toBeHidden();
});

test("Add pressed twice adds one annotation, and refuses nothing", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  await select(page, view, 0.3, 0.6);
  await expect(page.locator("#notes li")).not.toHaveCount(0);
  const notes = await page.locator("#notes li").count();
  await page.getByRole("button", { name: "New annotation" }).click();
  await page.locator("#note-label").fill("Pressed twice");
  await page.locator("#note-apply").evaluate((b) => {
    (b as HTMLElement).click();
    (b as HTMLElement).click();
    // Another change after them: once it's made, so are they.
    document.querySelector<HTMLElement>('[aria-label="Move down: first-wait"]')!.click();
  });
  await expect.poll(async () => (await handed(view))!.indexOf('"first-wait"') > (await handed(view))!.indexOf('"attach"')).toBe(true);
  await expect(page.locator("#notes li")).toHaveCount(notes + 1);
  await expect(page.locator("#note-problem")).toBeHidden();
  await expect(page.locator("#note-apply")).toHaveAccessibleName("Apply");
});

test("on a recording with no sidecar, the lane the editor adds takes a click as a row does, placing cursor A, and the state says the new sidecar isn't saved yet until its first save", async ({ page }) => {
  await page.goto(`${SITE}open.html?src=fixtures/identify-swd.tickwave`);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  const state = page.locator("#edit-state");
  await expect(state).toHaveText("New sidecar, not saved yet");
  // The lane under the axis, empty: a click there places cursor A.
  const box = (await view.locator(".plot").boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + 30);
  await expect(entry(view, "marks")).toBeVisible();
  await select(page, view, 0.3, 0.6);
  await page.getByRole("button", { name: "New annotation" }).click();
  await page.locator("#note-label").fill("A burst of clocks");
  await page.locator("#note-apply").click();
  await expect(page.locator("#note-title")).toHaveText("a-burst-of-clocks");
  await expect(state).toHaveText("New sidecar, not saved yet");
  await download(page);
  await expect(state).toHaveText("Downloaded identify-swd.annotations.toml");
  await page.locator("#note-label").fill("Clocks");
  await page.locator("#note-apply").click();
  await expect(state).toHaveText("Changes not saved");
});

test("the paint field offers the roles the sidecar declares, and a paint naming none is refused, the sidecar staying as it was", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  await page.locator("#notes .pick", { hasText: /^attach/ }).click();
  // The SWD generator's file declares probe and target, in that order.
  const offered = page.locator("#note-paints option");
  await expect(offered).toHaveCount(2);
  expect(await offered.evaluateAll((os) => os.map((o) => [(o as HTMLOptionElement).value, (o as HTMLOptionElement).label]))).toEqual([
    ["probe", "probe drives"],
    ["target", "target drives"],
  ]);
  await page.locator("#note-paint").fill("nowhere");
  await page.locator("#note-apply").click();
  const problem = page.locator("#note-problem");
  await expect(problem).toContainText("The sidecar wouldn't check with that change:");
  await expect(problem.locator("li")).toHaveText(['annotation 2: paint "nowhere" names no role the sidecar declares']);
  expect(await handed(view)).toBe(SIDECAR);
  await expect(page.locator("#edit-state")).toHaveText("");
  // A declared one goes in. Firefox lists it under the field, and a press that closes the list
  // reaches nothing else, so the field is left first.
  await page.locator("#note-paint").fill("target");
  await page.keyboard.press("Tab");
  await page.locator("#note-apply").click();
  await expect(problem).toBeHidden();
  await expect.poll(() => handed(view)).toContain('paint = "target"');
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

/** Opens EVERY in the editor. */
async function openEvery(page: Page): Promise<Locator> {
  await page.route("**/fixtures/every.annotations.toml", (route) => route.fulfill({ body: EVERY, contentType: "application/toml" }));
  await page.route("**/fixtures/every.gen.jsonl", (route) => route.fulfill({ body: EVERY_GENERATED, contentType: "application/jsonl" }));
  await page.goto(`${SITE}open.html?src=../../fixtures/unavailable.tickwave&annotations=fixtures/every.annotations.toml`);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  await expect(page.locator("#notes li")).toHaveCount(4);
  return view;
}

test("a change to one field of an annotation leaves every other as the file has it, those the form can't show or offer too", async ({ page }) => {
  const view = await openEvery(page);
  const body = page.locator("body");
  const label = page.locator("#note-label");
  const measured = page.locator("#note-measure option:checked");
  /** What the form shows of each note, once it's back on it after its first change. */
  const shows: Record<string, () => Promise<void>> = {
    alias: async () => {
      // Its channels and its empty text are its own, not the generator's.
      await expect(pickerButton(body, "note-channels").locator(".held > span:not(.widest)")).toHaveText("D ▾");
      await expect(page.locator("#note-text")).toHaveAttribute("placeholder", "");
    },
    "of-e": () => expect(measured).toHaveText("rate of E"),
    own: () => expect(measured).toHaveText("jitter of D"),
  };
  let text = EVERY;
  let on: string | null = null;
  for (const { note, field, value = "", was, is } of EDITS.changes) {
    const first = note !== on;
    if (first) await page.locator("#notes .pick .what", { hasText: new RegExp(`^${note}( |$)`) }).click();
    on = note;
    if (field === "channels") await pickFrom(body, "note-channels", value, value);
    else if (field === "measure") await page.locator("#note-measure").selectOption(value);
    else if (field) await page.locator(`#note-${field}`).fill(value);
    await page.locator("#note-apply").click();
    await expect(label).toBeFocused();
    if (field) {
      expect(text.split(was!).length, `${was} is in the file once`).toBe(2);
      text = text.replace(was!, () => is!);
    }
    await expect.poll(() => handed(view), `${note}'s ${field}`).toBe(text);
    await expect(page.locator("#note-problem")).toBeHidden();
    if (first) await shows[note]();
    // A label it no longer gives is the generator's.
    if (note === "alias" && field === "label" && value === "") await expect(label).toHaveAttribute("placeholder", "A read");
  }
  // The measure the file no longer has isn't offered.
  await expect(page.locator("#note-measure option", { hasText: "jitter" })).toHaveCount(0);
});

test("a generator's annotation is read, not edited, and naming it adds a hand-written one that refers to it", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  const pick = page.locator("#notes .pick", { hasText: "from swd" }).first();
  const id = (await pick.locator(".what").textContent())!.split(" · ")[0];
  await pick.scrollIntoViewIfNeeded();
  const pickAt = await at(pick);
  await pick.click();
  // Choosing it changes the form above the list, not the list's place.
  expect(await at(pick)).toEqual(pickAt);
  await expect(page.locator("#note-title")).toHaveText(id);
  await expect(page.locator("#note-label")).toBeDisabled();
  await expect(page.locator("#note-apply")).toBeDisabled();
  await fromPageMenu(page, "note", "Name it");
  await expect(page.locator("#note-title")).toHaveText(`A name for ${id}`);
  await expect(page.locator("#note-start")).toBeDisabled();
  await page.locator("#note-label").fill("The probe's first request");
  await page.locator("#note-apply").click();
  await expect(page.locator("#note-title")).toHaveText("the-probe-s-first-request");
  expect(await handed(view)).toBe(`${SIDECAR}\n[[annotation]]\nid = "the-probe-s-first-request"\nref = "${id}"\nlabel = "The probe's first request"\n`);
});

test("a recording with no sidecar starts one, and its annotation lane is there before the first annotation", async ({ page }) => {
  await page.goto(`${SITE}open.html?src=fixtures/session50-cut.tickwave`);
  const view = await viewReady(page);
  const plot = view.locator(".plot");
  // The lane goes in over the rows.
  const rows = async () => (await view.locator(".plot > .scale").first().boundingBox())!.y;
  const before = await rows();
  await page.locator("#edit").click();
  await expect(page.locator("#editor")).toBeVisible();
  await expect(page.locator("#notes li")).toHaveCount(0);
  const withLane = await rows();
  expect(withLane).toBeGreaterThan(before);

  // A point at cursor A, which Enter places at the middle of the view.
  await plot.focus();
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "New annotation" }).click();
  const start = await page.locator("#note-start").inputValue();
  expect(start).toMatch(/^\d+(\.\d+)? (s|ms|µs|ns)$/);
  await expect(page.locator("#note-end")).toHaveValue("");
  await page.locator("#note-label").fill("A write");
  await page.locator("#note-apply").click();
  await expect(page.locator("#notes li")).toHaveCount(1);
  // Firefox's box can be off by 2^-15 px from one measure to the next; a lane is whole pixels.
  expect(await rows()).toBeCloseTo(withLane, 2);

  const contentId = await page.locator("#facts dd").last().textContent();
  expect(await download(page)).toEqual({
    name: "session50-cut.annotations.toml",
    text: `format = "tickwave-annotations/1"\nrecording = "session50-cut.tickwave"\nrecording_id = "${contentId}"\n\n[[annotation]]\nid = "a-write"\nstart = "${start}"\nlabel = "A write"\n`,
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
  await page.locator("#edit").click();
  const [x, y] = await laneLabel(page, view);
  await next("tickwave-annotation");
  await page.mouse.click(x, y);
  const { id } = (await detail()) as { id: string };
  // The editor opens on the annotation the view named.
  await expect(page.locator("#note-title")).toHaveText(id);
});

test("a label clicked while the editor reads its sidecar is the one it opens on", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(376719436, 377140560));
  // The editor's own read of the sidecar, held: the view has its annotations already.
  let asked!: () => void;
  const reading = new Promise<void>((r) => (asked = r));
  let release!: () => void;
  const held = new Promise<void>((r) => (release = r));
  await page.route("**/fixtures/identify-swd.annotations.toml", async (route) => {
    asked();
    await held;
    await route.continue();
  });
  await page.locator("#edit").click();
  await reading;
  // A label in the lane at the plot's top, clicked while the read is held.
  const [x, y] = await laneLabel(page, view);
  // Listening before the click: the event comes as it lands.
  await view.evaluate((v) => {
    (v as unknown as { e2eNamed: Promise<string> }).e2eNamed = new Promise((resolve) => v.addEventListener("tickwave-annotation", (e) => resolve((e as CustomEvent<{ id: string }>).detail.id), { once: true }));
  });
  await page.mouse.click(x, y);
  const id = await view.evaluate((v) => (v as unknown as { e2eNamed: Promise<string> }).e2eNamed);
  await expect(page.locator("#note-title")).toHaveText("");
  release();
  await expect(page.locator("#note-title")).toHaveText(id);
});

test("a label clicked on the plot while editing fills the form and leaves the page where it is: the shelf shows its text where the form is out of sight, and else the form takes the focus", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 600 });
  const note = `${SIDECAR.slice(0, SIDECAR.indexOf("[["))}[[annotation]]\nid = "attach"\nstart = "376.719436 ms"\nend = "377.140560 ms"\nlabel = "The attach"\ntext = "Where the probe takes hold of the target."\n`;
  await page.route("**/fixtures/identify-swd.annotations.toml", (route) => route.fulfill({ contentType: "text/plain", body: note }));
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(376719436, 377140560));
  await page.locator("#edit").click();
  const [title, label] = [page.locator("#note-title"), page.locator("#note-label")];
  await expect(title).toHaveText("No annotation chosen");
  for (const [height, seen] of [
    [420, false],
    [2400, true],
  ] as const) {
    // Narrow enough that the form comes under the plot.
    await page.setViewportSize({ width: 800, height });
    await view.evaluate((v) => v.scrollIntoView({ block: "center" }));
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    expect(await label.evaluate((l) => l.getBoundingClientRect().bottom <= innerHeight), `${height}: the form in sight`).toBe(seen);
    const [x, y] = await laneLabel(page, view);
    const before = await page.evaluate(() => scrollY);
    await page.mouse.click(x, y);
    await expect(title).toHaveText("attach");
    expect(await page.evaluate(() => scrollY)).toBe(before);
    if (seen) await expect(label).toBeFocused();
    else await expect(details(view).locator(".prose .text")).toHaveText("Where the probe takes hold of the target.");
  }
});

test("a sidecar's text handed in before the view has loaded is the one it shows", async ({ page }) => {
  await page.goto(`${SITE}open.html`);
  const count = await page.evaluate(async (id) => {
    const view = document.createElement("tickwave-view") as HTMLElement & { annotationsText: string | null };
    view.annotationsText = `format = "tickwave-annotations/1"\nrecording_id = "${id}"\n\n[[annotation]]\nid = "one"\nstart = "1 ms"\nkind = "mark"\n`;
    view.setAttribute("src", "fixtures/identify-swd.tickwave");
    view.setAttribute("annotations", "fixtures/identify-swd.annotations.toml");
    view.setAttribute("open", "");
    document.body.append(view);
    await new Promise((resolve) => view.addEventListener("tickwave-ready", resolve, { once: true }));
    return view.shadowRoot!.querySelector(".steps .count")!.textContent;
  }, "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697");
  // The text's one annotation, not the file's sixteen WAITs.
  expect(count).toBe("– of 1");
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
  await page.locator("#edit").click();
  const save = page.getByRole("button", { name: "Save the sidecar" });
  await expect(page.locator("#sidecar-name")).toHaveText("to identify-swd.annotations.toml, beside the recording");

  await page.locator("#notes .pick", { hasText: /^attach/ }).click();
  await page.locator("#note-label").fill("Attaching");
  await page.locator("#note-apply").click();
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
  await save.click();
  await expect(page.locator("#edit-state")).toHaveText("Saved identify-swd.annotations.toml");
  expect(puts[0].headers["content-type"]).toBe("application/toml");
  expect(puts[0].headers["if-match"]).toBe('"read"');
  expect(puts[0].body).toBe(await handed(view));
  expect(puts[0].body).toContain('label = "Attaching"\n');

  await page.locator("#note-label").fill("Attaching again");
  await page.locator("#note-apply").click();
  await save.click();
  await expect(page.locator("#editor-problem")).toContainText("identify-swd.annotations.toml changed on disk since this page read it, so it wasn't saved over.");
  expect(puts[1].headers["if-match"]).toBe('"first"');
  await expect(page.locator("#edit-state")).toHaveText("Changes not saved");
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

test("a note's channels are one list filtered as typed, its measure one dropdown, and its other actions in its ⋯, each offered where it applies", async ({ page }) => {
  await page.goto(IDENTIFY);
  const view = await viewReady(page);
  await page.locator("#edit").click();
  const body = page.locator("body");
  // A new note over the selection: its own, so it takes a span, but there is nothing to delete or
  // name yet.
  await select(page, view, 0.3, 0.6);
  await page.getByRole("button", { name: "New annotation" }).click();
  await menuButton(body, "note").click();
  await expect(menuItems(body, "note")).toHaveText(["Take the selection", "Name it", "Delete"]);
  expect(await menuItems(body, "note").evaluateAll((es) => es.map((e) => e.getAttribute("aria-disabled")))).toEqual([null, "true", "true"]);
  await page.keyboard.press("Escape");
  await expect(menuButton(body, "note")).toBeFocused();
  // Channels: every one until chosen; typed, the list keeps those that match, the letters marked.
  const channels = pickerButton(body, "note-channels");
  await expect(channels).toHaveAccessibleName("Channels");
  await expect(channels.locator(".held > span:not(.widest)")).toHaveText("Every channel ▾");
  await channels.click();
  await pickerField(body, "note-channels").fill("dio");
  await expect(pickerOptions(body, "note-channels")).toHaveText(["SWDIO"]);
  await expect(pickerOptions(body, "note-channels").locator(".matched")).toHaveText(["D", "I", "O"]);
  await page.keyboard.press("Enter");
  await pickerField(body, "note-channels").fill("");
  await expect(pickerOptions(body, "note-channels")).toHaveText(["SWCLK", "✓SWDIO"]);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  await expect(channels).toBeFocused();
  await expect(channels.locator(".held > span:not(.widest)")).toHaveText("2 channels ▾");
  // As wide whatever it says.
  const width = (await channels.boundingBox())!.width;
  await channels.click();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  await expect(channels.locator(".held > span:not(.widest)")).toHaveText("SWDIO ▾");
  expect((await channels.boundingBox())!.width).toBe(width);
  // The measure: none, or one of each digital channel's.
  await expect(page.locator("#note-measure option")).toHaveText(["none", "rate of SWCLK", "period of SWCLK", "duration of SWCLK", "rate of SWDIO", "period of SWDIO", "duration of SWDIO"]);
  await page.locator("#note-measure").selectOption({ label: "period of SWCLK" });
  await page.locator("#note-label").fill("A period");
  await page.locator("#note-apply").click();
  await expect(page.locator("#note-problem")).toBeHidden();
  await expect.poll(() => handed(view)).toContain('label = "A period"');
  const text = (await handed(view))!;
  const added = text.slice(text.lastIndexOf("[[annotation]]"));
  expect(added).toContain('channels = ["SWDIO"]');
  expect(added).toContain('measure = { channel = "SWCLK", what = "period" }');
  // The file's own now: Delete applies; Name it is for a decoder's.
  await menuButton(body, "note").click();
  expect(await menuItems(body, "note").evaluateAll((es) => es.map((e) => e.getAttribute("aria-disabled")))).toEqual([null, "true", null]);
  await page.keyboard.press("Escape");
});

for (const width of [390, 1280]) {
  test(`at ${width} px a note's name in the list keeps room for its words, and its times go under it`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(IDENTIFY);
    await viewReady(page);
    await page.locator("#edit").click();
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
