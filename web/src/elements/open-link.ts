// The way from a view for reading to all there is to do with its recording: a link to tickwave's
// Open page, where it comes up with the same stretch on screen and the same item selected.

import { linkQuery, type Linked } from "../link.ts";
import { el } from "./dom.ts";
import { OPEN_LINK } from "./summary-style.ts";
import { of, tr } from "../tr.ts";

/** The Open page of tickwave's own site, on which a view there goes to it as that site has it. */
export const OPEN_PAGE = "https://escapement-project.github.io/tickwave/open.html";

const HERE = /^(localhost|.+\.localhost|127\.[\d.]+|0\.0\.0\.0|\[::1?\])$/;

/** Whether the Open page at `page` can read `address`: one of its own site, or any that isn't of
 * the reader's machine alone. A page read over https reads nothing over http. */
export function readable(address: URL, page: URL): boolean {
  if (address.origin === page.origin) return /^https?:$/.test(address.protocol);
  return address.protocol === "https:" && !HERE.test(address.hostname);
}

export class OpenLink {
  readonly el = el("a", "elsewhere", of(OPEN_LINK));
  #page = new URL(OPEN_PAGE);

  /** `shown` is what the view shows, asked for as the reader comes to press the link. */
  constructor(shown: () => Linked) {
    this.el.setAttribute("part", "button open-page-button");
    this.el.target = "_blank";
    this.el.rel = "noopener";
    this.el.hidden = true;
    // A press reaches the middle button and the menu that copies the address; a click, a page that
    // moved under the focus.
    for (const type of ["pointerdown", "focus", "click"]) this.el.addEventListener(type, () => this.#name(shown()));
  }

  set page(address: string) {
    this.#page = new URL(address, location.href);
  }

  /** Stands for the recording at `src`, where the Open page can read it. */
  show(src: URL | null, title: string): void {
    this.el.hidden = src === null || !readable(src, this.#page);
    if (this.el.hidden) return;
    this.#name({ src: src!.href });
    this.el.setAttribute("aria-label", tr("Open {name} in tickwave", { name: title }));
  }

  #name(linked: Linked): void {
    const annotations = linked.annotations && readable(new URL(linked.annotations), this.#page) ? linked.annotations : null;
    this.el.href = `${this.#page.href}?${linkQuery({ ...linked, annotations })}`;
  }
}
