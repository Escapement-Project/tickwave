// The elements in pages other people build: frameworks that set properties, scripts that run before
// the module, shadow roots, and a page that sets where a view stands while it loads.

import { test, expect, type Locator, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { relative, resolve } from "node:path";

type Span = { start: number; end: number };
type View = HTMLElement & { settled(): Promise<void>; setWindow(a: number | string, b: number | string): void; window: Span };

const PAGE = "/e2e/pages/host-page.html";
const SWD = "/fixtures/identify-swd.tickwave";
/** Its sidecar stores 377.09 ms to 377.25 ms, in ticks of 1 ns. */
const ROLES = "/fixtures/roles.annotations.toml";
const STORED = { start: 377_090_000, end: 377_250_000 };
const WHOLE = { start: 0, end: 523_583_100 };

/** Opens a page of `body`, whose module script loads the elements after it is parsed. */
async function host(page: Page, body: string): Promise<void> {
  await page.route(`**${PAGE}`, (route) =>
    route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><html lang="en"><meta charset="utf-8"><title>A host page</title>
        <script type="module" src="/dist/tickwave.js"></script><script type="module" src="/dist/tickwave-chart.js"></script><body>${body}</body></html>`,
    }),
  );
  await page.goto(PAGE);
}
const settled = (view: Locator) => view.evaluate((v) => (v as View).settled());
const span = (view: Locator) => view.evaluate((v) => (v as View).window);
const zoom = (view: Locator, a: number, b: number) => view.evaluate((v, [a, b]) => (v as View).setWindow(a, b), [a, b]);

test("a property named as an attribute sets it, and undefined removes it, as React does", async ({ page }) => {
  await host(page, "");
  const wrong = await page.evaluate(async () => {
    const wrong: string[] = [];
    let set = 0;
    for (const tag of ["tickwave-view", "tickwave-inset", "tickwave-ref", "tickwave-chart"]) {
      await customElements.whenDefined(tag);
      for (const name of (customElements.get(tag) as unknown as { observedAttributes: string[] }).observedAttributes) {
        const el = document.createElement(tag) as unknown as HTMLElement & Record<string, unknown>;
        if (!(name in el)) continue;
        set++;
        const flag = typeof el[name] === "boolean";
        try {
          el[name] = flag ? true : "1 2";
          if (el.getAttribute(name) !== (flag ? "" : "1 2")) wrong.push(`${tag} ${name} is ${el.getAttribute(name)}`);
          for (let i = 0; i < 2; i++) {
            el[name] = undefined;
            if (el.hasAttribute(name)) wrong.push(`${tag} ${name} stays, ${el.getAttribute(name)}`);
          }
        } catch (e) {
          wrong.push(`${tag} ${name}: ${e}`);
        }
      }
    }
    return [`${set > 5}`, ...wrong];
  });
  expect(wrong).toEqual(["true"]);
});

test("a view takes undefined for any property as nothing given", async ({ page }) => {
  await host(page, `<tickwave-view id="v" src="${SWD}" annotations="${ROLES}" open></tickwave-view>`);
  const view = page.locator("#v");
  await settled(view);
  const said = await view.evaluate(async (v) => {
    const said: string[] = [];
    v.addEventListener("tickwave-error", (e) => said.push((e as CustomEvent<{ message: string }>).detail.message));
    let set = 0;
    for (let p = Object.getPrototypeOf(v); p !== HTMLElement.prototype; p = Object.getPrototypeOf(p))
      for (const [name, d] of Object.entries(Object.getOwnPropertyDescriptors(p))) {
        if (!d.set || name === "open") continue;
        set++;
        try {
          (v as unknown as Record<string, unknown>)[name] = undefined;
        } catch (e) {
          said.push(`${name}: ${e}`);
        }
      }
    await (v as View).settled();
    return [`${set > 8}`, ...said];
  });
  expect(said).toEqual(["true"]);
  await expect(view.locator('[part="notice"]')).toBeHidden();
});

test("an empty recipe takes a view's decoders away", async ({ page }) => {
  await host(page, `<tickwave-view id="v" src="/fixtures/decoding.bundle.tickwave" open></tickwave-view>`);
  const view = page.locator("#v");
  await settled(view);
  const decoders = () => view.evaluate((v) => (v as unknown as { decoders: unknown[] }).decoders.length);
  expect(await decoders()).toBeGreaterThan(0);
  await view.evaluate((v) => Object.assign(v, { recipe: "" }));
  await expect.poll(decoders).toBe(0);
});

test("what a script sets before the elements are defined holds, and can change", async ({ page }) => {
  await host(
    page,
    `<tickwave-view id="v" src="${SWD}"></tickwave-view>
    <script>const v = document.getElementById("v"); v.open = true; v.names = { SWCLK: "clock" }; v.window = { start: 1000, end: 5000 }; v.cursors = null;</script>`,
  );
  const view = page.locator("#v");
  await expect(view).toHaveAttribute("open", "");
  await settled(view);
  await expect(view.locator(".summary")).toContainText("clock");
  expect(await span(view)).toEqual({ start: 1000, end: 5000 });
  expect(await view.evaluate((v) => Object.keys(v).filter((k) => ["open", "names", "window", "cursors"].includes(k)))).toEqual([]);
  await view.evaluate((v) => Object.assign(v, { names: {}, open: false }));
  await expect(view).not.toHaveAttribute("open");
  await expect(view.locator(".summary")).toContainText("SWCLK");
});

test.describe("where a view stands", () => {
  const shown = (attributes = "") => `<tickwave-view id="v" src="${SWD}" open ${attributes}></tickwave-view>`;

  test("a sidecar's span opens it, and gives way to a window the page set first", async ({ page }) => {
    await host(page, shown(`annotations="${ROLES}"`));
    const view = page.locator("#v");
    await settled(view);
    expect(await span(view)).toEqual(STORED);
    await view.evaluate((v, src) => {
      const next = document.createElement("tickwave-view") as View;
      for (const [k, x] of Object.entries({ id: "w", open: "", src, annotations: v.getAttribute("annotations")! })) next.setAttribute(k, x);
      v.replaceWith(next);
      next.setWindow("380 ms", "381 ms");
    }, SWD);
    const next = page.locator("#w");
    await settled(next);
    expect(await span(next)).toEqual({ start: 380_000_000, end: 381_000_000 });
  });

  test("a reader who has zoomed stays there when a slow sidecar lands", async ({ page }) => {
    let land = () => {};
    const held = new Promise<void>((r) => (land = r));
    await page.route(`**${ROLES}`, async (route) => {
      await held;
      await route.continue();
    });
    await host(page, shown(`annotations="${ROLES}"`));
    const view = page.locator("#v");
    await expect.poll(() => span(view)).toEqual(WHOLE);
    await view.locator(".plot").focus();
    await page.keyboard.press("ArrowUp");
    await expect.poll(async () => (await span(view)).end - (await span(view)).start).toBeLessThan(WHOLE.end);
    const there = await span(view);
    land();
    await settled(view);
    expect(await span(view)).toEqual(there);
  });

  test("a sidecar's span opens it over channels of the sidecar's that end sooner", async ({ page }) => {
    await host(page, `<tickwave-view id="v" src="/fixtures/swd50-cut.tickwave" open></tickwave-view>`);
    const view = page.locator("#v");
    await settled(view);
    expect(await span(view)).toEqual({ start: 0, end: 11_031_886 });
    const id = await page.evaluate(async () => {
      const { recordingInfo } = (await import("/dist/tickwave.js" as string)) as { recordingInfo(src: string): Promise<{ contentId: string }> };
      return (await recordingInfo("/fixtures/swd50-cut.tickwave")).contentId;
    });
    const sidecar = `format = "tickwave-annotations/1"\nrecording_id = "${id}"\n[view]\nchannels = ["SWCLK", "SWDIO"]\nstart = 10000\nend = 20000\n`;
    await page.route("**/sooner.annotations.toml", (route) => route.fulfill({ contentType: "text/plain", body: sidecar }));
    await view.evaluate((v) => v.setAttribute("annotations", "/fixtures/sooner.annotations.toml"));
    await settled(view);
    await expect(view.locator('[part="notice"]')).toBeHidden();
    expect(await span(view)).toEqual({ start: 10_000, end: 20_000 });
  });

  test("other channels leave it where it is", async ({ page }) => {
    await host(page, shown());
    const view = page.locator("#v");
    await settled(view);
    await zoom(view, 377_000_000, 378_000_000);
    await view.evaluate((v) => v.setAttribute("channels", "SWDIO"));
    await settled(view);
    expect(await span(view)).toEqual({ start: 377_000_000, end: 378_000_000 });
  });

  test("another recording and back opens at the sidecar's span again", async ({ page }) => {
    await host(page, shown(`annotations="${ROLES}"`));
    const view = page.locator("#v");
    await settled(view);
    await zoom(view, 0, 1000);
    const go = (src: string, annotations: string | null) =>
      view.evaluate(
        (v, [src, annotations]) => {
          v.setAttribute("src", src!);
          if (annotations) v.setAttribute("annotations", annotations);
          else v.removeAttribute("annotations");
        },
        [src, annotations],
      );
    await go("/fixtures/identify-jtag.tickwave", null);
    await settled(view);
    expect(await span(view)).toEqual({ start: 0, end: 626_263_880 });
    await go(SWD, ROLES);
    await settled(view);
    expect(await span(view)).toEqual(STORED);
  });

  test("setWindow before a bundled recording arrives wins over the span its sidecar stores", async ({ page }) => {
    await host(page, `<tickwave-view id="v" src="/fixtures/roles.bundle.tickwave"></tickwave-view>`);
    const view = page.locator("#v");
    await view.evaluate(async (v) => {
      await customElements.whenDefined("tickwave-view");
      Object.assign(v, { open: true });
      (v as View).setWindow("380 ms", "381 ms");
    });
    await settled(view);
    expect(await span(view)).toEqual({ start: 380_000_000, end: 381_000_000 });
  });

  test("what waits for a recording that never comes isn't for the next one", async ({ page }) => {
    await host(page, shown("shaping"));
    const view = page.locator("#v");
    await settled(view);
    await view.evaluate(async (v) => {
      v.setAttribute("src", "/fixtures/none.tickwave");
      Object.assign(v, { shape: { SWCLK: { offset: 5000, keep: null } }, selectedItem: "swd/read/377094557" });
      (v as View).setWindow(1000, 9000);
      const failed = new Promise((r) => v.addEventListener("tickwave-error", r, { once: true }));
      await failed;
    });
    const items = view.evaluate((v) => new Promise((r) => (v.addEventListener("tickwave-item", () => r("an item")), setTimeout(r, 1500, "none"))));
    await view.evaluate((v, src) => v.setAttribute("src", src), SWD);
    await settled(view);
    expect(await span(view)).toEqual(WHOLE);
    expect(await view.evaluate((v) => (v as unknown as { shape: Record<string, { offset: number }> }).shape.SWCLK.offset)).toBe(0);
    expect(await items).toBe("none");
  });

  for (const [does, change] of [
    ["another sidecar", (v: Element) => v.setAttribute("annotations", "/fixtures/roles.annotations.toml?again")],
    ["the window attribute gone", (v: Element) => v.removeAttribute("window")],
  ] as const)
    test(`a reader who moved on from a window attribute stays with ${does}`, async ({ page }) => {
      await host(page, shown(`annotations="${ROLES}" window="380 ms 381 ms"`));
      const view = page.locator("#v");
      await settled(view);
      await view.locator(".plot").focus();
      await page.keyboard.press("ArrowUp");
      await expect.poll(async () => (await span(view)).end - (await span(view)).start).toBeLessThan(1_000_000);
      const there = await span(view);
      await view.evaluate(change);
      await settled(view);
      expect(await span(view)).toEqual(there);
    });

  test("two views that each set the other's window come to rest", async ({ page }) => {
    await host(page, `${shown()}<tickwave-view id="w" src="${SWD}" open></tickwave-view>`);
    for (const id of ["#v", "#w"]) await settled(page.locator(id));
    const events = await page.evaluate(async () => {
      const [v, w] = ["v", "w"].map((id) => document.getElementById(id) as unknown as View);
      let events = 0;
      for (const [x, y] of [[v, w], [w, v]])
        x.addEventListener("tickwave-window", (e) => {
          events++;
          const { start, end } = (e as CustomEvent<Span>).detail;
          y.setWindow(start, end);
        });
      v.setWindow("377 ms", "378 ms");
      await new Promise((r) => setTimeout(r, 1000));
      return events;
    });
    expect(events).toBeGreaterThan(0);
    expect(events).toBeLessThan(6);
    expect(await span(page.locator("#w"))).toEqual({ start: 377_000_000, end: 378_000_000 });
  });

  test("setWindow beside a new src is for the new recording", async ({ page }) => {
    await host(page, shown());
    const view = page.locator("#v");
    await settled(view);
    await view.evaluate((v) => {
      v.setAttribute("src", "/fixtures/identify-jtag.tickwave");
      (v as View).setWindow(1000, 9000);
    });
    await settled(view);
    expect(await span(view)).toEqual({ start: 1000, end: 9000 });
  });
});

test.describe("set together with another recording", () => {
  const DECODED = "/fixtures/decoding.bundle.tickwave";
  const CITED = "wire/transfer/377095057";
  /** Gives a view that shows `from` the recording `src` and `props`, in `order`. */
  async function change(page: Page, from: string, src: string, props: object, order: "before" | "after"): Promise<Locator> {
    await host(page, `<tickwave-view id="v" src="${from}" shaping open></tickwave-view>`);
    const view = page.locator("#v");
    await settled(view);
    await view.evaluate(
      (v, [order, src, props]) => {
        if (order === "before") Object.assign(v, props);
        v.setAttribute("src", src);
        if (order === "after") Object.assign(v, props);
      },
      [order, src, props] as const,
    );
    return view;
  }

  for (const order of ["before", "after"] as const) {
    test(`an item given ${order} the src is the new recording's`, async ({ page }) => {
      const view = await change(page, "/fixtures/sessions.bundle.tickwave", DECODED, { selectedItem: CITED }, order);
      const now = () => view.evaluate((v) => (v as unknown as { selectedItem: { citation: string } | null }).selectedItem?.citation);
      await expect.poll(now, { timeout: 20_000 }).toBe(CITED);
    });

    test(`a shape given ${order} the src is the new recording's, whose channels the last one lacks`, async ({ page }) => {
      const view = await change(page, "/fixtures/energy.tickwave", SWD, { shape: { SWCLK: { offset: 5000, keep: null } } }, order);
      await settled(view);
      expect(await view.evaluate((v) => (v as unknown as { shape: Record<string, { offset: number }> }).shape.SWCLK.offset)).toBe(5000);
      await expect(view.locator('[part="notice"]')).toBeHidden();
    });
  }

  test("a shape for a channel the recording lacks says so", async ({ page }) => {
    await host(page, `<tickwave-view id="v" src="${SWD}" shaping open></tickwave-view>`);
    const view = page.locator("#v");
    await settled(view);
    await view.evaluate((v) => Object.assign(v, { shape: { NOPE: { offset: 5000, keep: null } } }));
    await expect(view.locator('[part="notice"]')).toContainText("no channel NOPE");
  });

  test("a recipe given before the src is the new recording's", async ({ page }) => {
    await host(page, `<tickwave-view id="v" src="/fixtures/decoding.bundle.tickwave" open></tickwave-view>`);
    const view = page.locator("#v");
    await settled(view);
    await view.evaluate((v, src) => {
      Object.assign(v, { recipe: '[[decode]]\nid = "mine"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n' });
      v.setAttribute("src", src);
    }, SWD);
    await expect.poll(() => view.evaluate((v) => (v as unknown as { decoders: { id: string }[] }).decoders.map((d) => d.id))).toEqual(["mine"]);
  });
});

test("a note on a channel moved before the sidecar lands is drawn moved with it", async ({ page }) => {
  await page.route("**/identify-swd.annotations.toml", async (route) => {
    await new Promise((r) => setTimeout(r, 400));
    await route.continue();
  });
  await host(page, `<tickwave-view id="v" src="${SWD}" annotations="/fixtures/identify-swd.annotations.toml" shaping open></tickwave-view>`);
  const view = page.locator("#v");
  await view.evaluate(async (v) => {
    await customElements.whenDefined("tickwave-view");
    Object.assign(v, { shape: { SWCLK: { offset: 60_000, keep: null } } });
  });
  await settled(view);
  await view.evaluate((v) => (v as unknown as { show(id: string): Promise<void> }).show("reset-clock"));
  const { start, end } = await span(view);
  // It stands around the note, which the file has from 376 719 436 for 55 µs.
  expect(Math.round((start + end) / 2) - 376_719_436).toBeGreaterThan(59_000);
});

test("a moved channel's notes, bundled and read for the span shown, stay with it as the view goes and comes back", async ({ page }, info) => {
  const web = resolve(import.meta.dirname, "..");
  const cli = resolve(web, "../target/release/tickwave");
  test.skip(!existsSync(cli), "needs target/release/tickwave");
  const id = /recording_id = "(.+)"/.exec(readFileSync(resolve(web, "fixtures/identify-swd.annotations.toml"), "utf8"))![1];
  // A note each 25 µs, too many to read at once.
  const notes = Array.from({ length: 20_000 }, (_, k) => JSON.stringify({ id: `n${k}`, start: k * 25_000, channels: ["SWCLK"], kind: "tick", label: `note ${k}` }));
  writeFileSync(info.outputPath("ticks.jsonl"), [JSON.stringify({ format: "tickwave-annotations/1", source: "ticks", recording_id: id }), ...notes, ""].join("\n"));
  writeFileSync(info.outputPath("ticks.toml"), `format = "tickwave-annotations/1"\nrecording_id = "${id}"\ninclude = ["ticks.jsonl"]\n`);
  const bundled = info.outputPath("ticks.tickwave");
  execFileSync(cli, ["bundle", "fixtures/identify-swd.tickwave", "--sidecar", info.outputPath("ticks.toml"), "-o", bundled], { cwd: web });

  await host(page, `<tickwave-view id="v" src="/${relative(web, bundled)}" window="377 ms 377.1 ms" shaping open></tickwave-view>`);
  const view = page.locator("#v");
  await settled(view);
  /** Where the view stands to show note `k`. */
  const noteAt = async (k: number) => {
    await view.evaluate((v, id) => (v as unknown as { show(id: string): Promise<void> }).show(id), `ticks/n${k}`);
    const { start, end } = await span(view);
    return Math.round((start + end) / 2);
  };
  await view.evaluate((v) => Object.assign(v, { shape: { SWCLK: { offset: 5000, keep: null } } }));
  expect(await noteAt(15_080)).toBe(377_005_000);
  // Notes this far away aren't read yet, and are read with those here.
  expect(await noteAt(4000)).toBe(100_005_000);
  expect(await noteAt(15_080)).toBe(377_005_000);
});

test("what a page renders as empty for null is nothing given, as Preact does", async ({ page }) => {
  await host(page, `<tickwave-view id="v" src="${SWD}" annotations="${ROLES}" open></tickwave-view>`);
  const view = page.locator("#v");
  await view.evaluate(async (v) => {
    await customElements.whenDefined("tickwave-view");
    Object.assign(v, { window: "", persistence: "", values: "", names: "", groups: "", shape: "", aligns: "", selectedItem: "" });
  });
  await settled(view);
  expect(await span(view)).toEqual(STORED);
  await expect(view.locator('[part="notice"]')).toBeHidden();
});

test("a page patched in place keeps what its phrases and charts say of themselves", async ({ page }) => {
  await host(
    page,
    `<figure><tickwave-chart id="c" src="/fixtures/figure1.chart.json"></tickwave-chart><figcaption>Clocks</figcaption></figure>
    <p><tickwave-ref id="r" for="v" annotation="attach">the attach</tickwave-ref></p>
    <tickwave-view id="v" src="${SWD}" annotations="/fixtures/identify-swd.annotations.toml"></tickwave-view>`,
  );
  const said = (id: string) =>
    page.locator(id).evaluate((e) => Object.fromEntries([...e.attributes].filter((a) => /^(role|tabindex|aria-.*)$/.test(a.name)).map((a) => [a.name, a.value])));
  await page.locator("#r").focus();
  await expect(page.locator("#r")).toHaveAttribute("aria-description", /./);
  for (const id of ["#c", "#r"]) {
    const was = await said(id);
    expect(Object.keys(was).length).toBeGreaterThan(2);
    // What the server's HTML doesn't have, a rewrite takes away.
    await page.locator(id).evaluate((e, names) => names.forEach((n) => e.removeAttribute(n)), Object.keys(was));
    await expect.poll(() => said(id), id).toEqual(was);
  }
});

test("a page patched in place keeps the reader's place in a chart and a phrase", async ({ page }) => {
  await host(
    page,
    `<tickwave-chart id="c" src="/fixtures/figure1.chart.json"></tickwave-chart>
    <p><tickwave-ref id="r" for="v" annotation="attach">the attach</tickwave-ref></p>
    <tickwave-view id="v" src="${SWD}" annotations="/fixtures/identify-swd.annotations.toml"></tickwave-view><a id="a" href="#a">Next</a>`,
  );
  const patch = (id: string) => page.locator(id).evaluate((e) => ["role", "tabindex"].forEach((n) => e.removeAttribute(n)));
  const readout = page.locator("#c .tw-readout");
  await page.locator("#c").focus();
  await page.keyboard.press("ArrowLeft");
  await expect(readout).toHaveText(/./);
  const was = await readout.textContent();
  await patch("#c");
  await expect(page.locator("#c")).toHaveAttribute("tabindex", "0");
  await expect(page.locator("#c")).toBeFocused();
  expect(await readout.textContent()).toBe(was);
  await page.locator("#r").focus();
  await expect(page.locator("#r .pop")).toBeVisible();
  await patch("#r");
  await expect(page.locator("#r")).toHaveAttribute("tabindex", "0");
  await expect(page.locator("#r")).toBeFocused();
  await expect(page.locator("#r .pop")).toBeVisible();
  // One that didn't have the focus doesn't take it.
  await page.locator("#a").focus();
  await patch("#c");
  await expect(page.locator("#c")).toHaveAttribute("tabindex", "0");
  await expect(page.locator("#a")).toBeFocused();
  // Nor does one that lost it to something else in the same turn, and it closes as it would have.
  const taken = async (id: string) => {
    await page.locator(id).evaluate((e) => {
      e.removeAttribute("tabindex");
      document.getElementById("a")!.focus();
    });
    await expect(page.locator(id)).toHaveAttribute("tabindex", "0");
    await expect(page.locator("#a")).toBeFocused();
  };
  await page.locator("#c").focus();
  await expect(readout).toHaveText(/./);
  await taken("#c");
  await expect(readout).toHaveText("");
  await page.locator("#r").focus();
  await expect(page.locator("#r .pop")).toBeVisible();
  await taken("#r");
  await expect(page.locator("#r .pop")).toBeHidden();
});

test("a chart keeps its name when its caption is patched or put there anew", async ({ page }) => {
  await host(page, `<figure><tickwave-chart id="c" src="/fixtures/figure1.chart.json"></tickwave-chart><figcaption>Clocks</figcaption></figure>`);
  const chart = page.locator("#c");
  await chart.evaluate((c) => (c as HTMLElement & { settled(): Promise<void> }).settled());
  await expect(chart).toHaveAccessibleName("Clocks");
  await page.locator("figcaption").evaluate((e) => e.removeAttribute("id"));
  await expect(chart).toHaveAccessibleName("Clocks");
  await page.locator("figcaption").evaluate((e) => (e.outerHTML = "<figcaption>Clocks by core</figcaption>"));
  await expect(chart).toHaveAccessibleName("Clocks by core");
});

test("a phrase whose view comes later is described when it comes", async ({ page }) => {
  await host(page, `<p><tickwave-ref id="r" for="v" annotation="attach">the attach</tickwave-ref></p><div id="w"></div>`);
  const ref = page.locator("#r");
  await expect(ref).toHaveAttribute("role", "button");
  await page.evaluate((src) => {
    document.getElementById("w")!.innerHTML = `<tickwave-view id="v" src="${src}" annotations="/fixtures/identify-swd.annotations.toml"></tickwave-view>`;
  }, SWD);
  await expect(ref).toHaveAttribute("aria-description", /./);
});

test("a phrase looks past an element of the same id that is no view", async ({ page }) => {
  await host(page, `<div id="host"></div><tickwave-view id="v" src="${SWD}" annotations="/fixtures/identify-swd.annotations.toml"></tickwave-view>`);
  await page.evaluate(() => {
    document.getElementById("host")!.attachShadow({ mode: "open" }).innerHTML =
      `<div id="v">See <tickwave-ref id="r" for="v" annotation="attach">the attach</tickwave-ref>.</div>`;
  });
  await page.locator("#r").click();
  await expect(page.locator("tickwave-view")).toHaveAttribute("open", "");
});

test("in a shadow root, a reference finds its view, and a chart its table and its styles", async ({ page }) => {
  await host(page, `<div id="host"></div>`);
  await page.evaluate((src) => {
    const root = document.getElementById("host")!.attachShadow({ mode: "open" });
    root.innerHTML = `<p>See <tickwave-ref id="r" for="v" annotation="dpidr-read">the first read</tickwave-ref>.</p>
      <tickwave-view id="v" src="${src}" annotations="/fixtures/identify-swd.annotations.toml"></tickwave-view>
      <tickwave-chart id="c" src="/fixtures/figure1.chart.json" legend="above" table="t"></tickwave-chart>
      <table id="t"><tbody><tr><td data-ref="clang@1" id="cell">1</td></tr></tbody></table>`;
  }, SWD);
  await expect(page.locator("#r")).toHaveAttribute("role", "button");
  await page.locator("#r").click();
  await expect(page.locator("#v")).toHaveAttribute("open", "");
  const legend = page.locator("#c .tw-legend");
  await expect(legend).toHaveCSS("list-style-type", "none");
  await expect(legend.locator("li").first()).toBeVisible();
  await expect(page.locator("#c .tw-readout")).not.toContainText("1 MHz");
  await page.locator("#cell").hover();
  await expect(page.locator("#c .tw-readout")).toContainText("1 MHz");
});

test("a chart keeps its styles where its shadow root's sheets are set again, and in another window's page", async ({ page }) => {
  await host(page, `<iframe id="f"></iframe>`);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.evaluate(async () => {
    await customElements.whenDefined("tickwave-chart");
    const card = (into: HTMLElement) => {
      const host = document.createElement("div");
      host.attachShadow({ mode: "open" }).innerHTML = `<tickwave-chart src="/fixtures/figure1.chart.json" legend="above"></tickwave-chart>`;
      into.append(host);
      return host.shadowRoot!;
    };
    const root = card(document.body);
    await new Promise((r) => setTimeout(r, 100));
    root.adoptedStyleSheets = [];
    card(document.querySelector("iframe")!.contentDocument!.body);
  });
  for (const at of [page, page.frameLocator("#f")]) {
    await expect(at.locator("tickwave-chart svg.tw-plot path").first()).toBeAttached();
    await expect(at.locator("tickwave-chart .tw-legend")).toHaveCSS("list-style-type", "none");
  }
  expect(errors).toEqual([]);
});

test("a page that keeps taking a chart's drawing out goes on", async ({ page }) => {
  await host(page, `<tickwave-chart id="c" src="/fixtures/figure1.chart.json"></tickwave-chart>`);
  await expect(page.locator("#c svg.tw-plot path").first()).toBeAttached();
  const taken = await page.locator("#c").evaluate(async (c) => {
    let taken = 0;
    const keeper = new MutationObserver(() => {
      // Past the most a page could draw in the time, so the test ends where the chart answers at once.
      if (c.childNodes.length > 0 && taken++ < 5000) c.replaceChildren();
    });
    keeper.observe(c, { childList: true });
    c.replaceChildren();
    await new Promise((r) => setTimeout(r, 500));
    keeper.disconnect();
    return taken;
  });
  expect(taken).toBeLessThan(500);
});

test("a chart whose drawing a framework took out draws again", async ({ page }) => {
  await host(page, `<tickwave-chart id="c" src="/fixtures/figure1.chart.json"></tickwave-chart>`);
  const chart = page.locator("#c");
  await expect(chart.locator("svg.tw-plot path").first()).toBeAttached();
  const height = () => chart.evaluate((c) => (c as HTMLElement).offsetHeight);
  const was = await height();
  await chart.evaluate((c) => c.replaceChildren());
  await expect(chart.locator("svg.tw-plot path").first()).toBeAttached();
  await expect.poll(height).toBe(was);
});

test("a chart takes a setting selected while it was off the page", async ({ page }) => {
  await host(page, `<tickwave-chart id="c" src="/fixtures/figure1.chart.json" selected="1"></tickwave-chart>`);
  const chart = page.locator("#c");
  await expect(chart.locator(".tw-readout")).toContainText("1 MHz");
  const next = await chart.evaluate(async (c) => {
    const to = (c as unknown as { data: { x: { values: string[] } } }).data.x.values.find((x) => x !== "1")!;
    c.remove();
    c.setAttribute("selected", to);
    document.body.append(c);
    return to;
  });
  await expect(chart.locator(".tw-readout")).toContainText(next);
});

test("an inset's settled() waits for the recording just set", async ({ page }) => {
  await host(page, `<tickwave-inset id="i" src="${SWD}" annotations="/fixtures/identify-swd.annotations.toml" annotation="dpidr-read"></tickwave-inset>`);
  const inset = page.locator("#i");
  await settled(inset);
  await page.route("**/*.toml?again", async (route) => {
    await new Promise((r) => setTimeout(r, 500));
    await route.continue();
  });
  const shown = await inset.evaluate(async (i) => {
    i.setAttribute("annotations", "/fixtures/identify-swd.annotations.toml?again");
    i.setAttribute("annotation", "attach");
    await (i as View).settled();
    return (i as unknown as { annotation: { id: string } | null }).annotation?.id;
  });
  expect(shown).toBe("attach");
});
