// tickwave-load.js: loads the elements a page holds as the first of them nears the view, from beside
// this module, so a page names one version in one place. It defines nothing itself. tickwave.js comes
// for a view, an inset or a reference, and tickwave-chart.js for a chart. Until then, and without
// scripts, a reference reads as its text, and an undefined view or chart holds its room by the
// rules tickwave.css carries, which this puts before the page's own styles.

import { chartSheet } from "./chart/reserve.ts";
import { viewSheet } from "./elements/summary-style.ts";

/** How near the view an element has to come for its module to load. */
const NEAR = "600px 0px";

const MODULES = [
  { file: "tickwave.js", names: ["tickwave-view", "tickwave-inset", "tickwave-ref"] },
  { file: "tickwave-chart.js", names: ["tickwave-chart"] },
].map((m) => ({ ...m, selector: m.names.join(", "), state: "waiting" as "waiting" | "loading" | "loaded" }));

const defined = (m: (typeof MODULES)[number]) => m.names.every((n) => customElements.get(n));

// Zero specificity, and first in the head: any rule of the page's wins, a `:where()` of its own
// included.
if (!document.querySelector("style[data-tickwave-load]")) {
  const style = document.createElement("style");
  style.dataset.tickwaveLoad = "";
  style.textContent = viewSheet() + chartSheet();
  document.head.prepend(style);
}

const near = new IntersectionObserver(
  (seen) => {
    for (const s of seen) {
      if (!s.isIntersecting) continue;
      const m = MODULES.find((m) => s.target.matches(m.selector));
      if (m) load(m);
    }
  },
  { rootMargin: NEAR },
);

function load(m: (typeof MODULES)[number]): void {
  if (m.state !== "waiting") return;
  if (defined(m)) {
    loaded(m);
    return;
  }
  m.state = "loading";
  import(new URL(m.file, import.meta.url).href).then(
    () => loaded(m),
    (e: unknown) => {
      // The next element to come near tries again.
      m.state = "waiting";
      console.warn(`tickwave: ${m.file} did not load:`, e);
    },
  );
}

function loaded(m: (typeof MODULES)[number]): void {
  m.state = "loaded";
  for (const el of document.querySelectorAll(m.selector)) near.unobserve(el);
  if (MODULES.every((m) => m.state === "loaded")) {
    near.disconnect();
    added.disconnect();
  }
}

/** Watches the elements in `root`, itself included, whose module is still to load. */
function watch(root: Element | Document): void {
  for (const m of MODULES) {
    if (m.state === "loaded") continue;
    if (root instanceof Element && root.matches(m.selector)) near.observe(root);
    for (const el of root.querySelectorAll(m.selector)) near.observe(el);
  }
}

// Elements a page adds later, from a template or a script, load as those in its markup do.
const added = new MutationObserver((records) => {
  for (const r of records) for (const n of r.addedNodes) if (n instanceof Element) watch(n);
});

for (const m of MODULES) if (defined(m)) m.state = "loaded";
if (MODULES.some((m) => m.state !== "loaded")) {
  added.observe(document.documentElement, { childList: true, subtree: true });
  watch(document);
}
