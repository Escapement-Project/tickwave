// The elements in pages other people build: frameworks that set properties, scripts that run before
// the module, shadow roots, and a page that sets where a view stands while it loads.

import { test, expect, type Locator, type Page } from "@playwright/test";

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
  await expect(page.locator("#c .tw-readout")).not.toContainText("1 MHz");
  await page.locator("#cell").hover();
  await expect(page.locator("#c .tw-readout")).toContainText("1 MHz");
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
