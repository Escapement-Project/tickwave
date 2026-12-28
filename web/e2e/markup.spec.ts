// The markup the native viewer's Copy for a page gives, each row of testdata/view/markup.json, which
// the viewer writes the same, pasted into a page with the recording and its sidecar beside it: the
// phrase reads as written, and pointing at it opens an inset that draws the note or the item it cites;
// or the view opens over the stretch, with the rows named.

import { readFileSync } from "node:fs";
import { test, expect, type Page } from "@playwright/test";
import type { TickwaveView } from "../src/elements/view.ts";
import { rowNames } from "./rows.ts";

interface Files {
  recording: string;
  sidecar?: string;
}
type Row =
  | { fn: "reference"; args: Files & { cited: string; words: string }; expect: string }
  | { fn: "view"; args: Files & { window: [number, number]; channels: string[] }; expect: string };
const table: { tests: { rows: Row[] }[] } = JSON.parse(readFileSync(new URL("../../testdata/view/markup.json", import.meta.url), "utf8"));
const rows = table.tests.flatMap((t) => t.rows);

/** What stands for a row's files where it makes their names up: a fixture, and a sidecar for it. */
const STAND = "identify-swd.tickwave";
const notes = (id: string) => `format = "tickwave-annotations/1"
recording_id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697"

[[annotation]]
id = ${JSON.stringify(id)}
start = 377094557
end = 377140560
label = "The first read"
`;

/** A page of `body` with the files of `row` beside it. Every path it asks for, as it asks. */
async function pasted(page: Page, body: string, { recording, sidecar }: Files, cited = ""): Promise<string[]> {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const made = sidecar?.includes(" ") ?? false;
  await page.route("**/pasted/**", async (route) => {
    const { pathname, origin } = new URL(route.request().url());
    if (pathname === "/pasted/page.html")
      return route.fulfill({ contentType: "text/html", body: `<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="/dist/tickwave.css"><script type="module" src="/dist/tickwave.js"></script>${body}` });
    const name = decodeURIComponent(pathname.slice("/pasted/".length));
    if (name === sidecar && made) return route.fulfill({ contentType: "text/plain", body: notes(cited) });
    return route.continue({ url: `${origin}/fixtures/${made && name === recording ? STAND : name}` });
  });
  const asked: string[] = [];
  page.on("request", (r) => asked.push(new URL(r.url()).pathname));
  await page.goto("/pasted/page.html");
  return asked;
}
const beside = (name: string) => `/pasted/${encodeURIComponent(name)}`;

for (const row of rows) {
  const { args, expect: markup } = row;
  if (row.fn === "reference") {
    const { cited, words } = row.args;
    test(`the markup for ${cited} of ${args.recording} shows it in a page`, async ({ page }) => {
      const asked = await pasted(page, `<p>Then ${markup}.</p>`, args, cited);
      const ref = page.locator("tickwave-ref");
      await expect(page.locator("p")).toHaveText(`Then ${words}.`);
      await expect(ref).toHaveText(words);
      await ref.hover();
      const inset = ref.locator("tickwave-inset");
      await expect(inset).toBeVisible();
      await inset.evaluate((i) => (i as unknown as { settled(): Promise<void> }).settled());
      await expect(inset.locator("canvas")).toBeVisible();
      // What an inset says where it can't show what it was given.
      await expect(inset.locator(".notice")).toHaveText("");
      await expect(inset.locator("figcaption")).not.toBeEmpty();
      if (args.sidecar) expect(asked).toContain(beside(args.sidecar));
    });
  } else {
    const { window: [start, end], channels } = row.args;
    test(`the markup for ${channels.join(", ")} of ${args.recording} opens there in a page`, async ({ page }) => {
      const asked = await pasted(page, markup, args);
      const view = page.locator("tickwave-view");
      const named = (await view.getAttribute("channels"))!;
      expect(named.startsWith("[") ? JSON.parse(named) : named.split(" ")).toEqual(channels);
      await view.getByRole("button", { name: "Open" }).click();
      await expect(view.locator(".drawing")).toBeVisible();
      await expect.poll(() => view.evaluate((v) => (v as TickwaveView).window)).toEqual({ start, end });
      // The rows it has, by their names; the rest it says it lacks.
      const unknown = channels.filter((c) => /\W/.test(c));
      const known = channels.filter((c) => !unknown.includes(c));
      await expect.poll(async () => (await rowNames(view)).filter((name) => channels.includes(name)).sort()).toEqual([...known].sort());
      await expect(view.locator(".notice").first()).toHaveText(unknown.length > 0 ? /verge/ : "");
      if (args.sidecar) expect(asked).toContain(beside(args.sidecar));
    });
  }
}
