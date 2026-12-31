// The scissors on a recording that is saved: "Save A to B as a recording…", beside the cursors' flags
// and in the menu of a right click between them, writes A to B as `tickwave trim` does, with the
// notes and the decoders as the view has them.

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test, expect, type Locator, type Page } from "@playwright/test";
import { commandWrites, tickwaveCommand } from "../test/cli.ts";
import { holdCounts } from "./held.ts";
import { fromMenu, menuButton } from "./menus.ts";
import { addNote, editNote, form as noteForm, label, noteButton, press } from "./note.ts";
import { tool } from "./shelf.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const FIXTURES = join(REPO, "web/fixtures");
const SWD = ["identify-swd.tickwave", "identify-swd.annotations.toml", "identify-swd.swd.jsonl"];

type Span = { start: number; end: number };
type View = HTMLElement & { settled(): Promise<void>; selection: Span | null; annotationsText: string | null; recipe: string | null };

const made: string[] = [];
test.afterEach(() => {
  for (const dir of made.splice(0)) rmSync(dir, { recursive: true, force: true });
});

function scratch(): string {
  const dir = mkdtempSync(join(tmpdir(), "tickwave-trim-"));
  made.push(dir);
  return dir;
}

async function shown(page: Page, query: string, stretch: [number, number] | null): Promise<Locator> {
  await page.goto(`/e2e/pages/view.html?open&editor&${query}`);
  return cut(page.locator("#v"), stretch);
}

/** `files` opened on the Open page. */
async function opened(page: Page, files: string[], stretch: [number, number] | null): Promise<Locator> {
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(files.map((f) => (f.startsWith("/") ? f : join(FIXTURES, f))));
  return cut(page.locator("tickwave-view"), stretch);
}

/** The view with A and B on the ends of `stretch`. */
async function cut(view: Locator, stretch: [number, number] | null): Promise<Locator> {
  await view.evaluate(async (v, s) => {
    await (v as View).settled();
    (v as View).selection = s && { start: s[0], end: s[1] };
    return (v as View).settled();
  }, stretch);
  return view;
}

const form = (view: Locator) => view.locator('[part="trim-dialog"]');
const button = (view: Locator, name: string) => form(view).getByRole("button", { name, exact: true });
const says = (view: Locator) => form(view).locator(".status .line");
const marks = (view: Locator) => view.evaluate((v) => (v as View).selection);

async function openForm(view: Locator): Promise<Locator> {
  await tool(view, "trim").click();
  await expect(form(view)).toBeVisible();
  return form(view);
}

/** Presses Save: the file saved. */
async function saved(view: Locator): Promise<{ name: string; path: string; bytes: Buffer }> {
  const [d] = await Promise.all([view.page().waitForEvent("download"), button(view, "Save").click()]);
  const path = (await d.path())!;
  return { name: d.suggestedFilename(), path, bytes: readFileSync(path) };
}

/** What `tickwave trim` writes of `recording` into a file called `name`. */
const trims = (recording: string, [from, to]: [number, number], name: string, ...args: string[]) =>
  commandWrites(name, "trim", recording.startsWith("/") ? recording : join(FIXTURES, recording), "--window", `${from}..${to}`, ...args);

/** The files that the recording at `path` bundles, as JSON, or the text of `name` among them. */
const bundled = (path: string, name?: string) => execFileSync(process.execPath, ["scripts/bundled.ts", path, ...(name ? [name] : [])], { cwd: join(REPO, "web"), encoding: "utf8" });

const contentId = (recording: string) => /blake3:\w+/.exec(execFileSync(...tickwaveCommand("info", join(FIXTURES, recording)), { cwd: REPO, encoding: "utf8" }))![0];

/** The sidecar whose hand-written file is `text`, written beside the files that it includes. */
function withIncludes(text: string): string {
  const dir = scratch();
  writeFileSync(join(dir, SWD[1]), text);
  writeFileSync(join(dir, SWD[2]), readFileSync(join(FIXTURES, SWD[2])));
  return join(dir, SWD[1]);
}

/** What the form says came along, from what the command says of the same: a line, or none. */
function cameAlong(said: string): string[] {
  const m = / with (\d+) annotations?(?:, (\d+) outside it left out)?/.exec(said);
  if (!m) return [];
  const [kept, outside] = [Number(m[1]), Number(m[2] ?? 0)];
  const came = `${kept || "No"} note${kept > 1 ? "s" : ""} came along`;
  return [outside ? `${came}, ${outside} ${outside > 1 ? "lie" : "lies"} outside` : came];
}

for (const { what, recording, annotations, stretch, along } of [
  { what: "with a sidecar at its address", recording: "identify-swd.tickwave", annotations: SWD[1], stretch: [376_700_000, 377_200_000], along: "14 notes came along, 681 lie outside" },
  { what: "that holds its sidecar", recording: "identify-swd.bundle.tickwave", stretch: [376_700_000, 377_200_000], along: "14 notes came along, 681 lie outside" },
  { what: "that holds a decode record, which the part doesn't", recording: "swd-long.record.tickwave", stretch: [10_000_000, 12_000_000] },
  { what: "with gaps", recording: "middle-gap.tickwave", stretch: [550_000, 750_000] },
  { what: "of samples, between two of them", recording: "energy.tickwave", stretch: [100_001, 200_002], along: "No note came along, 5 lie outside" },
] as { what: string; recording: string; annotations?: string; stretch: [number, number]; along?: string }[]) {
  test(`A to B of a recording ${what} is saved as the command writes it, and what came along said`, async ({ page }) => {
    const view = await shown(page, `download&src=fixtures/${recording}${annotations ? `&annotations=fixtures/${annotations}` : ""}`, stretch);
    const f = await openForm(view);
    const name = recording.replace(".tickwave", "-part.tickwave");
    await expect(f.getByLabel("Name")).toHaveValue(name);
    const got = await saved(view);
    expect(got.name).toBe(name);
    const command = trims(recording, stretch, name, ...(annotations ? ["--sidecar", join(FIXTURES, annotations)] : []));
    expect(got.bytes.equals(command.bytes), "the bytes are the command's").toBe(true);
    expect(cameAlong(command.says)).toEqual(along ? [along] : []);
    await expect(says(view)).toHaveText([/^Saved /, ...(along ? [along] : [])]);
    // The one open stays, with A and B on it.
    await button(view, "Close").click();
    await expect(f).toHaveCount(0);
    expect(await marks(view)).toEqual({ start: stretch[0], end: stretch[1] });
    await expect(view).toHaveAttribute("src", new RegExp(`${recording}$`));
  });
}

test("a merge once saved is cut from this computer as the command does, and a stretch one of its channels isn't known in is refused in the command's words", async ({ page }) => {
  const dir = scratch();
  const merged = join(dir, "merged.tickwave");
  writeFileSync(merged, commandWrites("merged.tickwave", "merge", join(FIXTURES, SWD[0]), join(FIXTURES, "energy.tickwave")).bytes);
  // Of its 12,000,000,000 ticks a second.
  const view = await opened(page, [merged], [12_000_000, 300_000_000]);
  const f = await openForm(view);
  await expect(f).not.toContainText("Reads the whole recording");
  const got = await saved(view);
  expect(got.name).toBe("merged-part.tickwave");
  const command = trims(merged, [12_000_000, 300_000_000], got.name);
  expect(got.bytes.equals(command.bytes)).toBe(true);
  await expect(says(view).nth(1)).toHaveText(cameAlong(command.says)[0]);
  await button(view, "Close").click();

  // The energy ends at 30 ms.
  await cut(view, [1_200_000_000, 2_400_000_000]);
  await openForm(view);
  await button(view, "Save").click();
  await expect(says(view)).toHaveText(["Not done: the recording knows nothing of V in that stretch, so none of it can be kept"]);
  await expect(button(view, "Cancel")).toBeVisible();
  await expect(f.getByLabel("Name")).toBeEnabled();
});

test("a note put into the page's file and not saved goes in, and so does a change to one", async ({ page }) => {
  const view = await opened(page, SWD, [376_700_000, 377_200_000]);
  await addNote(view, "written a moment ago");
  await editNote(page, view, "dpidr-read");
  await label(view).fill("changed a moment ago");
  await press(view, "add").click();
  await expect(noteForm(view)).toBeHidden();
  await cut(view, [376_700_000, 377_200_000]);
  await openForm(view);
  const got = await saved(view);
  const hand = await view.evaluate((v) => (v as View).annotationsText!);
  expect(hand).toContain("written a moment ago");
  const command = trims(SWD[0], [376_700_000, 377_200_000], got.name, "--sidecar", withIncludes(hand));
  expect(got.bytes.equals(command.bytes)).toBe(true);
  await expect(says(view).nth(1)).toHaveText("15 notes came along, 681 lie outside");
  const text = bundled(got.path, "identify-swd-part.annotations.toml");
  for (const says of ["written a moment ago", "changed a moment ago"]) expect(text).toContain(says);
});

test("a change to the notes that a recording holds goes in with the files it holds beside them", async ({ page }) => {
  const view = await opened(page, ["identify-swd.bundle.tickwave"], [376_700_000, 377_200_000]);
  await addNote(view, "written a moment ago");
  await cut(view, [376_700_000, 377_200_000]);
  await openForm(view);
  const got = await saved(view);
  const hand = await view.evaluate((v) => (v as View).annotationsText!);
  const command = trims("identify-swd.bundle.tickwave", [376_700_000, 377_200_000], got.name, "--sidecar", withIncludes(hand));
  expect(got.bytes.equals(command.bytes)).toBe(true);
  await expect(says(view).nth(1)).toHaveText("15 notes came along, 681 lie outside");
});

const SWD_TABLE = `[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
`;

test("a decoder added in the view goes in, where no sidecar came with the recording and where one did", async ({ page }) => {
  for (const [recording, from, to, annotations] of [["swd-long.tickwave", 10_000_000, 12_000_000], [SWD[0], 376_700_000, 377_200_000, SWD[1]]] as const) {
    const view = await shown(page, `download&src=fixtures/${recording}${annotations ? `&annotations=fixtures/${annotations}` : ""}`, [from, to]);
    let letGo = await holdCounts(page, ["bind"]);
    const add = (recipe: string) => view.evaluate((v, r) => void ((v as View).recipe = r), recipe);
    await add(SWD_TABLE);
    const f = await openForm(view);
    // Before there is a decoder's worker to take it.
    const got = await saved(view);
    await letGo();
    await expect.poll(() => view.evaluate((v) => (v as View).recipe)).toContain('id = "wire"');
    // An added decoder stands before the notes and their comments, and is of the format's 1.1.
    const hand = annotations
      ? readFileSync(join(FIXTURES, annotations), "utf8").replace("annotations/1\"", "annotations/1.1\"").replace("# A view steps", `${SWD_TABLE}\n# A view steps`)
      : `format = "tickwave-annotations/1.1"\nrecording = "${recording}"\nrecording_id = "${contentId(recording)}"\n\n${SWD_TABLE}`;
    const command = trims(recording, [from, to], got.name, "--sidecar", withIncludes(hand));
    const c = join(scratch(), "c.tickwave");
    writeFileSync(c, command.bytes);
    for (const n of JSON.parse(bundled(got.path)) as string[]) expect(bundled(got.path, n)).toBe(bundled(c, n));
    expect(got.bytes.equals(command.bytes)).toBe(true);
    // And while the worker takes another.
    letGo = await holdCounts(page, ["setRecipe"]);
    await add(SWD_TABLE.replace("wire", "again"));
    const save = saved(view);
    await expect(f.getByRole("progressbar", { name: "Writing" })).toBeVisible();
    await letGo();
    expect(bundled((await save).path, got.name.replace(".tickwave", ".annotations.toml"))).toContain('id = "again"');
  }
});

test("a file of notes only begun on the Open page doesn't go in, and one with a file missing says what isn't in it", async ({ page }) => {
  let view = await opened(page, ["swd-long.tickwave"], null);
  await cut(view, [10_000_000, 12_000_000]);
  await noteButton(view).click();
  await label(view).fill("Unfinished");
  await openForm(view);
  let got = await saved(view);
  expect(got.bytes.equals(trims("swd-long.tickwave", [10_000_000, 12_000_000], got.name).bytes)).toBe(true);
  await expect(says(view)).toHaveText([/^Saved /]);

  view = await opened(page, SWD.slice(0, 2), [0, 1_000_000]);
  await openForm(view);
  got = await saved(view);
  const dir = scratch();
  writeFileSync(join(dir, SWD[1]), readFileSync(join(FIXTURES, SWD[1])));
  const command = trims(SWD[0], [0, 1_000_000], got.name, "--sidecar", join(dir, SWD[1]));
  expect(got.bytes.equals(command.bytes)).toBe(true);
  await expect(says(view)).toHaveText([/^Saved /, cameAlong(command.says)[0], "Nothing of identify-swd.swd.jsonl is in it: it couldn't be read"]);
});

test("the form offers a name, which another typed takes the place of, and says how long the stretch is", async ({ page }) => {
  const view = await shown(page, "download&src=fixtures/middle-gap.tickwave", [550_000, 750_000]);
  const f = await openForm(view);
  await expect(f).toHaveAccessibleName("Save A to B of middle-gap");
  await expect(f.getByLabel("Length")).toHaveText("200.000 µs");
  const name = f.getByLabel("Name");
  // The offered name's stem is selected, so typing keeps its ending.
  await page.keyboard.type("reset");
  await expect(name).toHaveValue("reset.tickwave");
  let got = await saved(view);
  expect(got.name).toBe("reset.tickwave");
  expect(got.bytes.equals(trims("middle-gap.tickwave", [550_000, 750_000], "reset.tickwave").bytes)).toBe(true);
  for (const [typed, called] of [["second", "second.tickwave"], ["a/b\\c.tickwave", "a_b_c.tickwave"], ["  ", "middle-gap-part.tickwave"]]) {
    await name.fill(typed);
    const [d] = await Promise.all([page.waitForEvent("download"), name.press("Enter")]);
    expect(d.suggestedFilename()).toBe(called);
    await expect(says(view)).toHaveText([new RegExp(`^Saved ${called}, `)]);
  }
});

test("a recording at an address is read whole once Save is pressed, which the form says first, and once", async ({ page, baseURL }) => {
  const tag = `trim-${test.info().project.name}-${Date.now()}`;
  const view = await shown(page, `download&tag=${tag}&firstRead=4096&src=fixtures/swd50-cut.tickwave&window=0+1000`, [100, 900]);
  const { length } = readFileSync(join(FIXTURES, "swd50-cut.tickwave"));
  const whole = async () => ((await (await fetch(`${baseURL}/__log?tag=${tag}`)).json()) as { range: string | null }[]).filter((e) => e.range === `bytes=0-${length - 1}`).length;
  const f = await openForm(view);
  await expect(f.locator(".quiet")).toHaveText(["Reads the whole recording, 73 KiB, first"]);
  expect(await whole()).toBe(0);
  const { bytes } = await saved(view);
  expect(bytes.equals(trims("swd50-cut.tickwave", [100, 900], "swd50-cut-part.tickwave").bytes)).toBe(true);
  await saved(view);
  expect(await whole()).toBe(1);
  await expect.poll(() => page.workers().filter((w) => w.url().includes("convert")).length).toBe(0);
});

for (const [op, bar] of [["read", "Fetching"], ["trim", "Writing"]]) {
  test(`Cancel stops it while it is ${bar.toLowerCase()} and leaves the form as it was, and Escape closes the form too`, async ({ page }) => {
    const view = await shown(page, "download&src=fixtures/identify-swd.tickwave", [376_700_000, 377_200_000]);
    let downloads = 0;
    page.on("download", () => downloads++);
    const letGo = await holdCounts(page, [op]);
    const f = await openForm(view);
    await f.getByLabel("Name").fill("mine.tickwave");
    await button(view, "Save").click();
    await expect(f.getByRole("progressbar", { name: bar })).toBeVisible();
    await expect(f.getByLabel("Name")).toBeDisabled();
    await button(view, "Cancel").click();
    await expect(f.locator("progress")).toBeHidden();
    await expect(f.getByLabel("Name")).toHaveValue("mine.tickwave");
    await expect(says(view)).toHaveCount(0);
    await button(view, "Save").click();
    await expect(f.getByRole("progressbar", { name: bar })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(f).toHaveCount(0);
    expect(await marks(view)).toEqual({ start: 376_700_000, end: 377_200_000 });
    // A worker that was ended answers nothing, and this waits for its answer.
    void letGo().catch(() => {});
    await expect.poll(() => page.workers().filter((w) => w.url().includes("convert")).length).toBe(0);
    // One that isn't stopped is the first to come.
    await openForm(view);
    expect((await saved(view)).name).toBe("identify-swd-part.tickwave");
    expect(downloads).toBe(1);
  });
}

/** What the form has said of how far it is, each once; a bar that can't say is told from one that can. */
async function stepsOf(form: Locator): Promise<() => Promise<string[]>> {
  const steps = await form.evaluateHandle((dialog) => {
    const steps: string[] = [];
    new MutationObserver(() => {
      const bar = dialog.querySelector("progress");
      const step = bar && `${bar.getAttribute("aria-label")}${bar.hasAttribute("value") ? "" : ", for as long as it takes"}`;
      if (step && step !== steps.at(-1)) steps.push(step);
    }).observe(dialog, { subtree: true, childList: true, attributes: true });
    return steps;
  });
  return () => steps.jsonValue();
}

/** Has the pass that puts the notes in count `parts`, and one of them in. */
async function countsNotes(page: Page, parts: number): Promise<void> {
  const counts = `{
    const post = self.postMessage.bind(self);
    self.postMessage = (m, ...rest) => {
      const notes = m.op === "start" && m.pass === "bundle";
      post(notes ? { ...m, total: ${parts} } : m, ...rest);
      if (notes && ${parts} > 0) post({ op: "step", n: 1 });
    };
  }\n`;
  await page.route("**/tickwave-convert-worker.js", async (r) => {
    const script = await r.fetch();
    await r.fulfill({ response: script, body: counts + (await script.text()) });
  });
}

for (const [parts, bar] of [[0, ", for as long as it takes"], [4, ""]] as const) {
  test(`the form says that the notes go in once the stretch is written, ${parts > 0 ? "and how many are" : "where they aren't counted"}`, async ({ page }) => {
    await countsNotes(page, parts);
    const view = await opened(page, SWD, [376_700_000, 377_200_000]);
    const steps = await stepsOf(await openForm(view));
    await saved(view);
    expect(await steps()).toEqual(["Fetching", "Writing", `Putting its notes in${bar}`]);
  });
}

test("a note being written isn't in it, which the form says before, and stays as it was", async ({ page }) => {
  const view = await opened(page, SWD, [376_700_000, 377_200_000]);
  const quiet = form(view).locator(".quiet");
  await openForm(view);
  await expect(quiet).toHaveCount(0);
  await page.keyboard.press("Escape");
  await noteButton(view).click();
  await label(view).fill("half a thought");
  await openForm(view);
  await expect(quiet).toHaveText(["The note you're writing isn't in it: add it first"]);
  const got = await saved(view);
  expect(got.bytes.equals(trims(SWD[0], [376_700_000, 377_200_000], got.name, "--sidecar", join(FIXTURES, SWD[1])).bytes)).toBe(true);
  await button(view, "Close").click();
  await expect(label(view)).toHaveValue("half a thought");
  expect(await marks(view)).toEqual({ start: 376_700_000, end: 377_200_000 });
});

/** Presses the middle of A to B with the right button. */
async function askOfStretch(view: Locator): Promise<Locator> {
  const [a, b] = await Promise.all(["A", "B"].map((c) => view.getByLabel(`Time of cursor ${c}`).boundingBox()));
  const plot = (await view.locator(".plot").boundingBox())!;
  await view.page().mouse.click((a!.x + b!.x + b!.width) / 2, plot.y + plot.height / 2, { button: "right" });
  const menu = view.getByRole("menu", { name: "A to B, " });
  await expect(menu).toBeVisible();
  return menu.getByRole("menuitem", { name: "Save A to B as a recording…" });
}

test("the scissors stand beside A and B where the view offers its file, and the stretch's menu has them or why not", async ({ page }) => {
  const stretch: [number, number] = [300_000, 700_000];
  let view = await shown(page, "download&src=fixtures/middle-gap.tickwave", stretch);
  await expect(tool(view, "trim")).toHaveAttribute("title", "Save A to B as a recording…");
  await (await askOfStretch(view)).click();
  await expect(form(view)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(view.locator(".plot")).toBeFocused();
  // A alone is no stretch.
  await tool(view, "clear").click();
  await view.locator(".plot").click();
  await expect(tool(view, "clear")).toBeVisible();
  await expect(tool(view, "trim")).toHaveCount(0);

  view = await shown(page, "src=fixtures/middle-gap.tickwave", stretch);
  await expect(tool(view, "clear")).toBeVisible();
  await expect(tool(view, "trim")).toHaveCount(0);
  await expect(await askOfStretch(view)).toHaveCount(0);

  // A page's own loader reads this one.
  await page.goto("/e2e/pages/memory.html?editor");
  view = await cut(page.locator("#v"), [100_000_000, 400_000_000]);
  await view.evaluate((v) => v.setAttribute("download", ""));
  const refused = await askOfStretch(view);
  await expect(refused).toHaveAttribute("aria-disabled", "true");
  await expect(refused).toContainText("this page gives no file of it");
  await expect(tool(view, "trim")).toHaveCount(0);
});

test("Tab goes through the form in order, and what opened it has the focus again once it closes", async ({ page }) => {
  let view = await shown(page, "download&src=fixtures/middle-gap.tickwave", [300_000, 700_000]);
  const f = await openForm(view);
  await expect(f.getByLabel("Name")).toBeFocused();
  for (const next of ["Cancel", "Save"]) {
    await page.keyboard.press("Tab");
    await expect(button(view, next)).toBeFocused();
  }
  await Promise.all([page.waitForEvent("download"), page.keyboard.press("Enter")]);
  await expect(button(view, "Save")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(tool(view, "trim")).toBeFocused();
  // Safari's press doesn't focus what it presses.
  await tool(view, "trim").evaluate((b: HTMLElement) => (b.blur(), b.click()));
  await page.keyboard.press("Escape");
  await expect(view.locator(".plot")).toBeFocused();

  // On a phone the tools are the flags' ⋯, and the whole form is in reach.
  await page.setViewportSize({ width: 320, height: 568 });
  view = await shown(page, "download&src=fixtures/swd50-cut.tickwave&firstRead=4096", [300, 700]);
  await fromMenu(view, "cursor-tools", "Save A to B as a recording…");
  await saved(view);
  expect(
    await form(view).evaluate((d) => {
      const boxes = [d, ...d.querySelectorAll("input, output, button, .quiet, .line")].map((e) => e.getBoundingClientRect());
      return boxes.every((b) => b.left >= 0 && b.right <= innerWidth && b.top >= 0 && b.bottom <= innerHeight) && d.scrollWidth <= d.clientWidth;
    }),
  ).toBe(true);
  await page.keyboard.press("Escape");
  await expect(menuButton(view, "cursor-tools")).toBeFocused();
});
