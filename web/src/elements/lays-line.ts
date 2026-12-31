// The sentence over a persistence view that a reader sets up with: "At every rise of SCL", each part
// of it a list to choose from; before it, where there are several views, which one; after it the bin.

import type { PersistenceAnchor } from "../annotations.ts";
import type { Name } from "../render/names.ts";
import { cutChosen, el, named, optionOf, titleChosen } from "./dom.ts";
import { icon } from "./icons.ts";
import type { Lays } from "./lays.ts";
import { anchorKey } from "./laying.ts";
import { of as saidOf, tr, trMark } from "../tr.ts";

/** At which of a wire's edges. */
const EDGES = [["rise", trMark("every rise")], ["fall", trMark("every fall")], ["either", trMark("every change")]] as const;

export const LAYS_LINE_CSS = `
.folds > .lays { gap: 7px; pointer-events: auto; }
.lays select, .lays-which { min-width: 0; height: 28px; min-height: 0; padding: 0 2px 0 6px; font-weight: 600; text-overflow: ellipsis; field-sizing: content; }
.lays select:disabled { color: inherit; opacity: 1; cursor: default; }
.lays .edge { flex: none; }
.lays .what, .lays-which { max-width: 16em; }
.lays .lays-which { margin-right: 8px; }
/* Off the rule at the anchor, which runs behind them. */
.lays .quiet { flex: none; background: var(--ground); color: var(--ink-2, GrayText); }
.lays .besides { flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.lays .tool { flex: none; display: grid; place-items: center; width: 28px; height: 28px; min-height: 0; margin-left: 2px; padding: 0; }
`;

/** Keeps a press and a key in a control on the plot from being the plot's too. */
export function ownGestures(of: HTMLElement): void {
  for (const type of ["pointerdown", "dblclick"]) of.addEventListener(type, (e) => e.stopPropagation());
  of.addEventListener("keydown", (e) => {
    const chooses = e.target instanceof HTMLSelectElement ? e.key !== "Escape" : e.key === "Enter" || e.key === " ";
    if (chooses) e.stopPropagation();
  });
}

export class LaysLine {
  readonly el = el("div", "lays");
  readonly #lays: Lays;
  readonly #nameOf: (channel: string) => Name;
  readonly #which = this.#select("lays-which", tr("Which persistence view"), (id) => this.#lays.show(id));
  readonly #edge = this.#select("edge", tr("At what"), () => {
    const { at } = this.#lays;
    if (at?.by === "edge") this.#lays.takeAt({ ...at, edge: this.#edgeChosen });
  });
  /** A wire with the edges chosen, or a kind. */
  readonly #what = this.#select("what", tr("Of what"), (i) => {
    const at = this.#choices[Number(i)];
    this.#lays.takeAt(at.by === "edge" ? { ...at, edge: this.#edgeChosen } : at);
  });
  #choices: readonly PersistenceAnchor[] = [];
  readonly #of = el("span", "quiet", tr("of"));
  readonly #besides = el("span", "quiet besides");
  readonly #bin = el("button", "tool");
  #said = "";

  constructor(lays: Lays, nameOf: (channel: string) => Name) {
    [this.#lays, this.#nameOf] = [lays, nameOf];
    this.#edge.append(...EDGES.map(([edge, says]) => new Option(saidOf(says), edge)));
    this.#bin.type = "button";
    this.#bin.ariaLabel = this.#bin.title = tr("Take this view away");
    this.#bin.append(icon("bin"));
    this.#bin.addEventListener("click", () => lays.takeAway());
    this.el.append(this.#which, el("span", "quiet", tr("At")), this.#edge, this.#of, this.#what, this.#besides, this.#bin);
    ownGestures(this.el);
    ownGestures(this.#which);
  }

  #select(name: string, says: string, take: (value: string) => void): HTMLSelectElement {
    const s = el("select", name);
    s.setAttribute("part", `persistence-${name.replace("lays-", "")}`);
    s.ariaLabel = s.title = says;
    s.addEventListener("change", () => take(s.value));
    return s;
  }

  get #edgeChosen(): "rise" | "fall" | "either" {
    return EDGES[Math.max(0, this.#edge.selectedIndex)][0];
  }

  /** The list of views, `apart` from the sentence or before it again; null where there is one view. */
  which(apart: boolean): HTMLElement | null {
    const w = this.#which;
    if (apart === (w.parentNode === this.el)) apart ? w.remove() : this.el.prepend(w);
    return apart && !w.hidden ? w : null;
  }

  /** Says what the view that shows is: until it can be set up, with no more to choose from. */
  render(): void {
    const { at, stand, names, shown } = this.#lays;
    if (!at || shown === null) return;
    const wires = stand?.wires ?? (at.by === "edge" ? [at.channel] : []);
    const kinds = stand?.kinds ?? (at.by === "edge" ? [] : [at]);
    const besides = stand?.besides ?? "";
    const choices = [...wires.map(this.#nameOf), ...kinds.map((k) => named(this.#lays.every(k)))];
    const says = JSON.stringify([names, wires, kinds, choices, besides, stand !== null]);
    if (says !== this.#said) {
      this.#said = says;
      this.#choices = [...wires.map((channel) => ({ by: "edge", channel, edge: "rise" }) as const), ...kinds];
      const options = choices.map((name, i) => optionOf(name, String(i)));
      const group = (label: string, of: readonly HTMLOptionElement[]) => {
        const g = Object.assign(document.createElement("optgroup"), { label });
        g.append(...of);
        return of.length > 0 ? [g] : [];
      };
      this.#what.replaceChildren(...group(tr("Wires"), options.slice(0, wires.length)), ...group(tr("What was decoded or noted"), options.slice(wires.length)));
      this.#which.replaceChildren(...names.map((t) => new Option(t.label, t.id)));
      this.#which.hidden = names.length < 2;
      this.#besides.textContent = this.#besides.title = besides;
      this.#besides.hidden = besides === "";
      for (const c of [this.#edge, this.#what, this.#bin]) c.disabled = stand === null;
    }
    const wire = at.by === "edge";
    this.#edge.hidden = this.#of.hidden = !wire;
    this.#edge.value = wire ? at.edge : "rise";
    const is = anchorKey(wire ? { ...at, edge: "rise" } : at);
    this.#what.value = String(this.#choices.findIndex((c) => anchorKey(c) === is));
    titleChosen(this.#what, this.#what.ariaLabel!);
    cutChosen(this.#what);
    this.#which.value = shown;
  }
}
