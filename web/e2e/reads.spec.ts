// When the elements' reads go out, against the test server's log: a sidecar beside its recording's
// footer rather than after it, once even where it fails, afresh when a view reads it again, and not
// at all where the page gives it as text. The server holds a recording's range reads
// (`after=N&stall=MS`); the sidecar's URL carries the tag too, so the log lists it beside them.

import { readFileSync } from "node:fs";

import { test, expect, type Page } from "@playwright/test";

interface Entry {
  url: string;
  range: string | null;
  status: number;
}

/** The requests for the recording and its sidecar whose URL holds `tag`: not the page's own. */
const log = async (tag: string) => ((await (await fetch(`http://127.0.0.1:8124/__log?tag=${tag}`)).json()) as Entry[]).filter((e) => !e.url.includes(".html"));

/** The sidecar `fixtures/identify-swd.annotations.toml` with `tag` in its URL, as a page's query. */
const sidecar = (tag: string) => encodeURIComponent(`fixtures/identify-swd.annotations.toml?tag=${tag}`);

/** Once the sidecar's request and the footer's have both come, in either order: whether the
 * footer's read was still held, unanswered. */
async function footerHeldAtSidecar(tag: string): Promise<boolean> {
  const both = async () => {
    const l = await log(tag);
    return l.some((e) => e.url.includes(".toml")) ? l.find((e) => e.range?.startsWith("bytes=-")) : undefined;
  };
  let footer: Entry | undefined;
  await expect.poll(async () => (footer = await both()) !== undefined, { timeout: 10_000, intervals: [10] }).toBe(true);
  return footer!.status === 0;
}

const tagOf = (name: string, info: { project: { name: string }; repeatEachIndex: number }) => `${name}-${info.project.name}-${info.repeatEachIndex}-${Date.now()}`;

/** The `tickwave-error` events whose message holds `text` that the page has seen. */
const errorsSeen = (page: Page, text: string) =>
  page.evaluate((text) => (window as Window & { errorsSeen?: string[] }).errorsSeen!.filter((m) => m.includes(text)).length, text);

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as Window & { errorsSeen?: string[] };
    w.errorsSeen = [];
    addEventListener("tickwave-error", (e) => w.errorsSeen!.push((e as CustomEvent<{ message: string }>).detail.message));
  });
});

test("an open view asks for its sidecar while its recording's footer is still on the way", async ({ page }, info) => {
  const tag = tagOf("sidecar-open", info);
  await page.goto(`/e2e/pages/view.html?open&tag=${tag}&after=0&stall=1500&annotations=${sidecar(tag)}`);
  expect(await footerHeldAtSidecar(tag)).toBe(true);
});

test("a collapsed view asks for its sidecar, for its stored view, while its footer is still on the way", async ({ page }, info) => {
  const tag = tagOf("sidecar-collapsed", info);
  await page.goto(`/e2e/pages/view.html?tag=${tag}&after=0&stall=1500&annotations=${sidecar(tag)}`);
  expect(await footerHeldAtSidecar(tag)).toBe(true);
});

test("an inset asks for its sidecar while its recording's footer is still on the way", async ({ page }, info) => {
  const tag = tagOf("sidecar-inset", info);
  await page.goto(`/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotation=dpidr-read&tag=${tag}&after=0&stall=1500&annotations=${sidecar(tag)}`);
  expect(await footerHeldAtSidecar(tag)).toBe(true);
});

test("a reference scrolled into view asks for its recording's sidecar beside the footer", async ({ page }, info) => {
  const tag = tagOf("sidecar-ref", info);
  // The view and the reference below the fold, the view collapsed: the reference reads ahead.
  await page.goto(`/e2e/pages/view.html?below&tag=${tag}&after=0&stall=1500&annotations=${sidecar(tag)}`);
  // A reference in sight, added after it, to another view of the recording: once its reads are out,
  // any that the one below the fold had made would be too.
  const near = tagOf("sidecar-near", info);
  await page.evaluate(
    ([near, annotations]) => {
      const view = document.createElement("tickwave-view");
      view.id = "w";
      view.setAttribute("src", `../../fixtures/identify-swd.tickwave?tag=${near}`);
      view.setAttribute("annotations", `../../${annotations}`);
      document.getElementById("after")!.append(view);
      const ref = document.createElement("tickwave-ref");
      ref.setAttribute("for", "w");
      ref.setAttribute("annotation", "dpidr-read");
      ref.textContent = "the first read";
      document.body.prepend(ref);
    },
    [near, decodeURIComponent(sidecar(near))],
  );
  await expect.poll(async () => (await log(near)).filter((e) => e.status !== 0).length, { timeout: 10_000 }).toBeGreaterThanOrEqual(2);
  expect(await log(tag)).toEqual([]);
  await page.locator("tickwave-ref[for=v]").scrollIntoViewIfNeeded();
  expect(await footerHeldAtSidecar(tag)).toBe(true);
});

test("a view's sidecar that isn't there is asked for once, and says so once", async ({ page }, info) => {
  const tag = tagOf("sidecar-missing", info);
  const missing = encodeURIComponent(`fixtures/no-such.annotations.toml?tag=${tag}`);
  await page.goto(`/e2e/pages/view.html?open&tag=${tag}&annotations=${missing}`);
  await expect(page.locator('#v [part="notice"]')).toContainText("404", { timeout: 10_000 });
  await page.waitForTimeout(500);
  expect((await log(tag)).filter((e) => e.url.includes(".toml")).length).toBe(1);
  expect(await errorsSeen(page, "404")).toBe(1);
});

test("an inset's sidecar that isn't there is asked for once, and says so once", async ({ page }, info) => {
  const tag = tagOf("sidecar-missing-inset", info);
  const missing = encodeURIComponent(`fixtures/no-such.annotations.toml?tag=${tag}`);
  await page.goto(`/e2e/pages/inset.html?src=fixtures/identify-swd.tickwave&annotation=dpidr-read&tag=${tag}&annotations=${missing}`);
  await expect(page.locator('#i [part="notice"]')).toContainText("404", { timeout: 10_000 });
  await page.waitForTimeout(500);
  expect((await log(tag)).filter((e) => e.url.includes(".toml")).length).toBe(1);
  expect(await errorsSeen(page, "404")).toBe(1);
});

test("a sidecar that failed is read afresh when the view reads it again, and its annotations show", async ({ page }, info) => {
  const tag = tagOf("sidecar-again", info);
  // The sidecar's first request fails; every one after it is served.
  let asked = 0;
  await page.context().route(
    (url) => url.pathname.endsWith("/fixtures/identify-swd.annotations.toml") && url.searchParams.get("tag") === tag,
    (route) => (++asked === 1 ? route.fulfill({ status: 404, body: "" }) : route.continue()),
  );
  await page.goto(`/e2e/pages/view.html?open&tag=${tag}&annotations=${sidecar(tag)}`);
  const view = page.locator("#v");
  await expect(view.locator('[part="notice"]')).toContainText("404", { timeout: 10_000 });
  // The sidecar given as text, then taken back: the view reads its file again, with no early read
  // started for it.
  const text = readFileSync("fixtures/identify-swd.annotations.toml", "utf8");
  await view.evaluate((v, text) => ((v as HTMLElement & { annotationsText: string | null }).annotationsText = text), text);
  await view.evaluate((v) => ((v as HTMLElement & { annotationsText: string | null }).annotationsText = null));
  await expect.poll(() => asked, { timeout: 10_000 }).toBe(2);
  await expect(view.locator('[part="notice"]')).toBeHidden();
  await view.evaluate((v) => (v as HTMLElement & { show(id: string): Promise<void> }).show("dpidr-read"));
  expect(await errorsSeen(page, "no annotation")).toBe(0);
});

test("a view given its sidecar as text asks for none of the file its annotations attribute names", async ({ page }, info) => {
  const tag = tagOf("sidecar-text", info);
  await page.goto("/e2e/pages/view.html");
  const text = readFileSync("fixtures/identify-swd.annotations.toml", "utf8");
  await page.evaluate(
    ([tag, text]) => {
      const v = document.createElement("tickwave-view") as HTMLElement & { annotationsText: string | null; show(id: string): Promise<void> };
      v.id = "t";
      v.setAttribute("src", `../../fixtures/identify-swd.tickwave?tag=${tag}`);
      v.setAttribute("annotations", `../../fixtures/identify-swd.annotations.toml?tag=${tag}`);
      v.annotationsText = text;
      v.setAttribute("open", "");
      document.body.prepend(v);
      return v.show("dpidr-read");
    },
    [tag, text] as const,
  );
  expect(await errorsSeen(page, "no annotation")).toBe(0);
  // The recording's reads came; none of the sidecar's file, a moment later either.
  await page.waitForTimeout(300);
  const requests = await log(tag);
  expect(requests.some((e) => e.range !== null)).toBe(true);
  expect(requests.filter((e) => e.url.includes(".toml"))).toEqual([]);
});
