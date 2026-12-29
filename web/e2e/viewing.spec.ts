// What the Open page tells `tickwave open` that it shows (site/viewing.ts), as `tickwave viewing`
// asks: each thing it says of a view, a change not saved among them; a page with nothing to say; the
// mark and the line that tell the reader; and that only a page `tickwave open` serves says
// anything, only when it's asked. The server's end is crates/cli/src/open/pages.rs.

import { existsSync } from "node:fs";
import { expect, test, type Locator, type Page, type WebSocketRoute } from "@playwright/test";
import type { Told } from "../../site/viewing.ts";
import { facts } from "./corner.ts";
import { addNote, editNote, label, put } from "./note.ts";
import { rowMiddle, unfold } from "./rows.ts";
import { details, entry as foot } from "./shelf.ts";

const UART = "fixtures/uart.tickwave";
const UART_ID = "blake3:3c5eabd275573da6dcbef563a0bca6b27646466225b3f4127ee1a70193ae4c6c";
const PERSISTENCE = "fixtures/persistence.bundle.tickwave";
const SITE = "/dist/site/";
/** Two notes, and a decoder that reads TX at 115,200 baud, as it was sent. */
const SIDECAR = `format = "tickwave-annotations/1.1"
recording_id = "${UART_ID}"

[[annotation]]
id = "kept"
start = 10

[[annotation]]
id = "changed"
start = 20

[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { baud = 115200 }
`;

test.skip(![UART, PERSISTENCE, "dist/site/open.html"].every(existsSync), "needs target/release/tickwave: scripts/generate.ts writes the fixtures with it, and the site built");

type Shows = Extract<Told, { shows: unknown }>["shows"];

/** The server's end of the page's WebSocket: each address dialled, each message heard, the socket
 * now open, and a question asked. */
class Server {
  readonly dialled: string[] = [];
  readonly heard: string[] = [];
  socket: WebSocketRoute | null = null;
  /** It hangs up on whoever dials. */
  gone = false;
  #asked = 0;

  readonly page: Page;

  constructor(page: Page) {
    this.page = page;
  }

  async listen(): Promise<void> {
    await this.page.routeWebSocket(/.*/, (ws) => {
      this.dialled.push(ws.url());
      if (this.gone) return void ws.close();
      this.socket = ws;
      ws.onMessage((said) => void this.heard.push(String(said)));
    });
  }

  async told(): Promise<Told> {
    const number = `${++this.#asked} `;
    await expect.poll(() => this.socket).not.toBeNull();
    this.socket!.send(number.trim());
    await expect.poll(() => this.heard.some((h) => h.startsWith(number))).toBe(true);
    return JSON.parse(this.heard.find((h) => h.startsWith(number))!.slice(number.length)) as Told;
  }

  async shows(): Promise<Shows> {
    const told = await this.told();
    if ("nothing" in told) throw new Error(told.nothing);
    return told.shows;
  }
}

/** The page as `tickwave open` serves it, over uart.tickwave and `sidecar`, which its saves replace;
 * once the view has drawn and its decoders are bound. */
async function served(page: Page, sidecar = SIDECAR): Promise<{ server: Server; view: Locator }> {
  const server = new Server(page);
  await server.listen();
  let text = sidecar;
  await page.route("**/uart.annotations.toml", async (route) => {
    const r = route.request();
    if (r.method() === "PUT") text = r.postData() ?? "";
    return route.fulfill({ body: r.method() === "PUT" ? "" : text, headers: { ETag: `"${text.length}"`, "Content-Type": "application/toml" } });
  });
  const at = "fixtures/uart.annotations.toml";
  await page.goto(`${SITE}open.html?src=../../${UART}&annotations=../../${at}&save=../../${at}&local`);
  const view = page.locator("tickwave-view");
  await settled(view);
  return { server, view };
}

const settled = async (view: Locator) => {
  await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
};
/** The name of a decoder's track, which opens its dialog. */
const decoder = (view: Locator, name: string) => view.locator(".track-name > button.name").and(view.getByRole("button", { name, exact: true }));

test("says nothing until it's asked, and dials the address its recording is served under", async ({ page }) => {
  const { server } = await served(page);
  await expect.poll(() => server.dialled.length).toBe(1);
  expect(server.dialled[0]).toMatch(/^ws:\/\/127\.0\.0\.1:\d+\/fixtures\/$/);
  await page.locator('tickwave-view [part="plot"]').press("ArrowUp");
  await page.waitForTimeout(300);
  expect(server.heard).toEqual([]);
  await server.told();
  expect(server.heard).toHaveLength(1);
});

test("tells the recording's id, its clock, and the window as the reader moves it", async ({ page }) => {
  const { server, view } = await served(page);
  const whole = await server.shows();
  expect(whole.id).toBe(UART_ID);
  expect([whole.timebase, whole.step]).toEqual([[1_000_000_000, 1], [1, 1]]);
  expect(whole.window).toEqual([0, 2_643_751]);
  await view.evaluate((v) => (v as unknown as { setWindow(a: number, b: number): void }).setWindow(100_000.4, 400_000.6));
  expect((await server.shows()).window).toEqual([100_000, 400_001]);
});

test("tells the cursors placed and what is from A to B, and none before", async ({ page }) => {
  const { server, view } = await served(page);
  const before = await server.shows();
  expect([before.selection, before.cursors, before.item]).toEqual([null, [null, null], null]);
  // Its canvas begins with the time axis.
  const box = (await view.locator(".plot canvas").boundingBox())!;
  const x = (part: number) => box.x + box.width * part;
  await unfold(view, "UART");
  await page.mouse.click(x(0.5), box.y + (await rowMiddle(view, "TX")));
  await expect.poll(async () => (await server.shows()).cursors[0]).not.toBeNull();
  // Backwards along the axis: its start is still the earlier end.
  await page.mouse.move(x(0.8), box.y + 12);
  await page.mouse.down();
  await page.mouse.move(x(0.6), box.y + 12, { steps: 6 });
  await page.mouse.up();
  const after = await server.shows();
  const seen = await view.evaluate((v) => {
    const { cursors, selection } = v as unknown as { cursors: { a: number; b: number | null }; selection: { start: number; end: number } };
    return { cursors: [Math.round(cursors.a), cursors.b], selection: [selection.start, selection.end] };
  });
  expect(after.cursors).toEqual(seen.cursors);
  expect(after.selection).toEqual(seen.selection);
  expect(after.selection![0]).toBeLessThan(after.selection![1]);
});

test("tells the decoded item selected, by its citation and its label", async ({ page }) => {
  const { server, view } = await served(page);
  await view.evaluate((v) => ((v as unknown as { selectedItem: string }).selectedItem = "tx/byte/186806"));
  await expect.poll(async () => (await server.shows()).item).toEqual({ citation: "tx/byte/186806", label: "0x65 'e'", start: 186_806, end: 273_611 });
});

test("tells the channels with a row, from the top", async ({ page }) => {
  const { server, view } = await served(page);
  expect((await server.shows()).channels).toEqual(["TX", "RX"]);
  await view.evaluate((v) => v.setAttribute("channels", "RX TX"));
  await expect.poll(async () => (await server.shows()).channels).toEqual(["RX", "TX"]);
  await view.evaluate((v) => v.setAttribute("channels", "RX"));
  await expect.poll(async () => (await server.shows()).channels).toEqual(["RX"]);
});

test("tells a decoder's unsaved setting from the saved one, and as saved once it is", async ({ page }) => {
  const { server, view } = await served(page);
  const before = await server.shows();
  expect(before.tables.map((t) => [t.id, t.decoder, t.inputs, t.settings])).toEqual([["tx", "uart", { line: "TX" }, { baud: 115_200 }]]);
  expect(before.saved).toEqual(before.tables);
  await decoder(view, "UART").click();
  const form = view.locator(".decoder-dialog");
  await form.getByRole("textbox", { name: "Baud rate", exact: true }).fill("57600");
  await form.getByRole("button", { name: "Shut", exact: true }).click();
  await expect(page.locator("#save")).toBeVisible();
  const changed = await server.shows();
  expect(changed.tables[0].settings).toEqual({ baud: 57_600 });
  expect(changed.saved[0].settings).toEqual({ baud: 115_200 });
  await page.locator("#save").click();
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  const saved = await server.shows();
  expect(saved.saved[0].settings).toEqual({ baud: 57_600 });
  expect(saved.unsaved_notes).toBe(0);
});

test("saves the name a decoder is given, and only that", async ({ page }) => {
  const { server, view } = await served(page);
  const before = await server.shows();
  await decoder(view, "UART").click();
  const name = view.locator(".decoder-dialog").getByRole("textbox", { name: "Name", exact: true });
  await name.fill("Debug console");
  await name.press("Enter");
  await expect(decoder(view, "Debug console")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.locator("#save").click();
  await expect(page.locator("#edit-state")).toHaveText("Saved");
  const saved = await server.shows();
  expect(saved.saved).toEqual([{ ...before.saved[0], label: "Debug console" }]);
  expect(saved.tables).toEqual(saved.saved);
});

test("tells the settings the decoders run with, where the file doesn't have them", async ({ page }) => {
  const { server, view } = await served(page);
  await view.evaluate((v) => {
    const el = v as unknown as { recipe: string };
    el.recipe = el.recipe.replace("115200", "57600");
  });
  await expect.poll(async () => (await server.shows()).tables[0].settings).toEqual({ baud: 57_600 });
  expect((await server.shows()).saved[0].settings).toEqual({ baud: 115_200 });
});

test("tells why a decoder doesn't run", async ({ page }) => {
  const lacking = SIDECAR + '\n[[decode]]\nid = "swo"\ndecoder = "itm"\nversion = 3\ninputs = { line = "RX" }\n';
  const { server } = await served(page, lacking);
  const shows = await server.shows();
  expect(Object.keys(shows.stopped)).toEqual(["swo"]);
  expect(shows.stopped.swo).toContain("no decoder itm of major version 3");
  expect(shows.tables.map((t) => t.id)).toEqual(["tx", "swo"]);
});

test("counts the notes added, changed and removed since the last save", async ({ page }) => {
  const { server, view } = await served(page);
  const counts = async () => {
    const { unsaved_notes, removed_notes } = await server.shows();
    return [unsaved_notes, removed_notes];
  };
  expect(await counts()).toEqual([0, 0]);
  await editNote(page, view, "changed");
  expect(await counts()).toEqual([0, 0]);
  await label(view).fill("Once more");
  await put(view);
  await expect.poll(counts).toEqual([1, 0]);
  // One at cursor A.
  await view.locator('[part="plot"]').press("Enter");
  await addNote(view, "added");
  await expect.poll(counts).toEqual([2, 0]);
  await page.locator("#notes .pick", { hasText: /^kept/ }).click();
  await details(view).getByRole("button", { name: "Remove the note" }).click();
  await details(view).getByRole("button", { name: "Remove it" }).click();
  await expect.poll(counts).toEqual([2, 1]);
  await page.locator("#save").click();
  await expect.poll(counts).toEqual([0, 0]);
});

test("tells the persistence view shown, with its own window, selection and cursors", async ({ page }) => {
  const server = new Server(page);
  await server.listen();
  await page.goto(`${SITE}open.html?src=../../${PERSISTENCE}&local`);
  const view = page.locator("tickwave-view");
  await settled(view);
  expect((await server.shows()).persistence).toBeNull();
  await foot(view, "persistence").click();
  const table = view.getByLabel("Persistence view", { exact: true });
  await table.selectOption("clock");
  await expect.poll(async () => (await server.shows()).persistence?.id).toBe("clock");
  const { persistence } = await server.shows();
  expect(persistence!.label).toBe(await table.locator("option:checked").textContent());
  expect(persistence!.window[0]).toBeLessThan(0);
  expect(persistence!.window[1]).toBeGreaterThan(0);
  expect([persistence!.selection, persistence!.cursors]).toEqual([null, [null, null]]);
  const plot = view.locator(".persistence");
  await view.locator('[part="plot"]').press("Enter");
  const middle = Math.round((persistence!.window[0] + persistence!.window[1]) / 2);
  expect((await server.shows()).persistence!.cursors).toEqual([middle, null]);
  const box = (await plot.boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.6, box.y + box.height - 8);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.8, box.y + box.height - 8, { steps: 6 });
  await page.mouse.up();
  const [start, end] = (await server.shows()).persistence!.selection!;
  expect(start).toBeGreaterThan(middle);
  expect(end).toBeGreaterThan(start);
  // Zoomed in, its window is the part shown.
  await view.locator('[part="plot"]').press("ArrowUp");
  expect((await server.shows()).persistence!.window[0]).toBeGreaterThan(persistence!.window[0]);
  await foot(view, "persistence").click();
  await expect.poll(async () => (await server.shows()).persistence).toBeNull();
});

test("tells when the reader last did something in it", async ({ page }) => {
  const { server, view } = await served(page);
  const from = Date.now();
  await view.locator('[part="plot"]').press("ArrowUp");
  const { used } = await server.shows();
  expect(used).toBeGreaterThanOrEqual(from - 1);
  expect(used).toBeLessThanOrEqual(Date.now() + 1);
  await page.waitForTimeout(50);
  // Asking isn't doing something.
  expect((await server.shows()).used).toBe(used);
});

test("with no recording shown, says that it didn't open", async ({ page }) => {
  const server = new Server(page);
  await server.listen();
  await page.goto(`${SITE}open.html?src=../../fixtures/identify-swd.annotations.toml&local`);
  await expect(page.locator("#refused")).toBeVisible();
  expect(await server.told()).toEqual({ nothing: "Its recording didn't open" });
});

test("tells the reader that a program read it, by a mark that says so when pressed and in the details, and moves nothing", async ({ page }) => {
  const { server } = await served(page);
  const mark = page.locator("#read-mark");
  const line = async () => (await facts(page))["Read by programs"];
  await expect(mark).toBeHidden();
  expect(await line()).toBe("Not since the page opened");
  const places = () => page.locator("#name, #send, tickwave-view, .corner button:visible").evaluateAll((all) => all.map((e) => e.getBoundingClientRect().toJSON() as unknown));
  const before = await places();
  await server.told();
  await expect(mark).toBeVisible();
  await expect(mark).toHaveAccessibleName(/^A program on this computer has read what this page shows\. Last at \d\d:\d\d:\d\d, by tickwave viewing\.$/);
  expect(await places()).toEqual(before);
  expect(await line()).toMatch(/^Last at \d\d:\d\d:\d\d, by tickwave viewing$/);
  // Pressed, it says so on the page, and pressed again puts that away.
  await mark.click();
  await expect(page.locator("#read-said")).toBeVisible();
  await expect(page.locator("#read-said")).toHaveText(/^A program on this computer has read what this page shows\./);
  await mark.click();
  await expect(page.locator("#read-said")).toBeHidden();
});

test("being asked changes nothing in the page", async ({ page }) => {
  const { server, view } = await served(page);
  const stands = () =>
    view.evaluate((v) => {
      const e = v as unknown as Record<string, unknown>;
      const html = (el: Element) => el.outerHTML.replace(/<button id="read-mark".*?<\/button>|<p id="read-said">.*?<\/p>/gs, "");
      return JSON.stringify([e.window, e.cursors, e.selection, e.selectedItem, e.recipe, e.annotationsText, html(document.body), html(v.shadowRoot!.querySelector(".viewer")!)]);
    });
  await server.told();
  await expect(view.getByRole("slider", { name: "Window in the whole capture" })).toHaveAttribute("aria-valuetext", / of /);
  const before = await stands();
  for (let k = 0; k < 3; k++) await server.told();
  expect(await stands()).toBe(before);
});

test("dials again where the server hung up, gives up on one that's gone, and tries once more as the reader comes back", async ({ page }) => {
  await page.clock.install();
  const { server } = await served(page);
  await expect.poll(() => server.dialled.length).toBe(1);
  await server.socket!.close();
  await page.clock.runFor(600);
  await expect.poll(() => server.dialled.length).toBe(2);
  expect((await server.shows()).id).toBe(UART_ID);
  // Gone: each dial is hung up on before it opens.
  server.gone = true;
  await server.socket!.close();
  for (let k = 0; k < 20; k++) await page.clock.runFor(10_000);
  const dialled = server.dialled.length;
  expect(dialled).toBeGreaterThan(4);
  expect(dialled).toBeLessThan(10);
  await page.clock.runFor(600_000);
  expect(server.dialled.length).toBe(dialled);
  server.gone = false;
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await expect.poll(() => server.dialled.length).toBe(dialled + 1);
  expect((await server.shows()).id).toBe(UART_ID);
});

test("a page that tickwave open doesn't serve tells nobody", async ({ page }) => {
  const server = new Server(page);
  await server.listen();
  await page.goto(`${SITE}open.html?src=../../${UART}`);
  await settled(page.locator("tickwave-view"));
  await page.waitForTimeout(300);
  expect(server.dialled).toEqual([]);
  await expect(page.locator("#read-mark")).toBeHidden();
  expect(Object.keys(await facts(page))).not.toContain("Read by programs");
});
