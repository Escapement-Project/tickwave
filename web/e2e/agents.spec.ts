// Agents' notes on the Open page: the bin on one takes its line out of the recording saved, and Save
// and Send leave them all out where the reader says so. `tickwave annotations add` writes such notes,
// `annotations remove` takes one out, and `bundle` leaves them out unless told otherwise.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sendFile, sending } from "./corner.ts";
import { fromPageMenu, menuButton } from "./menus.ts";
import { addNote, noteButton } from "./note.ts";
import { details, tool } from "./shelf.ts";

const PAGE = "/dist/site/open.html";
const RECORDING = "fixtures/identify-swd.tickwave";
const ID = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
const HAND = "identify-swd.annotations.toml";
const TOO = "Save agents' notes too";

const head = (source: string) => `{"format":"tickwave-annotations/1","source":"${source}","recording_id":"${ID}"}\n`;
const line = (id: string, at: number, label: string) => `{"id":"${id}","start":${at},"end":${at + 200},"label":"${label}"}\n`;
/** A sidecar of a person's note, one about an agent's, two agents' and a decoder's. */
const FILES = {
  [HAND]: `format = "tickwave-annotations/1"
recording = "identify-swd.tickwave"
recording_id = "${ID}"
include = ["r.agent.jsonl", "r.agent-uart.jsonl", "r.swd.jsonl"]

[[annotation]]
id = "mine"
start = 376700000
label = "Mine"
`,
  "r.agent.jsonl": head("agent") + line("look/1", 376_800_000, "Odd edge") + line("look/2", 376_900_000, "Late answer"),
  "r.agent-uart.jsonl": head("agent-uart") + line("spike", 377_000_000, "Spike"),
  "r.swd.jsonl": head("swd") + line("look/1", 377_100_000, "WAIT"),
};
const ALL = ["mine: Mine", "agent/look/1: Odd edge", "agent/look/2: Late answer", "agent-uart/spike: Spike", "swd/look/1: WAIT"];
const ABOUT = `
[[annotation]]
id = "about"
ref = "agent/look/2"
text = "Checked"
`;

// A worker can come back to this file for more of its tests, each time with both hooks run.
let dir = "";
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "agents-"));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

type View = HTMLElement & { settled(): Promise<void>; show(id: string): Promise<void>; selection: { start: number; end: number } | null };
const viewOf = (page: Page) => page.locator("#stage tickwave-view");
const show = (view: Locator, id: string) => view.evaluate(async (v, id) => ((await (v as View).show(id)), (v as View).settled()), id);
const bin = (view: Locator) => details(view).getByRole("button", { name: "Remove the note" });
const pencil = (view: Locator) => details(view).getByRole("button", { name: "Change the note" });
const own = (view: Locator) => details(view).locator('[data-key="note"]');
const many = (view: Locator) => view.locator('.foot [data-key="notes"] b').first();

const files = (more = "") => [
  { name: "identify-swd.tickwave", mimeType: "", buffer: readFileSync(RECORDING) },
  ...Object.entries(FILES).map(([name, text]) => ({ name, mimeType: "", buffer: Buffer.from(name === HAND ? text + more : text) })),
];

async function open(page: Page, chosen: Parameters<Locator["setInputFiles"]>[0]): Promise<Locator> {
  await page.goto(PAGE);
  await page.locator("#files").setInputFiles(chosen);
  const view = viewOf(page);
  await view.evaluate((v) => (v as View).settled());
  return view;
}

async function takeOut(view: Locator, id: string): Promise<void> {
  await show(view, id);
  await bin(view).click();
  await details(view).getByRole("button", { name: "Remove it" }).click();
}

/** What `act` downloads, kept as `name`. */
async function saved(page: Page, name: string, act: () => Promise<unknown>): Promise<string> {
  const [d] = await Promise.all([page.waitForEvent("download"), act()]);
  const path = join(dir, name);
  await d.saveAs(path);
  return path;
}

const bundled = (path: string, ...what: string[]) => execFileSync(process.execPath, ["scripts/bundled.ts", path, ...what], { encoding: "utf8" });
/** The notes in the recording at `path`, each as `<id>: <label>`. */
const notesIn = (path: string) => JSON.parse(bundled(path, "--notes")) as string[];

test("the bin on an agent's note takes its line out of the recording saved, and every other note stays; Discard brings back what isn't saved", async ({ page }) => {
  const view = await open(page, files());
  await expect(many(view)).toHaveText("5");
  await show(view, "swd/look/1");
  await expect(bin(view)).toBeHidden();
  await expect(own(view)).toHaveAttribute("title", /its program writes this one again each time it runs$/);
  await show(view, "agent/look/1");
  await expect(pencil(view)).toBeHidden();
  await expect(own(view)).toHaveAttribute("title", "Write one of your own about it");

  await takeOut(view, "agent/look/1");
  await expect(many(view)).toHaveText("4");
  await expect(details(view)).not.toContainText("Odd edge");
  const save = page.locator("#save");
  const path = await saved(page, "less.tickwave", () => save.click());
  expect(notesIn(path)).toEqual(ALL.filter((n) => n !== "agent/look/1: Odd edge"));
  expect(bundled(path, HAND)).toContain('include = ["r.agent.jsonl", "r.agent-uart.jsonl", "r.swd.jsonl"]');
  await expect(save).toBeHidden();

  await takeOut(view, "agent-uart/spike");
  await expect(many(view)).toHaveText("3");
  await page.keyboard.press("Control+z");
  await expect(many(view)).toHaveText("4");
  await expect(save).toBeHidden();
  await page.keyboard.press("Control+Shift+Z");
  await expect(many(view)).toHaveText("3");
  page.once("dialog", (d) => void d.accept());
  await fromPageMenu(page, "stage", "Discard the changes");
  // What was saved stays out.
  await expect(many(view)).toHaveText("4");
  await expect(save).toBeHidden();
  await show(view, "agent-uart/spike");
  await expect(details(view)).toContainText("Spike");

  // The recording saved opens on the note's stretch, with the notes elsewhere not read yet.
  const again = await open(page, path);
  await expect(many(again)).toHaveText("1+");
  await sending(page);
  await page.locator("#agents-too").uncheck();
  await expect(page.locator("#file-says")).toHaveText("Its notes go along, without agents'");
  expect(notesIn(await saved(page, "people.tickwave", () => sendFile(page)))).toEqual(["mine: Mine", "swd/look/1: WAIT"]);
  await sending(page);
  await page.locator("#agents-too").check();
  await page.keyboard.press("Escape");
  await takeOut(again, "agent/look/2");
  expect(notesIn(await saved(page, "none.tickwave", () => save.click()))).toEqual(["mine: Mine", "agent-uart/spike: Spike", "swd/look/1: WAIT"]);
});

test("an agent's note that one of yours is about stays, and the view says which", async ({ page }) => {
  const view = await open(page, files(ABOUT));
  await takeOut(view, "agent/look/2");
  await expect(view.locator(".notice")).toHaveText("Your note about is about this one. Remove yours first.");
  await expect(page.locator("#save")).toBeHidden();
  await takeOut(view, "about");
  await takeOut(view, "agent/look/2");
  await expect(many(view)).toHaveText("4");
});

test("agents' notes go along in Send's file and in Save's, unless the reader says otherwise in either, and stay on the page", async ({ page }) => {
  const view = await open(page, files());
  const sheet = await sending(page);
  const tick = sheet.getByRole("checkbox", { name: "Agents' notes too" });
  await expect(page.locator("#file-says")).toHaveText("Its 5 notes go along");
  await expect(tick).toBeChecked();
  await tick.uncheck();
  await expect(page.locator("#file-says")).toHaveText("2 of its 5 notes go along");
  expect(notesIn(await saved(page, "sent.tickwave", () => sendFile(page)))).toEqual(["mine: Mine", "swd/look/1: WAIT"]);
  await expect(many(view)).toHaveText("5");

  // Save's menu has the same tick, which turns with the menu still there.
  await addNote(view, "Another");
  await menuButton(page.locator("body"), "stage").click();
  const item = page.getByRole("menuitemcheckbox", { name: TOO });
  await expect(item).toHaveAttribute("aria-checked", "false");
  // On the box itself, which mustn't turn twice.
  const box = (await item.locator("input").boundingBox())!;
  expect([box.width, box.height]).toEqual([14, 14]);
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(item).toHaveAttribute("aria-checked", "true");
  await expect(item.locator("input")).toBeChecked();
  await page.keyboard.press("Enter");
  await expect(item).toHaveAttribute("aria-checked", "false");
  await page.keyboard.press("Escape");
  expect(notesIn(await saved(page, "kept.tickwave", () => page.locator("#save").click()))).toEqual(["mine: Mine", expect.stringMatching(/: Another$/), "swd/look/1: WAIT"]);
  await expect(page.locator("#save")).toBeHidden();

  await sending(page);
  await tick.check();
  await expect(page.locator("#file-says")).toHaveText("Its 6 notes go along");
  expect(notesIn(await saved(page, "all.tickwave", () => sendFile(page)))).toEqual([ALL[0], expect.stringMatching(/: Another$/), ...ALL.slice(1)]);
});

test("where a note of yours is about an agent's, neither is written without the other: the page says why, and no file comes", async ({ page }) => {
  await open(page, files(ABOUT));
  let came = 0;
  page.on("download", () => came++);
  const sheet = await sending(page);
  await sheet.getByRole("checkbox", { name: "Agents' notes too" }).uncheck();
  await page.locator("#send-file").click();
  await expect(page.locator("#problem")).toContainText(/identify-swd\.tickwave couldn't be saved with what's on it: without the notes left out, its sidecar doesn't check: .*agent\/look\/2/);
  expect(came).toBe(0);
});

test("a recording with no notes of agents has no tick for them, in Send or in Save's menu", async ({ page }) => {
  const view = await open(page, ["fixtures/energy.tickwave"]);
  await sending(page);
  await expect(page.locator("#file-says")).toHaveText("Its 5 notes go along");
  await expect(page.locator("#agents-go")).toBeHidden();
  await page.keyboard.press("Escape");
  await addNote(view, "Mine");
  await menuButton(page.locator("body"), "stage").click();
  await expect(page.getByRole("menuitem", { name: "Discard the changes" })).toBeVisible();
  await expect(page.getByRole("menuitemcheckbox")).toHaveCount(0);
});

test("a merge the page made takes agents' notes, one taken out goes from it, and a copy without them leaves it whole", async ({ page }) => {
  await open(page, files());
  await page.locator("#add-files").setInputFiles("fixtures/middle-gap.tickwave");
  const save = page.locator("#save");
  await expect(save).toHaveAttribute("title", /^Save .*\.tickwave$/, { timeout: 30_000 });
  await saved(page, "merge.tickwave", () => save.click());
  const view = viewOf(page);
  await expect(save).toBeHidden();
  await expect(many(view)).toHaveText("5");
  await sending(page);
  await page.locator("#agents-too").uncheck();
  const labels = async (name: string, act: () => Promise<unknown>) => notesIn(await saved(page, name, act)).map((n) => n.split(": ")[1]).sort();
  expect(await labels("copy.tickwave", () => sendFile(page))).toEqual(["Mine", "WAIT"]);
  await sending(page);
  await page.locator("#agents-too").check();
  await page.keyboard.press("Escape");
  await takeOut(view, "agent/look/1");
  const left = ["Late answer", "Mine", "Spike", "WAIT"];
  expect(await labels("less-merge.tickwave", () => save.click())).toEqual(left);
  await expect(save).toBeHidden();
  expect(await labels("less-again.tickwave", () => sendFile(page))).toEqual(left);
});

test("a stretch saved from A to B is without an agent's note taken out, in a sidecar beside the recording or in it", async ({ page }) => {
  const whole = join(dir, "whole.tickwave");
  let view = await open(page, files());
  await addNote(view, "Second");
  await page.locator("#save").click();
  await saved(page, "whole.tickwave", () => sendFile(page));
  for (const chosen of [files(), whole]) {
    view = await open(page, chosen as string);
    await takeOut(view, "agent/look/1");
    await expect(details(view)).not.toContainText("Odd edge");
    await view.evaluate((v) => ((v as View).selection = { start: 376_750_000, end: 377_250_000 }));
    await tool(view, "trim").click();
    const part = notesIn(await saved(page, "part.tickwave", () => view.locator('[part="trim-dialog"]').getByRole("button", { name: "Save", exact: true }).click()));
    expect(part).toContain("agent/look/2: Late answer");
    expect(part.join()).not.toContain("Odd edge");
  }
});

test("where Save doesn't write the recording an agent's note has no bin, and Send leaves them out all the same", async ({ page }) => {
  for (const [name, body] of Object.entries(FILES)) await page.route(`**/fixtures/${name}`, (r) => r.fulfill({ body }));
  for (const more of ["", `&local&save=fixtures/${HAND}`]) {
    await page.goto(`${PAGE}?src=${RECORDING}&annotations=fixtures/${HAND}${more}`);
    const view = viewOf(page);
    await expect(noteButton(view)).toBeVisible();
    await show(view, "agent/look/1");
    await expect(details(view)).toContainText("Odd edge");
    await expect(bin(view)).toBeHidden();
    await expect(own(view)).toHaveAttribute("title", "Write one of your own about it");
    await sending(page);
    await page.locator("#agents-too").uncheck();
    expect(notesIn(await saved(page, "by-address.tickwave", () => sendFile(page)))).toEqual(["mine: Mine", "swd/look/1: WAIT"]);
    await expect(page.locator("#save")).toBeHidden();
  }
});

for (const width of [390, 320]) {
  test(`on a phone ${width} wide, Note and the bin on an agent's note stand beside the arrows, none over another`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const view = await open(page, files());
    await show(view, "agent/look/2");
    const boxes = await Promise.all(
      [details(view).locator(".stepper"), own(view), bin(view)].map(async (l) => {
        await expect(l).toBeVisible();
        return (await l.boundingBox())!;
      }),
    );
    const shut = (await details(view).locator("button.shut").boundingBox())!;
    const row = [...boxes, shut];
    for (let i = 1; i < row.length; i++) expect(row[i].x).toBeGreaterThanOrEqual(row[i - 1].x + row[i - 1].width - 0.5);
    expect(shut.x + shut.width).toBeLessThanOrEqual(width);
  });
}

