// What a channel's own name drops down on the Open page, at its row: how far the channel is moved,
// the span kept of it and its unit; or for one worked out here, from what, what sets the levels of a
// digital one, and its Remove. While it is open the channel has ends of its own to drag in the view.

import { Sheet } from "../web/src/elements/sheet.ts";
import type { Name } from "../web/src/render/names.ts";
import { tr } from "../web/src/tr.ts";
import type { Row } from "./taking.ts";

export interface ChannelSheetHost {
  /** The channel whose ends stand in its row, null for none. */
  cut(key: string | null): void;
  /** What the channel's own name shows as. */
  own(row: Row): Name;
  /** What the channel is, and its unit now. */
  about(row: Row): string;
  /** Has the reader set the levels of a digital channel made here. */
  change(row: Row): void;
  /** Takes away a channel worked out here, unless another is worked out from it. */
  remove(row: Row): void;
}

/** Whether anything along `path` is `what`. */
const on = (path: readonly EventTarget[], what: string) => path.some((e) => e instanceof Element && e.matches(what));

export class ChannelSheet {
  readonly #host: ChannelSheetHost;
  readonly #sheet: Sheet;
  readonly #title: HTMLElement;
  readonly #about: HTMLElement;
  readonly #fields: HTMLElement;
  #row: Row | null = null;

  constructor(el: HTMLElement, host: ChannelSheetHost) {
    this.#host = host;
    [this.#title, this.#about, this.#fields] = [el.querySelector("h2")!, el.querySelector(".quiet")!, el.querySelector(".fields")!];
    this.#sheet = new Sheet(el, el, el, "bottom-start", () => this.#fill(), {
      // The plot and the strip stay in reach, to drag the channel, its ends and the window. Where the
      // focus goes in the view isn't told.
      keeps: (path) => !on(path, ".take-row, .take-head") && (on(path, ".plot, .strip, .trim-ends") || on(path.slice(0, 1), "tickwave-view")),
      onShut: () => {
        this.#row = null;
        host.cut(null);
      },
    });
  }

  /** Opens at `row`, or shuts where it is open there. */
  toggle(row: Row): void {
    if (this.#row === row) return this.#sheet.shut(true);
    this.#sheet.move(row.opens, row.el);
    this.#row = row;
    this.#sheet.show();
    if (row.times) this.#host.cut(row.key);
  }

  shut(): void {
    this.#sheet.shut(false);
  }

  /** Where it's open, says what the row has now: Undo put something back. */
  again(): void {
    if (this.#row) this.#fill();
  }

  #fill(): void {
    const row = this.#row!;
    const { shown, whole } = this.#host.own(row);
    this.#title.textContent = shown;
    this.#about.replaceChildren(...(shown === whole ? [] : [whole, document.createElement("br")]), this.#host.about(row));
    if (row.times) this.#fields.replaceChildren(row.times.el, ...(row.typedUnit ? [unitOf(row.typedUnit)] : []));
    else {
      const change = row.derive?.rule === "levels" ? [this.#does(tr("Change its levels…"), tr("Change the levels of {name}", { name: row.key }), () => this.#host.change(row))] : [];
      this.#fields.replaceChildren(...change, this.#does(tr("Remove"), tr("Remove {name}", { name: row.key }), () => this.#host.remove(row)));
    }
  }

  /** A button that puts the sheet away and then does `what`. */
  #does(says: string, ariaLabel: string, what: () => void): HTMLElement {
    const b = Object.assign(document.createElement("button"), { type: "button", className: "button", textContent: says, ariaLabel });
    b.addEventListener("click", () => {
      this.#sheet.shut(false);
      what();
    });
    return b;
  }
}

/** The unit's field in the row, `of`, by a field that says the same. */
function unitOf(of: HTMLInputElement): HTMLElement {
  const label = document.createElement("label");
  const f = Object.assign(document.createElement("input"), { type: "text", value: of.value, spellcheck: false, autocomplete: "off", placeholder: tr("none") });
  f.addEventListener("input", () => (of.value = f.value));
  f.addEventListener("change", () => of.dispatchEvent(new Event("change", { bubbles: true })));
  label.append(tr("Unit"), f);
  return label;
}
