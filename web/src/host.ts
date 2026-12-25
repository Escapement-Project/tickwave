// What an element meets in a page it doesn't control: properties set on it before its class was
// defined.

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
