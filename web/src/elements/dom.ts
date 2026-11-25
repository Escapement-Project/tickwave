// The panel's small DOM pieces: an element with a class and its text, and a word set as wide as
// the widest of its forms, so it holds its place as it changes.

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
