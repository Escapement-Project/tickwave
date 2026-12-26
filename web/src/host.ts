// What an element meets in a page it doesn't control: properties set on it before its class was
// defined, and trees of shadow roots between it and what it names.

/** Takes the properties a page set on `el` before its class defined them. They are the element's
 * own, so each hides the accessor of its name for good: this sets them again through it. One with
 * no setter is dropped, and what a setter throws goes to `fail`. */
export function takeEarly(el: HTMLElement, fail: (e: unknown) => void): void {
  const own = el as unknown as Record<string, unknown>;
  for (const name of Object.getOwnPropertyNames(el)) {
    const accessor = accessorOf(el, name);
    if (!accessor) continue;
    const value = own[name];
    delete own[name];
    if (!accessor.set) continue;
    try {
      own[name] = value;
    } catch (e) {
      fail(e);
    }
  }
}

/** The accessor an element's own classes give `name`; null for what HTMLElement has, and for a
 * method or a field. */
function accessorOf(el: HTMLElement, name: string): PropertyDescriptor | null {
  for (let p = Object.getPrototypeOf(el); p && p !== HTMLElement.prototype; p = Object.getPrototypeOf(p)) {
    const d = Object.getOwnPropertyDescriptor(p, name);
    if (d) return d.get || d.set ? d : null;
  }
  return null;
}

/** Whether a page patched in place took the focus from `el` with the tabindex its HTML doesn't have,
 * and nothing has it since. Chromium takes it at once, and Firefox leaves it. */
export function lostFocus(el: HTMLElement): boolean {
  const active = el.ownerDocument.activeElement;
  return active === null || active === el.ownerDocument.body;
}

const waiting = new Set<() => void>();
/** Calls `f` each time a view comes onto the page, until what this returns is called. */
export function onView(f: () => void): () => void {
  waiting.add(f);
  return () => waiting.delete(f);
}
export function viewCame(): void {
  for (const f of waiting) f();
}

/** The tree `el` stands in, then each around it, out to the page's. */
function treesOf(el: Element): (Document | ShadowRoot)[] {
  const trees: (Document | ShadowRoot)[] = [];
  let root = el.getRootNode();
  while (root instanceof ShadowRoot) {
    trees.push(root);
    root = root.host.getRootNode();
  }
  return [...trees, document];
}

/** The element `id` names for `from`: the nearest tree's, as each has ids of its own. With `tag`, the
 * nearest that is one, as a component between may use the id for something else. */
export function byId(from: Element, id: string | null | undefined, tag?: string): HTMLElement | null {
  if (!id) return null;
  for (const tree of treesOf(from)) {
    const el = tree.getElementById(id);
    if (el && (tag === undefined || el.localName === tag)) return el;
  }
  return null;
}

/** Every element `selector` matches in the trees around `from`, the nearest tree's first. */
export function around(from: Element, selector: string): Element[] {
  return treesOf(from).flatMap((tree) => [...tree.querySelectorAll(selector)]);
}
