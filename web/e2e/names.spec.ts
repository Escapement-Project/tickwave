// Names that hold what an address or a list would read as syntax: a sidecar's and an included
// file's, with `#`, `?`, `%` and `:` in them, and a channel's, with spaces. The files with such names
// are answered here, as not every system can hold them.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fromPageMenu } from "./menus.ts";
import { noted, openList, rows } from "./shelf.ts";

const VIEW = "/e2e/pages/view.html?open";
const ID = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";

const hand = (include: string) => `format = "tickwave-annotations/1"\nrecording_id = "${ID}"\ninclude = [${include}]\n`;
const generated = (source: string) =>
  `{"format": "tickwave-annotations/1", "source": "${source}", "recording_id": "${ID}"}\n{"id": "read", "kind": "read", "start": 377095057, "end": 377105058, "label": "A read"}\n`;

/** Answers for each of `files`, by name, in fixtures/, and lists the names asked for there. */
async function holding(page: Page, files: Record<string, string>): Promise<string[]> {
  const asked: string[] = [];
  const name = (url: URL) => {
    try {
      return decodeURIComponent(url.pathname.split("/").pop()!);
    } catch {
      return "";
    }
  };
  await page.route(
    (url) => url.pathname.startsWith("/fixtures/") && /\.(toml|jsonl)$/.test(url.pathname),
    (route) => {
      const n = name(new URL(route.request().url()));
      asked.push(n);
      return n in files ? route.fulfill({ body: files[n] }) : route.fulfill({ status: 404 });
    },
  );
  return asked;
}

const settled = (view: Locator) => view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());

test("an included file is asked for by its name, whatever is in it, and downloads under it", async ({ page }) => {
  const files = {
    "run#2.annotations.toml": hand(`"run#2.swd.jsonl", "why? 50%.jsonl", "a%20b.jsonl", "c:d.jsonl"`),
    "run#2.swd.jsonl": generated("swd"),
    "why? 50%.jsonl": generated("why"),
    "a%20b.jsonl": generated("escaped"),
    "c:d.jsonl": generated("drive"),
  };
  await holding(page, files);
  await page.goto(`${VIEW}&download&annotations=${encodeURIComponent("fixtures/run%232.annotations.toml")}`);
  const view = page.locator("#v");
  await settled(view);
  await expect(noted(view)).toHaveText("4");
  await expect(view.locator(".notice")).toBeHidden();
  await view.locator(".download.annotations").click();
  const links = view.locator(".files a");
  await expect(links).toHaveText(["identify-swd.tickwave", ...Object.keys(files)]);
  const held = await links.evaluateAll((as) =>
    Promise.all(as.slice(1).map(async (a) => [(a as HTMLAnchorElement).download, await (await fetch((a as HTMLAnchorElement).href)).text()])),
  );
  expect(Object.fromEntries(held)).toEqual(files);
});

test("an included name with a folder in it is refused in the check's words, and never asked for", async ({ page }) => {
  const asked = await holding(page, { "rec.annotations.toml": hand(String.raw`'../fixtures/other.jsonl', 'sub\other.jsonl', '..', 'own.jsonl'`), "other.jsonl": generated("other"), "own.jsonl": generated("own") });
  const warned: string[] = [];
  page.on("console", (m) => m.type() === "warning" && warned.push(m.text()));
  await page.goto(`${VIEW}&download&annotations=fixtures/rec.annotations.toml`);
  const view = page.locator("#v");
  await settled(view);
  await expect(view.locator(".notice")).toContainText("../fixtures/other.jsonl: an included file is named on its own, as it sits beside this one");
  for (const name of [String.raw`sub\other.jsonl`, ".."]) expect(warned.join("\n")).toContain(`${name}: an included file is named on its own, as it sits beside this one`);
  await view.locator(".download.annotations").click();
  // The included files join the list together, once they're known.
  const links = view.locator(".files a");
  await expect(links.filter({ hasText: "own.jsonl" })).toBeVisible();
  await expect(links).toHaveText(["identify-swd.tickwave", "rec.annotations.toml", "own.jsonl"]);
  expect(new Set(asked)).toEqual(new Set(["rec.annotations.toml", "own.jsonl"]));
});

test("a recording and a sidecar whose names hold a % open by address and from this computer, and go by their names", async ({ page }) => {
  const recording = readFileSync("fixtures/identify-swd.tickwave");
  // The address holds the % as it stands, which some servers take.
  await page.route(
    (url) => url.pathname.endsWith("/50%.tickwave"),
    (route) => route.fulfill({ body: recording }),
  );
  await page.goto(`${VIEW}&download&src=${encodeURIComponent("fixtures/50%.tickwave")}`);
  const view = page.locator("#v");
  await settled(view);
  await expect(view.locator(".notice")).toBeHidden();
  await expect(view.locator("a.download")).toHaveAttribute("download", "50%.tickwave");

  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles([
    { name: "50%.tickwave", mimeType: "", buffer: recording },
    { name: "50%.annotations.toml", mimeType: "", buffer: Buffer.from(`${hand("")}\n[[annotation]]\nid = "a"\nstart = "377 ms"\n`) },
  ]);
  await settled(page.locator("tickwave-view"));
  await page.locator("#edit").click();
  await expect(page.locator("#notes li")).toHaveCount(1);
  await expect(page.locator("#sidecar-save")).toHaveText("Save 50%.tickwave");
  const [alone] = await Promise.all([page.waitForEvent("download"), fromPageMenu(page, "sidecar", "Download the sidecar")]);
  // Firefox writes the % as _.
  expect(alone.suggestedFilename()).toMatch(/^50[%_]\.annotations\.toml$/);
});

test("channels whose names hold spaces show, in the order a page or a reader puts them", async ({ page }) => {
  // The second named as a browser names a second download: its channels are "gap (1)/A" and "gap (1)/B".
  const recording = readFileSync("fixtures/middle-gap.tickwave");
  const file = (name: string) => ({ name, mimeType: "", buffer: recording });
  await page.goto("/dist/site/open.html");
  await page.locator("#files").setInputFiles(file("gap.tickwave"));
  await expect(page.locator("#adding")).toBeVisible();
  await page.locator("#add-files").setInputFiles(file("gap (1).tickwave"));
  await expect(page.locator("#channels tr.input")).toHaveCount(2);
  const view = page.locator("tickwave-view");
  const rows = () => view.locator('[part="row-handle"]').evaluateAll((hs) => hs.map((h) => h.getAttribute("aria-label")!.replace("Height of ", "")));
  await expect.poll(rows).toEqual(["A", "B", "gap (1)/A", "gap (1)/B"]);
  await view.locator('.grip[aria-label^="Move gap (1)/A,"]').focus();
  await page.keyboard.press("ArrowDown");
  await expect.poll(rows).toEqual(["A", "B", "gap (1)/B", "gap (1)/A"]);
  await view.evaluate((v) => v.setAttribute("channels", '["gap (1)/B", "A"]'));
  await expect.poll(rows).toEqual(["gap (1)/B", "A"]);
  await expect(view.locator(".notice")).toBeHidden();
});

test("a window that doesn't read, or starts past the end, is said until another takes its place, and the view stays as it was", async ({ page }) => {
  await page.goto(`${VIEW}&window=${encodeURIComponent(".377s .378s")}`);
  const view = page.locator("#v");
  await settled(view);
  const notice = view.locator(".notice");
  const shown = () => view.evaluate((v) => (v as unknown as { window: { start: number; end: number } }).window);
  await expect(notice).toHaveText(`window=".377s .378s" isn't read: it takes two times, such as "317.8 ms 318.0 ms", or an annotation's id`);
  expect(await shown()).toEqual({ start: 0, end: 523_583_100 });
  const set = (w: string) => view.evaluate((v, w) => v.setAttribute("window", w), w);
  await set("377ms 378ms");
  await expect(notice).toBeHidden();
  expect(await shown()).toEqual({ start: 377_000_000, end: 378_000_000 });
  await set("5 constructor 6 constructor");
  await expect(notice).toContainText('window="5 constructor 6 constructor" isn\'t read');
  expect(await shown()).toEqual({ start: 377_000_000, end: 378_000_000 });
  // 523,583,100 ticks of 1 ns: a window there slides back to end where the recording does.
  await set("600ms 601ms");
  await expect(notice).toHaveText(/^window="600ms 601ms" starts past the recording's end, 523\.583100\sms$/);
  expect(await shown()).toEqual({ start: 522_583_100, end: 523_583_100 });
  await set("523ms 600ms");
  await expect(notice).toBeHidden();
  // The Open page's own, beside the annotation it opens at.
  await page.goto(`/dist/site/open.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=attach&window=${encodeURIComponent(".377s .378s")}`);
  await expect(page.locator("#problem")).toContainText('window=".377s .378s" isn\'t read');
  await openList(page.locator("tickwave-view"), "notes");
  await expect(rows(page.locator("tickwave-view")).and(page.locator("[aria-selected=true]"))).toContainText(/^.*Attaching/);
});

test("a pad that doesn't read is said, and the inset takes the room it takes without one", async ({ page }) => {
  await page.goto("/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotations=fixtures/identify-swd.annotations.toml&annotation=dpidr-read&pad=lots");
  const inset = page.locator("tickwave-inset").first();
  await expect(inset.locator(".notice")).toHaveText('pad="lots" isn\'t read: it takes a share of the span, such as "10%", or a time, such as "50 ns"');
  const shown = () => inset.evaluate((i) => (i as unknown as { window: { start: number; end: number } | null }).window);
  await expect.poll(shown).not.toBeNull();
  const unread = await shown();
  await inset.evaluate((i) => i.removeAttribute("pad"));
  await expect(inset.locator(".notice")).toBeHidden();
  expect(await shown()).toEqual(unread);
});
