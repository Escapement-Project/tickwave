// Small DOM pieces: an element with a class and its text, a word set as wide as the widest of its
// forms, so it holds its place as it changes, a file saved as a download, the element that scrolls
// one into view, and the element with the focus.

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls: string | null, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

/** A word set as wide as the widest of `forms`, showing `shown`. */
export function held(shown: string, forms: readonly string[], cls = ""): HTMLSpanElement {
  const h = el("span", `held ${cls}`.trim());
  const widest = forms.map((f) => {
    const w = el("span", "widest", f);
    w.setAttribute("aria-hidden", "true");
    return w;
  });
  h.append(el("span", null, shown), ...widest);
  return h;
}

/** Saves `body` as a file named `name`, as a download, from a link put in `into` for the click. */
export function download(into: ParentNode, name: string, body: Blob): void {
  const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(body), download: name });
  into.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 0);
}

/** The element that scrolls `from` into view: its nearest ancestor, across shadow roots, whose
 * content overflows it, else the page. */
export function scroller(from: Element): Element | null {
  for (let e: Element | null = from.parentElement ?? ((from.getRootNode() as ShadowRoot).host ?? null); e; ) {
    const y = getComputedStyle(e).overflowY;
    if ((y === "auto" || y === "scroll") && e.scrollHeight > e.clientHeight) return e;
    e = e.parentElement ?? ((e.getRootNode() as ShadowRoot).host ?? null);
  }
  return document.scrollingElement;
}

/** The element with the focus, inside whatever shadow roots hold it. */
export function deepActiveElement(): Element | null {
  let a = document.activeElement;
  while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
  return a;
}

/** A readout line of `parts`, a space between each, which the flex gap draws: without it, the
 * live region reads them run together. */
export function lineOf(parts: (string | Node)[]): HTMLElement {
  const div = document.createElement("div");
  div.className = "line";
  div.append(...parts.flatMap((part, i) => (i > 0 ? [" ", part] : [part])));
  return div;
}
