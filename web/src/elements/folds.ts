// A view's persistence views beside its timeline: the entry of the foot that goes from the one to
// the other, and over the plot of the one shown, which it is and its key.

import type { DeclaredPersistence, PersistenceAnchor } from "../annotations.ts";
import { anchorsOf, tableLabel } from "../persistence.ts";
import { formatCount } from "../readouts.ts";
import { fitParts } from "../render/fit.ts";
import { el } from "./dom.ts";
import type { Entry } from "./foot.ts";
import { FOLDS } from "./shelf.ts";

export interface FoldsHost {
  /** The tables the sidecar declares, in file order. */
  tables(): readonly DeclaredPersistence[];
  /** The one shown, by its id; null while the timeline is. */
  shown(): string | null;
  show(id: string | null): void;
  shownName(channel: string): string;
  /** The foot's entry says something else. */
  changed(): void;
}

export const FOLDS_CSS = `
.folds { position: absolute; left: var(--from); bottom: 0; width: var(--wide); height: var(--under); display: flex; align-items: center; gap: 12px; box-sizing: border-box; padding: 0 2px 0 6px; font-size: 13px; }
.folds[hidden] { display: none; }
.folds .which { flex: 0 1 auto; min-width: 0; max-width: 60%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
.folds select.which { height: 26px; padding: 0 4px; border: 1px solid var(--rule, GrayText); border-radius: 6px; background: var(--raised, Canvas); color: var(--ink, CanvasText); font-size: 13px; }
/* What the shades stand for has its room first, however long the name. */
.narrow .folds { left: 0; width: calc(var(--from) + var(--wide)); }
.narrow .folds .which { max-width: 38%; }
.narrow .folds select.which { height: min(34px, var(--under)); }
/* From the right, each part whole, as many as there is room for. */
.folds .key { display: flex; flex: 1 1 0; min-width: 0; gap: 14px; overflow: hidden; white-space: nowrap; color: var(--ink-2, GrayText); }
.folds .key > :first-child { margin-left: auto; }
.folds .key .counted, .folds .key .one { font-family: var(--font-figures, inherit); font-variant-numeric: tabular-nums; color: var(--ink, CanvasText); }
.folds .key canvas { margin: 0 6px; }
.folds .key .counted.words { font-family: inherit; color: inherit; }
`;

/** What an anchor finds, by the word for one and for more. */
function found(by: PersistenceAnchor, name: (channel: string) => string): readonly [string, string] {
  if (by.by === "edge") {
    const edge = by.edge === "either" ? "edge" : by.edge;
    return [`${name(by.channel)} ${edge}`, `${name(by.channel)} ${edge}s`];
  }
  return by.by === "kind" ? [`${by.kind} note`, `${by.kind} notes`] : [`${by.analysis} ${by.kind}`, `${by.analysis} ${by.kind}s`];
}

export class Folds {
  /** Over the plot, in the room of the cursors' flags. */
  readonly el = el("div", "folds");
  readonly key = el("div", "key");
  readonly #host: FoldsHost;
  /** The one last shown, which the foot's entry goes to. */
  #last: string | null = null;
  /** How many the one shown has folded so far, of how many, and what each that did to the end has. */
  #going: readonly [number, number | null] | null = null;
  readonly #counts = new Map<string, number>();
  #said = "";

  constructor(host: FoldsHost) {
    this.#host = host;
    this.key.setAttribute("part", "key");
    this.el.hidden = true;
  }

  /** Another recording or sidecar: none was shown yet, or counted. */
  forget(): void {
    this.#last = this.#going = null;
    this.#counts.clear();
  }

  /** The table shown has folded `n` occurrences, of `total` where that is known, and all where
   * `done`. */
  counted(n: number, total: number | null, done: boolean): void {
    const id = this.#host.shown();
    if (id === null) return;
    this.#going = done ? null : [n, total];
    if (done) this.#counts.set(id, n);
    this.#host.changed();
  }

  /** Says which table shows, or puts that away for the timeline. */
  render(): void {
    const id = this.#host.shown();
    this.el.hidden = id === null;
    if (id !== this.#last || id === null) this.#going = null;
    this.#last = id ?? this.#last;
    this.#host.changed();
    if (id === null) return;
    const tables = this.#host.tables();
    const label = (t: DeclaredPersistence) => tableLabel(t, (c) => this.#host.shownName(c));
    const said = JSON.stringify(tables.map((t) => [t.id, label(t)]));
    if (said !== this.#said || !this.el.firstChild) {
      this.#said = said;
      this.el.replaceChildren(tables.length > 1 ? this.#select(tables, label) : el("b", "which", tables[0] && label(tables[0])), this.key);
    }
    const which = this.el.firstElementChild as HTMLElement;
    if (which instanceof HTMLSelectElement) which.value = id;
    which.title = which instanceof HTMLSelectElement ? "Which persistence view" : (which.textContent ?? "");
  }

  #select(tables: readonly DeclaredPersistence[], label: (t: DeclaredPersistence) => string): HTMLSelectElement {
    const s = el("select", "which");
    s.setAttribute("part", "persistence-select");
    s.setAttribute("aria-label", "Persistence view");
    s.append(...tables.map((t) => new Option(label(t), t.id)));
    s.addEventListener("change", () => this.#host.show(s.value));
    return s;
  }

  /** Shows the parts of the key its place holds whole. */
  fit(): void {
    fitParts(this.key, this.key.children as HTMLCollectionOf<HTMLElement>);
  }

  /** The foot's entry: how many the table it goes to is of, once that is counted. */
  entry(): Entry | null {
    const tables = this.#host.tables();
    const table = tables.find((t) => t.id === this.#last) ?? tables[0];
    if (!table) return null;
    const { anchors } = anchorsOf(table);
    const [one, name] = anchors.length === 1 ? found(anchors[0], (c) => this.#host.shownName(c)) : ["occurrence", "occurrences"];
    const on = this.#host.shown() !== null;
    const [n, total] = this.#going ?? [this.#counts.get(table.id), null];
    return {
      key: FOLDS,
      icon: "fold",
      name,
      one,
      count: n === undefined ? null : { says: formatCount(n), widest: formatCount(Math.max(n, total ?? 0)), grows: this.#going !== null },
      fault: false,
      done: this.#going && total ? n! / total : null,
      more: on ? "laid over each other: back to the timeline" : "laid over each other",
      on,
    };
  }

  /** The foot's entry was pressed: from the timeline to the persistence view, and back. */
  press(): void {
    const id = this.#host.shown();
    const tables = this.#host.tables();
    this.#host.show(id !== null ? null : ((tables.find((t) => t.id === this.#last) ?? tables[0])?.id ?? null));
  }
}
